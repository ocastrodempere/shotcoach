//! Match pipeline: scan the video, segment flights, classify shots, detect
//! play actions, score and write `match.json` (progressively in chunks).

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use crate::actions::{detect_actions, Params as ActionParams, PersonObs, ShotRef};
use crate::camtrack::{track_camera, TrackParams};
use crate::config::MatchConfig;
use crate::dataset::{
    build_dataset, build_shot_events, build_teams, global_progress, score_events, DatasetInfo, ShotBuildCtx,
};
use crate::detect::{make_detector, torso_hue, Detection, RefTracker};
use crate::flight::{dedupe_candidates, evaluate_window, flight_windows, Candidate};
use crate::geom::{clamp, mat3_apply, mat3_inv, round_to, Camera};
use crate::video::{probe, FrameStream};

pub trait Observer {
    fn progress(&mut self, _stage: &str, _fraction: f64, _detail: &str) {}
    fn partial(&mut self, _dataset: &Value) {}
}

pub struct NoopObserver;
impl Observer for NoopObserver {}

fn atomic_write_json(path: &Path, payload: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(payload)?;
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("match.json")
    ));
    std::fs::write(&tmp, text.as_bytes())?;
    for _ in 0..25 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    std::fs::write(path, text.as_bytes())?;
    let _ = std::fs::remove_file(&tmp);
    Ok(())
}

struct ScanState {
    runs: Vec<Vec<(i32, f64, f64)>>,
    windows_by_run: Vec<Option<Vec<(usize, usize)>>>,
    windows_len_by_run: Vec<usize>,
}

struct SnapshotCtx<'a> {
    fps: f64,
    q_seconds: f64,
    quarters: i64,
    attacking: &'a str,
    switch_half: bool,
    duration: f64,
    work_h: f64,
    match_date: &'a str,
    competition: &'a str,
    venue: &'a str,
    teams: &'a Value,
    match_id: &'a str,
    orig_w: i64,
    orig_h: i64,
    orig_frames: i64,
    work_w: i64,
    downscaled: bool,
    detector_name: &'a str,
    rim_cfg: &'a crate::config::RimCfg,
    rim_r: f64,
    paint: &'a [[f64; 2]],
    camera_meta: &'a Value,
}

fn snapshot(cands: &[Candidate], partial: bool, progress: f64, ctx: &SnapshotCtx) -> Value {
    let kept = dedupe_candidates(cands.to_vec(), ctx.fps);
    let mut events = build_shot_events(
        &kept,
        &ShotBuildCtx {
            fps: ctx.fps,
            q_seconds: ctx.q_seconds,
            quarters: ctx.quarters,
            attacking: ctx.attacking,
            switch_half: ctx.switch_half,
            duration: ctx.duration,
            height: ctx.work_h,
        },
    );
    let (score, quarter_scores) = score_events(&mut events, ctx.q_seconds, ctx.quarters);
    let no_actions: Vec<Value> = Vec::new();
    build_dataset(
        &events,
        &DatasetInfo {
            match_date: ctx.match_date.to_string(),
            competition: ctx.competition.to_string(),
            venue: ctx.venue.to_string(),
            q_seconds: ctx.q_seconds,
            quarters: ctx.quarters,
            teams: ctx.teams.clone(),
            match_id: ctx.match_id.to_string(),
            score,
            quarter_scores,
            fps: ctx.fps,
            orig_w: ctx.orig_w,
            orig_h: ctx.orig_h,
            orig_frames: ctx.orig_frames,
            duration: ctx.duration,
            work_w: ctx.work_w,
            work_h: ctx.work_h as i64,
            downscaled: ctx.downscaled,
            detector_name: ctx.detector_name.to_string(),
            rim_cfg: ctx.rim_cfg,
            rim_r: ctx.rim_r,
            paint: ctx.paint,
            partial,
            progress,
            camera_meta: ctx.camera_meta.clone(),
            attacking: ctx.attacking.to_string(),
            switch_half: ctx.switch_half,
            actions: &no_actions,
        },
    )
}

/// Analyse a match video and write `match.json` into `out_dir`.
pub fn process_match(
    input: &Path,
    out_dir: &Path,
    config: &MatchConfig,
    obs: Option<&mut dyn Observer>,
) -> Result<Value> {
    if !input.exists() {
        return Err(anyhow!("File not found: {}", input.display()));
    }
    let rim_cfg = config.rim.clone().ok_or_else(|| anyhow!("Falta la calibración: marca el aro y las 4 esquinas de la pintura"))?;
    if config.paint.len() != 4 {
        bail!("Falta la calibración: marca el aro y las 4 esquinas de la pintura");
    }
    std::fs::create_dir_all(out_dir)?;

    let mut obs_box: Option<&mut dyn Observer> = obs;
    macro_rules! report {
        ($stage:expr, $frac:expr, $detail:expr) => {
            if let Some(o) = obs_box.as_deref_mut() {
                o.progress($stage, clamp($frac, 0.0, 1.0), $detail);
            }
        };
    }

    let info = probe(input)?;
    let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
    let (orig_w, orig_h, mut orig_frames) = (info.width, info.height, info.frames);
    let mut duration = if orig_frames > 0 { orig_frames as f64 / fps } else { info.duration };

    let max_scan_width = config.max_scan_width();
    let (work_w, work_h, downscaled) = if orig_w > max_scan_width {
        let w = max_scan_width - (max_scan_width % 2);
        let mut h = (orig_h as f64 * w as f64 / orig_w as f64).round() as i64;
        if h % 2 != 0 {
            h += 1;
        }
        (w, h.max(2), true)
    } else {
        (orig_w, orig_h, false)
    };

    let stride = config.stride();
    let rim_r_raw = if let Some(ru) = rim_cfg.radius_u {
        ru * work_w as f64
    } else if let Some(rp) = rim_cfg.radius_px {
        rp * (work_w as f64 / orig_w as f64)
    } else {
        config.rim_radius_frac.unwrap_or(4.5) / 100.0 * work_w as f64
    };
    let rim_r = rim_r_raw.max(3.0);

    let paint4: [[f64; 2]; 4] = [
        config.paint[0], config.paint[1], config.paint[2], config.paint[3],
    ];
    let mut cam = Camera::new(&paint4, work_w as f64, work_h as f64, Some((rim_cfg.u, rim_cfg.v)))
        .map_err(|e| anyhow!(e))?;
    let dt_mid = 0.5 * stride as f64 / fps;
    let dt_max = stride as f64 / fps;

    let tracking = config.camera_mode() == "tracking";
    let (mut detector, detector_name) = make_detector(config, work_w as usize, tracking).map_err(|e| anyhow!(e))?;

    let teams = build_teams(config);
    let attacking = config.attacking();
    let switch_half = config.switch_at_half();
    let quarters = config.quarters();
    let q_seconds_cfg = config.quarter_seconds.unwrap_or(0.0);
    let mut q_seconds = q_seconds_cfg;
    if q_seconds <= 0.0 {
        q_seconds = ((duration.max(1.0)) / quarters as f64).ceil().max(1.0);
    }
    let match_date = config.date.clone().unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
    let competition = config.competition.clone().unwrap_or_else(|| "Partido".to_string());
    let venue = config.venue.clone().unwrap_or_default();
    let match_id = config.match_id.clone().unwrap_or_else(|| format!("match-{match_date}"));

    let total_duration = if duration > 0.0 { duration } else { 1.0 / fps };
    let chunk_seconds = config.chunk_seconds().max(total_duration / 2000.0);
    let num_chunks = ((total_duration / chunk_seconds).ceil() as i64).max(1);
    let chunk_frames = (chunk_seconds * fps).max(1.0);

    let scan_base: f64 = 0.0;
    let scan_span: f64 = 1.0;
    report!("scan", scan_base, "Detectando el balón");

    // ── Moving camera: homography per sampled frame ──────────────────────────
    let mut frame_map: Option<HashMap<i32, crate::geom::Mat3>> = None;
    let mut ref_tracker: Option<RefTracker> = None;
    let mut camera_meta = json!({"mode": "fixed"});
    if tracking {
        let ref_frame_cfg = match config.ref_frame {
            Some(f) => f,
            None => (config.ref_time.unwrap_or(0.0) * fps).round() as i64,
        };
        let ref_frame = ref_frame_cfg.max(0).min((orig_frames.max(1) - 1) as i64) as i32;
        report!("scan", scan_base, "Siguiendo la cámara");
        let track = track_camera(
            input,
            &TrackParams { ref_frame, stride, work_w, work_h, track_width: 640 },
            |f| report!("scan", scan_base + 0.22 * scan_span * f, "Siguiendo la cámara"),
        )
        .map_err(|e| anyhow!(e))?;
        let mut fmap = HashMap::new();
        for (fi, hm) in &track.homographies {
            if let Some(inv) = mat3_inv(hm) {
                fmap.insert(*fi, inv);
            }
        }
        frame_map = Some(fmap);
        ref_tracker = Some(RefTracker::new(work_w as usize));
        camera_meta = json!({
            "mode": "tracking",
            "refFrame": track.ref_frame_aligned(ref_frame, stride),
            "refTime": round_to(track.ref_frame_aligned(ref_frame, stride) as f64 / fps, 2),
            "coverage": track.coverage,
            "tracked": track.tracked,
            "lost": track.lost,
            "focal": round_to(cam.focal, 1),
        });
        report!(
            "scan",
            scan_base + 0.22 * scan_span,
            &format!("Cámara seguida en el {}% de los fotogramas", (track.coverage * 100.0).round() as i64)
        );
    }

    // ── Scan ─────────────────────────────────────────────────────────────────
    let scan_w = if work_w > config.scan_width() { config.scan_width() } else { work_w };
    let scan_w = scan_w.max(16);
    let scan_h = if scan_w == work_w {
        work_h
    } else {
        (((work_h as f64) * (scan_w as f64) / (work_w as f64)) as i64).max(1)
    };
    let px_scale = work_w as f64 / scan_w as f64; // scan px → work px

    let mut stream = FrameStream::open(input, stride, scan_w as usize, scan_h as usize).map_err(|e| anyhow!(e))?;
    let max_gap = (stride * 9) as i32;
    let mut st = ScanState { runs: Vec::new(), windows_by_run: Vec::new(), windows_len_by_run: Vec::new() };
    let mut cache: HashMap<(i32, i32), Option<Candidate>> = HashMap::new();
    let mut cached_candidates: Vec<Candidate> = Vec::new();
    let mut window_order: i64 = 0;
    let mut points_count = 0usize;
    let mut last_scanned: i32 = -1;
    let mut eof = false;
    let mut details_sink: Vec<(i32, Vec<PersonObs>)> = Vec::new();
    let start_time = Instant::now();

    let snap_ctx = SnapshotCtx {
        fps,
        q_seconds,
        quarters,
        attacking: &attacking,
        switch_half,
        duration,
        work_h: work_h as f64,
        match_date: &match_date,
        competition: &competition,
        venue: &venue,
        teams: &teams,
        match_id: &match_id,
        orig_w,
        orig_h,
        orig_frames,
        work_w,
        downscaled,
        detector_name: &detector_name,
        rim_cfg: &rim_cfg,
        rim_r,
        paint: &config.paint,
        camera_meta: &camera_meta,
    };

    // Evaluate flight windows of the current chunk, write the partial dataset.
    macro_rules! handle_chunk {
        ($k:expr, $eof_chunk:expr) => {{
            for ri in 0..st.runs.len() {
                let is_last = ri == st.runs.len() - 1;
                let run_len = st.runs[ri].len();
                let run_ended = !is_last || $eof_chunk || (last_scanned - st.runs[ri].last().unwrap().0 > max_gap);
                let need_windows = match &st.windows_by_run[ri] {
                    Some(w) => st.windows_len_by_run[ri] != run_len || (w.is_empty() && run_len >= 5),
                    None => true,
                };
                if need_windows {
                    let wins = flight_windows(&st.runs[ri], fps, work_h as f64);
                    st.windows_by_run[ri] = Some(wins);
                    st.windows_len_by_run[ri] = run_len;
                }
                let wins = st.windows_by_run[ri].clone().unwrap_or_default();
                for (a, b) in wins {
                    if !(run_ended || b < run_len - 1 || (b - a) >= 45) {
                        continue;
                    }
                    let key = (st.runs[ri][a].0, st.runs[ri][b].0);
                    if cache.contains_key(&key) {
                        continue;
                    }
                    let cand = evaluate_window(&st.runs[ri], a, b, fps, &mut cam, dt_mid, dt_max);
                    if let Some(mut c) = cand {
                        c.order = window_order;
                        window_order += 1;
                        cached_candidates.push(c.clone());
                        cache.insert(key, Some(c));
                    } else {
                        cache.insert(key, None);
                    }
                }
            }
            let chunk_frac = if $eof_chunk { 1.0 } else { ($k + 1) as f64 / num_chunks as f64 };
            let scan_frac = scan_base + scan_span * chunk_frac;
            let partial = snapshot(&cached_candidates, true, global_progress("scan", scan_frac), &snap_ctx);
            let _ = atomic_write_json(&out_dir.join("match.json"), &partial);
            if let Some(o) = obs_box.as_deref_mut() {
                o.partial(&partial);
            }
            let shots = partial["meta"]["shots"].as_i64().unwrap_or(0);
            if let Some(o) = obs_box.as_deref_mut() {
                o.progress("scan", clamp(scan_frac, 0.0, 1.0), &format!("Tramo {}/{} · {} tiros", $k + 1, num_chunks, shots));
            }
        }};
    }

    // Process one sampled frame: detector → points (+ person observations).
    macro_rules! process_frame {
        ($idx:expr, $frame:expr) => {{
            let idx: i64 = $idx;
            last_scanned = idx as i32;
            points_count += 1;
            let hit: Detection = detector.detect(idx, &$frame, scan_w as usize, scan_h as usize);
            let hinv_opt = frame_map.as_ref().and_then(|fm| fm.get(&(idx as i32)));
            if frame_map.is_some() {
                if detector_name == "hsv" {
                    if let (Some(ball), Some(hinv)) = (hit.balls.first(), hinv_opt) {
                        let (rx, ry) = mat3_apply(hinv, ball.0 as f64 * px_scale, ball.1 as f64 * px_scale);
                        if rx.is_finite() && ry.is_finite() {
                            push_point(&mut st, (idx as i32, rx, ry), max_gap);
                        }
                    }
                } else if let Some(hinv) = hinv_opt {
                    let mut cands: Vec<(f32, f32, f32)> = Vec::new();
                    for &(bx, by, bc, _, _) in &hit.balls {
                        let (rx, ry) = mat3_apply(hinv, bx as f64 * px_scale, by as f64 * px_scale);
                        if rx.is_finite() && ry.is_finite() {
                            cands.push((rx as f32, ry as f32, bc));
                        }
                    }
                    if let Some(rt) = ref_tracker.as_mut() {
                        if let Some((bx, by)) = rt.update(idx, &cands, fps) {
                            push_point(&mut st, (idx as i32, bx as f64, by as f64), max_gap);
                        }
                    }
                    collect_persons(&hit, &$frame, scan_w as usize, scan_h as usize, px_scale, Some(hinv), &mut cam, work_h, idx as i32, &mut details_sink);
                }
            } else {
                if let Some(ball) = hit.balls.iter().max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)) {
                    let (x, y) = (ball.0 as f64 * px_scale, ball.1 as f64 * px_scale);
                    if x.is_finite() && y.is_finite() {
                        push_point(&mut st, (idx as i32, x, y), max_gap);
                    }
                }
                collect_persons(&hit, &$frame, scan_w as usize, scan_h as usize, px_scale, None, &mut cam, work_h, idx as i32, &mut details_sink);
            }
        }};
    }

    let mut pending: Option<(i64, Vec<u8>)> = None;
    let mut k_chunk: i64 = 0;
    loop {
        let end_frame: Option<i32> = if k_chunk < num_chunks - 1 {
            Some(((k_chunk + 1) as f64 * chunk_frames).round() as i64 as i32)
        } else {
            None
        };
        loop {
            if pending.is_none() {
                pending = stream.next_frame();
            }
            match &pending {
                None => {
                    eof = true;
                    break;
                }
                Some((idx, _)) => {
                    if let Some(ef) = end_frame {
                        if *idx as i32 >= ef {
                            break;
                        }
                    }
                }
            }
            let (idx, frame) = pending.take().unwrap();
            process_frame!(idx, frame);
        }
        handle_chunk!(k_chunk, eof);
        k_chunk += 1;
        if eof {
            break;
        }
        if k_chunk >= num_chunks {
            // Extra frames beyond the planned duration: keep scanning to EOF.
            if pending.is_none() {
                pending = stream.next_frame();
            }
            if pending.is_none() {
                break;
            }
        }
    }

    if orig_frames <= 0 {
        orig_frames = (last_scanned + 1).max(0) as i64;
        duration = orig_frames as f64 / fps;
        if q_seconds_cfg <= 0.0 {
            q_seconds = ((duration.max(1.0)) / quarters as f64).ceil().max(1.0);
        }
    }
    report!("scan", 1.0, &format!("{points_count} detecciones de balón"));

    // ── Final flights ────────────────────────────────────────────────────────
    report!("flights", 0.0, "Segmentando vuelos");
    let mut final_windows: Vec<(i64, usize, usize, usize)> = Vec::new();
    let mut order = 0i64;
    for (ri, run) in st.runs.iter().enumerate() {
        for (a, b) in flight_windows(run, fps, work_h as f64) {
            final_windows.push((order, ri, a, b));
            order += 1;
        }
    }
    let mut final_candidates: Vec<Candidate> = Vec::new();
    let total_fw = final_windows.len().max(1) as f64;
    for (i, &(order_i, ri, a, b)) in final_windows.iter().enumerate() {
        let run = &st.runs[ri];
        let key = (run[a].0, run[b].0);
        let cand = if let Some(c) = cache.get(&key) {
            c.clone()
        } else {
            let c = evaluate_window(run, a, b, fps, &mut cam, dt_mid, dt_max);
            cache.insert(key, c.clone());
            c
        };
        if let Some(mut c) = cand {
            c.order = order_i;
            final_candidates.push(c);
        }
        report!("flights", (i + 1) as f64 / total_fw, "Evaluando vuelos");
    }
    report!("flights", 1.0, &format!("{} vuelos hacia el aro", final_candidates.len()));

    // ── Shots ────────────────────────────────────────────────────────────────
    report!("shots", 0.0, "Clasificando tiros");
    let kept = dedupe_candidates(final_candidates, fps);
    let mut events = build_shot_events(
        &kept,
        &ShotBuildCtx {
            fps,
            q_seconds,
            quarters,
            attacking: &attacking,
            switch_half,
            duration,
            height: work_h as f64,
        },
    );
    report!("shots", 1.0, &format!("{} tiros detectados", events.len()));

    // ── Actions ──────────────────────────────────────────────────────────────
    let mut actions: Vec<Value> = Vec::new();
    if tracking || !details_sink.is_empty() {
        report!("metrics", 0.0, "Detectando acciones");
        let shot_refs: Vec<ShotRef> = events
            .iter()
            .map(|ev| ShotRef {
                release_frame: ev.get("releaseFrame").and_then(|v| v.as_i64()).map(|v| v as i32),
                end_frame: ev.get("endFrame").and_then(|v| v.as_i64()).map(|v| v as i32),
                team: ev.get("team").and_then(|v| v.as_str()).map(|s| s.to_string()),
                outcome: ev.get("outcome").and_then(|v| v.as_str()).map(|s| s.to_string()),
                court_x: ev.get("courtX").and_then(|v| v.as_f64()).unwrap_or(0.0),
                court_z: ev.get("courtZ").and_then(|v| v.as_f64()).unwrap_or(0.0),
            })
            .collect();
        let all_points: Vec<(i32, f64, f64)> = st.runs.iter().flatten().copied().collect();
        let params = ActionParams {
            ball_track: &all_points,
            person_obs: &details_sink,
            shots: &shot_refs,
            fps,
            stride,
            q_seconds,
            quarters,
            attacking: &attacking,
            switch_half,
            duration,
        };
        actions = detect_actions(&params, &mut cam);
        events.extend(actions.iter().cloned());
        report!("metrics", 0.5, &format!("{} acciones detectadas", actions.len()));
    }

    // ── Score and dataset ────────────────────────────────────────────────────
    report!("metrics", 0.0, "Calculando marcador y cuartos");
    let (score, quarter_scores) = score_events(&mut events, q_seconds, quarters);
    report!("metrics", 1.0, "Métricas listas");
    report!("write", 0.0, "Escribiendo match.json");

    let final_ds = build_dataset(
        &events,
        &DatasetInfo {
            match_date: match_date.clone(),
            competition: competition.clone(),
            venue: venue.clone(),
            q_seconds,
            quarters,
            teams: teams.clone(),
            match_id: match_id.clone(),
            score,
            quarter_scores,
            fps,
            orig_w,
            orig_h,
            orig_frames,
            duration,
            work_w,
            work_h,
            downscaled,
            detector_name: detector_name.clone(),
            rim_cfg: &rim_cfg,
            rim_r,
            paint: &config.paint,
            partial: false,
            progress: 100.0,
            camera_meta: camera_meta.clone(),
            attacking: attacking.clone(),
            switch_half,
            actions: &actions,
        },
    );
    atomic_write_json(&out_dir.join("match.json"), &final_ds)?;
    report!("write", 1.0, "match.json listo");
    let _ = start_time;
    Ok(final_ds)
}

impl crate::camtrack::TrackResult {
    pub fn ref_frame_aligned(&self, ref_frame: i32, stride: i64) -> i32 {
        (ref_frame.max(0) / stride.max(1) as i32) * stride.max(1) as i32
    }
}

fn push_point(st: &mut ScanState, p: (i32, f64, f64), max_gap: i32) {
    if let Some(run) = st.runs.last_mut() {
        if p.0 - run.last().unwrap().0 <= max_gap {
            run.push(p);
            return;
        }
    }
    st.runs.push(vec![p]);
    st.windows_by_run.push(None);
    st.windows_len_by_run.push(0);
}

#[allow(clippy::too_many_arguments)]
fn collect_persons(
    hit: &Detection,
    frame: &[u8],
    scan_w: usize,
    scan_h: usize,
    px_scale: f64,
    hinv: Option<&crate::geom::Mat3>,
    cam: &mut Camera,
    work_h: i64,
    idx: i32,
    sink: &mut Vec<(i32, Vec<PersonObs>)>,
) {
    let mut persons: Vec<PersonObs> = Vec::new();
    for &(x1, y1, x2, y2, pc) in &hit.persons {
        if pc < 0.4 {
            continue;
        }
        let bh = (y2 - y1) as f64 * px_scale;
        if bh < 0.05 * work_h as f64 {
            continue;
        }
        let fx = ((x1 + x2) * 0.5) as f64 * px_scale;
        let fy = y2 as f64 * px_scale;
        let (cx_, cz_) = if let Some(h) = hinv {
            let (rx, ry) = mat3_apply(h, fx, fy);
            if !(rx.is_finite() && ry.is_finite()) {
                continue;
            }
            cam.court_at(rx, ry, 0.0)
        } else {
            cam.court_at(fx, fy, 0.0)
        };
        if !(cx_.is_finite() && cz_.is_finite()) {
            continue;
        }
        if cx_.abs() > 10.5 || !(-3.0..=17.0).contains(&cz_) {
            continue;
        }
        persons.push(PersonObs {
            x: cx_,
            z: cz_,
            hue: torso_hue(frame, scan_w, scan_h, x1, y1, x2, y2),
            conf: pc as f64,
        });
    }
    if !persons.is_empty() {
        sink.push((idx, persons));
    }
}
