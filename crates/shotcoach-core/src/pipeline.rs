//! Session pipeline: track the orange ball, fit the shot parabola, annotate,
//! and split a whole session recording into one clip per shot.

use crate::detect::{detect_ball_hsv, YoloBallDetector};
use crate::img::{
    draw_circle, draw_line, draw_polyline, draw_text, resize, solve_linear, Frame, ResizeMode,
};
use crate::video::{has_cuda, probe, VideoReader, VideoSampler, VideoWriter};
use rayon::prelude::*;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::Path;

pub trait BallDetector {
    fn detect(&mut self, frame: &Frame) -> Option<(f32, f32)>;
}

pub struct HsvDetector;

impl BallDetector for HsvDetector {
    fn detect(&mut self, frame: &Frame) -> Option<(f32, f32)> {
        detect_ball_hsv(frame)
    }
}

impl BallDetector for YoloBallDetector {
    fn detect(&mut self, frame: &Frame) -> Option<(f32, f32)> {
        YoloBallDetector::detect(self, frame)
    }
}

#[derive(Clone, Debug)]
pub enum Rim {
    Single(f64, f64),
    Many(Vec<(f64, f64)>),
}

impl Rim {
    pub fn parse(raw: &str) -> Option<Rim> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        let mut points = Vec::new();
        for part in raw.split(';') {
            let (x, y) = part.split_once(',')?;
            points.push((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?));
        }
        if points.len() == 1 {
            Some(Rim::Single(points[0].0, points[0].1))
        } else if points.is_empty() {
            None
        } else {
            Some(Rim::Many(points))
        }
    }

    fn points(&self) -> Vec<(f64, f64)> {
        match self {
            Rim::Single(x, y) => vec![(*x, *y)],
            Rim::Many(v) => v.clone(),
        }
    }
}

pub type Point3 = (i64, f64, f64);

/// Longest contiguous runs of tracked (frame, x, y) points.
pub fn flights(points: &[Point3], min_len: usize) -> Vec<Vec<Point3>> {
    let mut runs: Vec<Vec<Point3>> = Vec::new();
    let mut current: Vec<Point3> = Vec::new();
    for &p in points {
        if let Some(last) = current.last() {
            if p.0 != last.0 + 1 {
                runs.push(std::mem::take(&mut current));
            }
        }
        current.push(p);
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs.into_iter().filter(|r| r.len() >= min_len).collect()
}

fn gradient(xs: &[f64], frames: &[f64]) -> Vec<f64> {
    let n = xs.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![0.0];
    }
    let mut out = vec![0.0; n];
    out[0] = (xs[1] - xs[0]) / (frames[1] - frames[0]);
    out[n - 1] = (xs[n - 1] - xs[n - 2]) / (frames[n - 1] - frames[n - 2]);
    for i in 1..n - 1 {
        out[i] = (xs[i + 1] - xs[i - 1]) / (frames[i + 1] - frames[i - 1]);
    }
    out
}

/// Trim a tracked run to actual ball flight(s).
pub fn flight_subruns(run: &[Point3], fps: f64, min_len: usize) -> Vec<Vec<Point3>> {
    if run.len() < min_len || fps <= 0.0 {
        return vec![run.to_vec()];
    }
    let frames: Vec<f64> = run.iter().map(|p| p.0 as f64).collect();
    let xs: Vec<f64> = run.iter().map(|p| p.1).collect();
    let vx: Vec<f64> = gradient(&xs, &frames).into_iter().map(|v| v * fps).collect();
    let moving: Vec<bool> = vx.iter().map(|v| v.abs() > 60.0).collect();
    let mut subs: Vec<Vec<Point3>> = Vec::new();
    let mut i = 0usize;
    while i < run.len() {
        if !moving[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut gap = 0usize;
        while j + 1 < run.len() && gap <= 2 {
            j += 1;
            gap = if moving[j] { 0 } else { gap + 1 };
        }
        let end = j.saturating_sub(gap);
        if end + 1 >= i + min_len {
            let start = i.saturating_sub(1);
            subs.push(run[start..=end].to_vec());
        }
        i = j + 1;
    }
    if subs.is_empty() {
        vec![run.to_vec()]
    } else {
        subs
    }
}

/// Least-squares quadratic fit `y = a x^2 + b x + c` (centred for stability).
pub fn polyfit2(xs: &[f64], ys: &[f64]) -> Option<[f64; 3]> {
    let n = xs.len();
    if n < 3 {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / n as f64;
    let t: Vec<f64> = xs.iter().map(|x| x - mean).collect();
    let mut s = [0.0f64; 5];
    let mut rhs = [0.0f64; 3];
    for i in 0..n {
        let mut p = 1.0;
        for k in 0..5 {
            s[k] += p;
            p *= t[i];
        }
        rhs[0] += ys[i] * t[i] * t[i];
        rhs[1] += ys[i] * t[i];
        rhs[2] += ys[i];
    }
    let a = vec![
        vec![s[4], s[3], s[2]],
        vec![s[3], s[2], s[1]],
        vec![s[2], s[1], s[0]],
    ];
    let sol = solve_linear(a, rhs.to_vec())?;
    let (a2, b2, c2) = (sol[0], sol[1], sol[2]);
    // Convert back from t = x - mean.
    let a = a2;
    let b = b2 - 2.0 * a2 * mean;
    let c = c2 - b2 * mean + a2 * mean * mean;
    Some([a, b, c])
}

fn polyval(coef: &[f64; 3], x: f64) -> f64 {
    coef[0] * x * x + coef[1] * x + coef[2]
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Fit y(x) parabola to one flight; return metrics + sampled curve.
pub fn analyse_flight(run: &[Point3]) -> (Value, Vec<(f64, f64)>) {
    let xs: Vec<f64> = run.iter().map(|p| p.1).collect();
    let ys: Vec<f64> = run.iter().map(|p| p.2).collect();
    let coef = polyfit2(&xs, &ys).unwrap_or([0.0, 0.0, 0.0]);
    let (a, b, _) = (coef[0], coef[1], coef[2]);
    let slope_end = 2.0 * a * xs[xs.len() - 1] + b;
    let entry_angle = slope_end.atan2(1.0).to_degrees();
    let (peak_x, peak_y) = if a > 0.0 {
        let px = -b / (2.0 * a);
        if xs[0] <= px && px <= xs[xs.len() - 1] {
            (px, polyval(&coef, px))
        } else {
            let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
            (px, min_y)
        }
    } else {
        let mut idx = 0usize;
        for i in 1..ys.len() {
            if ys[i] < ys[idx] {
                idx = i;
            }
        }
        (xs[idx], ys[idx])
    };
    let n_curve = run.len().max(10);
    let mut curve = Vec::with_capacity(n_curve);
    for i in 0..n_curve {
        let t = i as f64 / (n_curve - 1) as f64;
        let x = xs[0] + (xs[xs.len() - 1] - xs[0]) * t;
        curve.push((x, polyval(&coef, x)));
    }
    let metrics = json!({
        "release_frame": run[0].0,
        "release_x": round1(xs[0]),
        "release_y": round1(ys[0]),
        "arc_peak_x": round1(peak_x),
        "arc_peak_y": round1(peak_y),
        "entry_angle_deg": round1(entry_angle),
        "flight_frames": run.len(),
        "curve": curve.iter().map(|(x, y)| json!([round1(*x), round1(*y)])).collect::<Vec<_>>(),
    });
    (metrics, curve)
}

/// Track the ball, draw trajectory + fitted parabola, save metrics JSON.
pub fn process_video(
    input_path: &Path,
    output_path: &Path,
    metrics_path: &Path,
    mut detector: Option<&mut (dyn BallDetector + 'static)>,
) -> Result<Value> {
    if !input_path.exists() {
        return Err(anyhow!("FileNotFoundError: {}", input_path.display()));
    }
    let info = probe(input_path)?;
    let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
    let width = info.width;
    let height = info.height;

    let mut frames: Vec<Frame> = Vec::new();
    let mut reader = VideoReader::open(input_path)?;
    while let Some(frame) = reader.next_frame() {
        frames.push(frame);
    }
    let mut points: Vec<Point3> = Vec::new();
    if let Some(det) = detector.as_mut() {
        for (i, frame) in frames.iter().enumerate() {
            if let Some((cx, cy)) = det.detect(frame) {
                points.push((i as i64, cx as f64, cy as f64));
            }
        }
    } else {
        let hits: Vec<Option<(f32, f32)>> = frames.par_iter().map(detect_ball_hsv).collect();
        for (i, hit) in hits.into_iter().enumerate() {
            if let Some((cx, cy)) = hit {
                points.push((i as i64, cx as f64, cy as f64));
            }
        }
    }

    // Light smoothing (3-tap mean) to kill centroid jitter before fitting.
    if points.len() >= 3 {
        let ys: Vec<f64> = points.iter().map(|p| p.2).collect();
        let mut smooth = Vec::with_capacity(ys.len());
        for i in 0..ys.len() {
            let from = i.saturating_sub(1);
            let to = (i + 2).min(ys.len());
            let sum: f64 = ys[from..to].iter().sum();
            smooth.push(sum / (to - from) as f64);
        }
        for (p, y) in points.iter_mut().zip(smooth) {
            p.2 = y;
        }
    }

    let mut shots: Vec<Value> = Vec::new();
    let mut curves: Vec<Vec<(f64, f64)>> = Vec::new();
    for run in flights(&points, 10) {
        for sub in flight_subruns(&run, fps, 8) {
            let (m, curve) = analyse_flight(&sub);
            shots.push(m);
            curves.push(curve);
        }
    }

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut writer = VideoWriter::create(output_path, width, height, fps)?;
    for (i, frame) in frames.iter_mut().enumerate() {
        for curve in &curves {
            draw_polyline(frame, curve, [255, 255, 0], 2);
        }
        let n = i as i64;
        let trail: Vec<(f64, f64)> = points
            .iter()
            .filter(|p| p.0 >= (n - 40).max(0) && p.0 <= n)
            .map(|p| (p.1.trunc(), p.2.trunc()))
            .collect();
        for pair in trail.windows(2) {
            draw_line(
                frame,
                pair[0].0 as i32,
                pair[0].1 as i32,
                pair[1].0 as i32,
                pair[1].1 as i32,
                [0, 200, 0],
                2,
            );
        }
        for shot in &shots {
            let release = shot["release_frame"].as_i64().unwrap_or(0);
            if n >= release {
                let px = shot["arc_peak_x"].as_f64().unwrap_or(0.0) as i32;
                let py = shot["arc_peak_y"].as_f64().unwrap_or(0.0) as i32;
                draw_circle(frame, px, py, 5, [255, 0, 0], -1);
                let angle = shot["entry_angle_deg"].as_f64().unwrap_or(0.0);
                draw_text(frame, &format!("arc {angle}deg"), 10, 20, 2, [255, 255, 255]);
            }
        }
        writer.write_frame(frame)?;
    }
    writer.finish()?;

    let metrics = json!({
        "video": {
            "fps": (fps * 100.0).round() / 100.0,
            "width": width,
            "height": height,
            "frames": frames.len(),
        },
        "shots": shots,
        "tracked_frames": points.len(),
    });
    if let Some(parent) = metrics_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(metrics_path, serde_json::to_string_pretty(&metrics)?)?;
    Ok(metrics)
}

/// 'make' if the fitted parabola passes through the rim while descending.
pub fn classify_shot(shot: &Value, video: &Value, rim: Option<&Rim>, rim_radius_frac: f64) -> &'static str {
    let rim = match rim {
        Some(r) => r,
        None => return "unknown",
    };
    let w = video["width"].as_f64().unwrap_or(0.0);
    let h = video["height"].as_f64().unwrap_or(0.0);
    let radius = rim_radius_frac * w;
    let peak_x = shot["arc_peak_x"].as_f64().unwrap_or(0.0);
    let curve: Vec<(f64, f64)> = shot["curve"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default();
    let mut descending: Vec<(f64, f64)> = curve.iter().cloned().filter(|(x, _)| *x >= peak_x).collect();
    if descending.is_empty() {
        descending = curve;
    }
    for (rx, ry) in rim.points() {
        let cx = rx * w;
        let cy = ry * h;
        let min_d = descending
            .iter()
            .map(|(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt())
            .fold(f64::INFINITY, f64::min);
        if min_d <= radius {
            return "make";
        }
    }
    "miss"
}

/// First pass over a session: ball centroids on downscaled sampled frames.
pub fn scan_points(
    input_path: &Path,
    stride: i64,
    scan_width: usize,
    mut detector: Option<&mut (dyn BallDetector + 'static)>,
) -> Result<(Vec<Point3>, f64, i64)> {
    let info = probe(input_path)?;
    let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
    let orig_w = info.width;
    let orig_h = info.height;
    let scan_w = scan_width.max(1);
    let scan_h = ((orig_h as f64 * scan_w as f64 / orig_w as f64) as usize).max(1);
    let hwaccel = has_cuda() && orig_h >= 1440;
    let mut sampler = VideoSampler::open(input_path, stride, scan_w, scan_h, hwaccel)?;
    let scale = orig_w as f64 / scan_w as f64;
    let mut points: Vec<Point3> = Vec::new();
    let mut last_idx: i64 = -1;
    if detector.is_none() {
        let mut batch: Vec<(i64, Frame)> = Vec::with_capacity(16);
        let mut eof = false;
        while !eof {
            batch.clear();
            while batch.len() < 16 {
                match sampler.next_frame() {
                    Some((idx, frame)) => batch.push((idx, frame)),
                    None => {
                        eof = true;
                        break;
                    }
                }
            }
            if batch.is_empty() {
                break;
            }
            let hits: Vec<Option<(f32, f32)>> = batch.par_iter().map(|(_, f)| detect_ball_hsv(f)).collect();
            for ((idx, _), hit) in batch.iter().zip(hits) {
                last_idx = *idx;
                if let Some((cx, cy)) = hit {
                    points.push((*idx, cx as f64 * scale, cy as f64 * scale));
                }
            }
        }
    } else {
        let det = detector.as_mut().unwrap();
        while let Some((idx, frame)) = sampler.next_frame() {
            last_idx = idx;
            if let Some((cx, cy)) = det.detect(&frame) {
                points.push((idx, cx as f64 * scale, cy as f64 * scale));
            }
        }
    }
    let total_frames = if info.frames > 0 { info.frames } else { last_idx + 1 };
    Ok((points, fps, total_frames))
}

pub fn is_flight(run: &[Point3]) -> bool {
    if run.is_empty() {
        return false;
    }
    let ys: Vec<f64> = run.iter().map(|p| p.2).collect();
    let peak = ys.iter().cloned().fold(f64::INFINITY, f64::min);
    peak < ys[0] - 15.0 && ys[ys.len() - 1] > peak + 15.0
}

/// Extract frames `[start, end)` to a clip no wider than `width`.
pub fn extract_segment(input_path: &Path, start: i64, end: i64, width: usize, out: &Path) -> Result<bool> {
    let info = probe(input_path)?;
    let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut reader = VideoReader::open_range(input_path, start, end, fps)?;
    let mut writer: Option<VideoWriter> = None;
    while let Some(frame) = reader.next_frame() {
        let frame = if frame.width > width {
            let new_h = ((frame.height as f64 * width as f64 / frame.width as f64).round() as usize).max(1);
            resize(&frame, width, new_h, ResizeMode::Bilinear)
        } else {
            frame
        };
        if writer.is_none() {
            writer = Some(VideoWriter::create(out, frame.width, frame.height, fps)?);
        }
        if let Some(w) = writer.as_mut() {
            w.write_frame(&frame)?;
        }
    }
    if let Some(w) = writer {
        w.finish()?;
    }
    Ok(out.exists())
}

/// Session mode: scan a whole recording, cut one annotated clip per shot.
pub fn process_session(
    input_path: &Path,
    out_dir: &Path,
    rim: Option<&Rim>,
    stride: i64,
    target_width: usize,
    scan_width: usize,
    rim_radius_frac: f64,
    mut detector: Option<&mut (dyn BallDetector + 'static)>,
) -> Result<Value> {
    if !input_path.exists() {
        return Err(anyhow!("FileNotFoundError: {}", input_path.display()));
    }
    let shots_dir = out_dir.join("shots");
    std::fs::create_dir_all(&shots_dir)?;

    let (points, fps, total_frames) = scan_points(input_path, stride, scan_width, detector.as_mut().map(|d| &mut **d))?;
    let mut flights_found: Vec<Vec<Point3>> = Vec::new();
    let mut run: Vec<Point3> = Vec::new();
    for &p in &points {
        if let Some(last) = run.last() {
            if p.0 - last.0 > stride * 3 {
                if run.len() >= 8 && is_flight(&run) {
                    flights_found.push(std::mem::take(&mut run));
                } else {
                    run.clear();
                }
            }
        }
        run.push(p);
    }
    if run.len() >= 8 && is_flight(&run) {
        flights_found.push(run);
    }

    let pad = fps.trunc() as i64;
    let jobs: Vec<(i64, i64, i64)> = flights_found
        .iter()
        .enumerate()
        .map(|(i, flight)| {
            let i = (i + 1) as i64;
            let start = (flight[0].0 - pad).max(0);
            let end = (flight[flight.len() - 1].0 + pad).min(total_frames);
            (i, start, end)
        })
        .collect();
    let process_one = |i: i64, start: i64, end: i64, det: Option<&mut (dyn BallDetector + 'static)>| -> Result<Option<Value>> {
        let clip_name = format!("shot-{i:03}.mp4");
        let raw = shots_dir.join(format!(".raw-{i:03}.mp4"));
        if !extract_segment(input_path, start, end, target_width, &raw)? {
            return Ok(None);
        }
        let clip_path = shots_dir.join(&clip_name);
        let metrics_path = shots_dir.join(format!("shot-{i:03}.json"));
        let metrics = process_video(&raw, &clip_path, &metrics_path, det)?;
        let _ = std::fs::remove_file(&raw);
        let shots_arr = metrics["shots"].as_array().cloned().unwrap_or_default();
        if shots_arr.is_empty() {
            return Ok(None);
        }
        let shot = shots_arr
            .iter()
            .max_by_key(|s| s["flight_frames"].as_i64().unwrap_or(0))
            .cloned()
            .unwrap();
        let result = classify_shot(&shot, &metrics["video"], rim, rim_radius_frac);
        let mut metrics_no_curve = shot.clone();
        if let Some(obj) = metrics_no_curve.as_object_mut() {
            obj.remove("curve");
        }
        Ok(Some(json!({
            "index": i,
            "result": result,
            "start_sec": ((start as f64 / fps) * 100.0).round() / 100.0,
            "clip": clip_name,
            "metrics": metrics_no_curve,
        })))
    };
    let mut manifest_shots: Vec<Value> = Vec::new();
    if detector.is_none() {
        let results: Vec<Result<Option<Value>>> = jobs
            .par_iter()
            .map(|&(i, start, end)| process_one(i, start, end, None))
            .collect();
        for r in results {
            if let Some(v) = r? {
                manifest_shots.push(v);
            }
        }
    } else {
        for &(i, start, end) in &jobs {
            let det = detector.as_mut().map(|d| &mut **d);
            if let Some(v) = process_one(i, start, end, det)? {
                manifest_shots.push(v);
            }
        }
    }
    let count = |res: &str| manifest_shots.iter().filter(|s| s["result"] == res).count();
    let manifest = json!({
        "shots": manifest_shots,
        "counts": {
            "make": count("make"),
            "miss": count("miss"),
            "unknown": count("unknown"),
        },
    });
    std::fs::write(out_dir.join("manifest.json"), serde_json::to_string_pretty(&manifest)?)?;
    Ok(manifest)
}
