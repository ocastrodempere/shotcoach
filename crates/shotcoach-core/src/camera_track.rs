//! Moving-camera (PTZ) tracking: per-frame homography from a reference frame.
//!
//! The camera pans, tilts and zooms following the action. One reference frame is
//! chosen (where the paint is visible and the coach calibrated the rim and the
//! paint corners). For every sampled frame we estimate the homography `H` that
//! maps reference-frame pixels to that frame's pixels. Ball and player positions
//! are mapped back to reference-frame coordinates, where the fixed-camera
//! geometry (paint homography, 3D parabola fit, rim) applies unchanged.
//!
//! Features are SIFT keypoints on the floor only (wood and painted area), with
//! the score bug, lineup overlay and corner logos masked out. Frame-to-frame
//! matches are accumulated; when the reference frame can be matched directly and
//! the result agrees with the accumulated homography (corner distance check),
//! the track re-anchors to remove drift.

use crate::img::{
    hsv_in_range, map_points, mat3_inv, mat3_mul, morph_close, morph_open, resize, Frame, Mat3,
    ResizeMode,
};
use crate::video::{probe, VideoReader};
use anyhow::{anyhow, Result};
use ndarray::Array2;
use pure_sift::{
    estimate_homography_ransac_with_seed, match_descriptors_with_options, SiftConfig, SiftFeature,
    MatchOptions,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const WOOD_LO: [u8; 3] = [8, 25, 110];
const WOOD_HI: [u8; 3] = [32, 150, 255];
const BLUE_LO: [u8; 3] = [90, 70, 60];
const BLUE_HI: [u8; 3] = [128, 255, 255];
const WHITE_LO: [u8; 3] = [0, 0, 140];
const WHITE_HI: [u8; 3] = [180, 60, 255];

const MIN_F2F_INLIERS: usize = 12;
const MIN_REF_INLIERS: usize = 25;
const STRONG_REF_INLIERS: usize = 40;
const RATIO: f32 = 0.75;
const RANSAC_PX: f32 = 3.0;
const MAX_FEATURES: usize = 900;

#[derive(Clone, Debug, Default)]
pub struct TrackResult {
    pub ref_frame: i64,
    pub homographies: HashMap<i64, Mat3>,
    pub modes: HashMap<i64, String>,
    pub tracked: usize,
    pub lost: usize,
    pub ref_features: usize,
    pub coverage: f64,
}

/// Mask of the wooden floor and painted area, without overlays.
pub fn floor_mask(frame: &Frame) -> Vec<u8> {
    let (w, h) = (frame.width, frame.height);
    let wood = hsv_in_range(frame, WOOD_LO, WOOD_HI);
    let blue = hsv_in_range(frame, BLUE_LO, BLUE_HI);
    let white = hsv_in_range(frame, WHITE_LO, WHITE_HI);
    let mut m: Vec<u8> = (0..w * h)
        .map(|i| if wood[i] > 0 || blue[i] > 0 || white[i] > 0 { 255 } else { 0 })
        .collect();
    let k = ((h.min(w) as f64 * 0.012).round() as usize).max(3) | 1;
    m = morph_close(&m, w, h, k);
    m = morph_open(&m, w, h, 5);
    let y_cut = (0.86 * h as f64) as usize;
    for y in y_cut.min(h)..h {
        for x in 0..w {
            m[y * w + x] = 0;
        }
    }
    let x_cut = (0.78 * w as f64) as usize;
    for y in 0..h {
        for x in x_cut.min(w)..w {
            m[y * w + x] = 0;
        }
    }
    let y_tl = (0.14 * h as f64) as usize;
    let x_tl = (0.2 * w as f64) as usize;
    for y in 0..y_tl.min(h) {
        for x in 0..x_tl.min(w) {
            m[y * w + x] = 0;
        }
    }
    let y_tr = (0.12 * h as f64) as usize;
    let x_tr = (0.84 * w as f64) as usize;
    for y in 0..y_tr.min(h) {
        for x in x_tr.min(w)..w {
            m[y * w + x] = 0;
        }
    }
    m
}

pub fn invert_h(h: &Mat3) -> Option<Mat3> {
    let inv = mat3_inv(h)?;
    if inv.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    Some(inv)
}

fn corners(w: usize, h: usize) -> [(f64, f64); 4] {
    [(0.0, 0.0), (w as f64, 0.0), (w as f64, h as f64), (0.0, h as f64)]
}

/// Reject homographies that jump, flip or scale wildly in one step.
pub fn sane_motion(g: &Mat3, w: usize, h: usize) -> bool {
    if g.iter().flatten().any(|v| !v.is_finite()) {
        return false;
    }
    let c0 = corners(w, h);
    let c = map_points(g, &c0);
    if c.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return false;
    }
    let mut shift = 0.0;
    for i in 0..4 {
        shift += ((c[i].0 - c0[i].0).powi(2) + (c[i].1 - c0[i].1).powi(2)).sqrt();
    }
    shift /= 4.0;
    if shift > 0.45 * w as f64 {
        return false;
    }
    let area0 = (w * h) as f64;
    let area1 = 0.5
        * ((c[1].0 - c[0].0) * (c[2].1 - c[0].1) - (c[2].0 - c[0].0) * (c[1].1 - c[0].1)).abs()
        + 0.5
            * ((c[2].0 - c[0].0) * (c[3].1 - c[0].1) - (c[3].0 - c[0].0) * (c[2].1 - c[0].1)).abs();
    let ratio = area1 / area0;
    if !(0.55..=1.8).contains(&ratio) {
        return false;
    }
    let det = g[0][0] * g[1][1] - g[0][1] * g[1][0];
    det > 0.0
}

pub fn corner_distance(ha: &Mat3, hb: &Mat3, w: usize, h: usize) -> f64 {
    let c0 = corners(w, h);
    let a = map_points(ha, &c0);
    let b = map_points(hb, &c0);
    let mut sum = 0.0;
    for i in 0..4 {
        sum += ((a[i].0 - b[i].0).powi(2) + (a[i].1 - b[i].1).powi(2)).sqrt();
    }
    sum / 4.0
}

fn gray_array(frame: &Frame) -> Array2<f32> {
    let (w, h) = (frame.width, frame.height);
    let mut data = Vec::with_capacity(w * h);
    for i in 0..w * h {
        let p = i * 3;
        let r = frame.data[p] as f32;
        let g = frame.data[p + 1] as f32;
        let b = frame.data[p + 2] as f32;
        data.push((0.299 * r + 0.587 * g + 0.114 * b) / 255.0);
    }
    Array2::from_shape_vec((h, w), data).expect("gray buffer matches frame size")
}

struct Matcher {
    w: usize,
    h: usize,
    sift: pure_sift::Sift,
    match_opts: MatchOptions,
}

impl Matcher {
    fn new(track_w: usize, track_h: usize) -> Self {
        let cfg = SiftConfig::default()
            .octaves(4)
            .scales(3)
            .contrast_threshold(0.02)
            .upsample_first_octave(true);
        let sift = pure_sift::Sift::new(cfg).expect("valid SIFT config");
        Matcher { w: track_w, h: track_h, sift, match_opts: MatchOptions { ratio: RATIO, mutual: false } }
    }

    fn features(&self, img: &Frame, region: Option<&[u8]>) -> Option<Vec<SiftFeature>> {
        let mask = floor_mask(img);
        let gray = gray_array(img);
        let mut feats = self.sift.detect_and_compute(&gray);
        let (w, h) = (self.w, self.h);
        feats.retain(|f| {
            let x = f.x.round() as i64;
            let y = f.y.round() as i64;
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return false;
            }
            let idx = y as usize * w + x as usize;
            if mask[idx] == 0 {
                return false;
            }
            if let Some(r) = region {
                if r[idx] == 0 {
                    return false;
                }
            }
            true
        });
        if feats.len() < 8 {
            return None;
        }
        feats.sort_by(|a, b| b.response.partial_cmp(&a.response).unwrap_or(std::cmp::Ordering::Equal));
        feats.truncate(MAX_FEATURES);
        Some(feats)
    }

    fn homography(&self, fa: Option<&Vec<SiftFeature>>, fb: Option<&Vec<SiftFeature>>, min_inliers: usize) -> (Option<Mat3>, usize) {
        let (a, b) = match (fa, fb) {
            (Some(a), Some(b)) if a.len() >= 8 && b.len() >= 8 => (a, b),
            _ => return (None, 0),
        };
        let matches = match_descriptors_with_options(a, b, self.match_opts);
        if matches.len() < 8 {
            return (None, 0);
        }
        let (inliers, h) = estimate_homography_ransac_with_seed(&matches, RANSAC_PX, 0x51C0_FFEE);
        let h = match h {
            Some(h) => h,
            None => return (None, 0),
        };
        let inl = inliers.len();
        if inl < min_inliers {
            return (None, inl);
        }
        let m = h.matrix;
        let mat: Mat3 = [
            [m[0][0] as f64, m[0][1] as f64, m[0][2] as f64],
            [m[1][0] as f64, m[1][1] as f64, m[1][2] as f64],
            [m[2][0] as f64, m[2][1] as f64, m[2][2] as f64],
        ];
        if mat.iter().flatten().any(|v| !v.is_finite()) {
            return (None, 0);
        }
        (Some(mat), inl)
    }
}

fn stream_frames(
    video_path: &Path,
    indices: &[i64],
    track_w: usize,
    track_h: usize,
    mut cb: impl FnMut(i64, Frame) -> Result<()>,
) -> Result<()> {
    if indices.is_empty() {
        return Ok(());
    }
    let want: HashSet<i64> = indices.iter().copied().collect();
    let last = *indices.iter().max().unwrap();
    let mut reader = VideoReader::open(video_path)?;
    let mut idx = 0i64;
    while idx <= last {
        let frame = match reader.next_frame() {
            Some(f) => f,
            None => break,
        };
        if want.contains(&idx) {
            let small = if frame.width == track_w && frame.height == track_h {
                frame
            } else {
                resize(&frame, track_w, track_h, ResizeMode::Area)
            };
            cb(idx, small)?;
        }
        idx += 1;
    }
    Ok(())
}

fn read_frames(video_path: &Path, indices: &[i64], track_w: usize, track_h: usize) -> Result<HashMap<i64, Frame>> {
    let mut out = HashMap::new();
    stream_frames(video_path, indices, track_w, track_h, |i, f| {
        out.insert(i, f);
        Ok(())
    })?;
    Ok(out)
}

fn identity() -> Mat3 {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

#[allow(clippy::too_many_arguments)]
pub fn track_camera(
    video_path: &Path,
    ref_frame: i64,
    stride: i64,
    work_w: usize,
    work_h: usize,
    track_width: usize,
    _court_polygon: Option<&[(f64, f64)]>,
    mut progress: Option<&mut dyn FnMut(f64)>,
) -> Result<TrackResult> {
    let info = probe(video_path)?;
    let total = info.frames;
    if total <= 0 {
        return Err(anyhow!("Cannot read frame count: {}", video_path.display()));
    }
    let ref_frame = ref_frame.clamp(0, total - 1);
    let stride = stride.max(1);

    let mut track_w = track_width.min(work_w);
    track_w -= track_w % 2;
    let mut track_h = ((work_h as f64 * track_w as f64 / work_w as f64).round() as usize).max(2);
    track_h -= track_h % 2;
    let s = track_w as f64 / work_w as f64;
    let smat: Mat3 = [[s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, 1.0]];
    let sinv: Mat3 = [[1.0 / s, 0.0, 0.0], [0.0, 1.0 / s, 0.0], [0.0, 0.0, 1.0]];

    let mut sampled: Vec<i64> = (0..total).step_by(stride as usize).collect();
    if !sampled.contains(&ref_frame) {
        sampled.push(ref_frame);
        sampled.sort();
    }
    let before: Vec<i64> = sampled.iter().copied().filter(|&i| i < ref_frame).collect();
    let after: Vec<i64> = sampled.iter().copied().filter(|&i| i >= ref_frame).collect();

    let matcher = Matcher::new(track_w, track_h);
    let mut result = TrackResult { ref_frame, ..Default::default() };
    let mut h_track: HashMap<i64, Mat3> = HashMap::new();
    let mut modes: HashMap<i64, String> = HashMap::new();

    let to_work = |h: &Mat3| -> Mat3 { mat3_mul(&mat3_mul(&sinv, h), &smat) };

    let top_cut = (0.18 * track_h as f64) as usize;
    let mut frame_region = vec![0u8; track_w * track_h];
    for y in top_cut.min(track_h)..track_h {
        for x in 0..track_w {
            frame_region[y * track_w + x] = 255;
        }
    }

    let ref_img = read_frames(video_path, &[ref_frame], track_w, track_h)?
        .remove(&ref_frame)
        .ok_or_else(|| anyhow!("Cannot read reference frame {ref_frame}"))?;
    let ref_feat = matcher.features(&ref_img, Some(&frame_region));
    result.ref_features = ref_feat.as_ref().map(|f| f.len()).unwrap_or(0);
    h_track.insert(ref_frame, identity());
    modes.insert(ref_frame, "ref".to_string());

    let mut done = 0usize;
    let total_steps = (sampled.len().saturating_sub(1)).max(1);
    let mut tick = |progress: &mut Option<&mut dyn FnMut(f64)>| {
        done += 1;
        if let Some(p) = progress.as_deref_mut() {
            p((done as f64 / total_steps as f64).min(1.0));
        }
    };

    let try_ref = |feat: &Option<Vec<SiftFeature>>, h_acc: Option<&Mat3>, tol: f64| -> Option<Mat3> {
        let (hr, inl) = matcher.homography(ref_feat.as_ref(), feat.as_ref(), MIN_REF_INLIERS);
        let hr = hr?;
        if !sane_motion(&hr, track_w, track_h) {
            return None;
        }
        if inl >= STRONG_REF_INLIERS {
            return Some(hr);
        }
        if let Some(acc) = h_acc {
            if corner_distance(&hr, acc, track_w, track_h) > tol * track_w as f64 {
                return None;
            }
        }
        Some(hr)
    };

    // Forward from the reference frame.
    {
        let mut prev_feat = ref_feat.clone();
        let mut h_cur = identity();
        let mut last_good: Option<Mat3> = None;
        let fwd_indices: Vec<i64> = after.iter().copied().skip(1).collect();
        stream_frames(video_path, &fwd_indices, track_w, track_h, |i, frame| {
            let feat = matcher.features(&frame, Some(&frame_region));
            let (g, _inl) = matcher.homography(prev_feat.as_ref(), feat.as_ref(), MIN_F2F_INLIERS);
            let mut mode = "lost";
            if let Some(g) = g {
                if sane_motion(&g, track_w, track_h) {
                    h_cur = mat3_mul(&g, &h_cur);
                    mode = "f2f";
                    prev_feat = feat.clone();
                }
            }
            let (acc, tol) = if mode != "lost" { (Some(h_cur), 0.06) } else { (last_good, 0.15) };
            if let Some(hr) = try_ref(&feat, acc.as_ref(), tol) {
                h_cur = hr;
                mode = "ref";
                prev_feat = feat.clone();
            }
            modes.insert(i, mode.to_string());
            if mode != "lost" {
                h_track.insert(i, h_cur);
                last_good = Some(h_cur);
            }
            tick(&mut progress);
            Ok(())
        })?;
    }

    // Backward from the reference frame, reading windows in ascending order.
    if !before.is_empty() {
        let window = 240i64;
        let mut edge_feat = ref_feat.clone();
        let mut h_cur = identity();
        let mut last_good: Option<Mat3> = None;
        let mut end = ref_frame;
        while end > before[0] {
            let start = before[0].max(end - window * stride);
            let idxs: Vec<i64> = before.iter().copied().filter(|&i| i >= start && i < end).collect();
            if idxs.is_empty() {
                break;
            }
            let frames = read_frames(video_path, &idxs, track_w, track_h)?;
            for &i in idxs.iter().rev() {
                let frame = match frames.get(&i) {
                    Some(f) => f,
                    None => {
                        modes.insert(i, "lost".to_string());
                        tick(&mut progress);
                        continue;
                    }
                };
                let feat = matcher.features(frame, Some(&frame_region));
                let (g, _inl) = matcher.homography(feat.as_ref(), edge_feat.as_ref(), MIN_F2F_INLIERS);
                let mut mode = "lost";
                if let Some(g) = g {
                    if let Some(ginv) = invert_h(&g) {
                        if sane_motion(&ginv, track_w, track_h) {
                            h_cur = mat3_mul(&ginv, &h_cur);
                            mode = "f2f";
                            edge_feat = feat.clone();
                        }
                    }
                }
                let (acc, tol) = if mode != "lost" { (Some(h_cur), 0.06) } else { (last_good, 0.15) };
                if let Some(hr) = try_ref(&feat, acc.as_ref(), tol) {
                    h_cur = hr;
                    mode = "ref";
                    edge_feat = feat.clone();
                }
                modes.insert(i, mode.to_string());
                if mode != "lost" {
                    h_track.insert(i, h_cur);
                    last_good = Some(h_cur);
                }
                tick(&mut progress);
            }
            end = start;
        }
    }

    for &i in &sampled {
        match h_track.get(&i) {
            None => {
                result.modes.insert(i, modes.get(&i).cloned().unwrap_or_else(|| "lost".to_string()));
                result.lost += 1;
            }
            Some(h) => {
                result.homographies.insert(i, to_work(h));
                result.modes.insert(i, modes.get(&i).cloned().unwrap_or_else(|| "f2f".to_string()));
                result.tracked += 1;
            }
        }
    }
    result.coverage = ((result.tracked as f64 / sampled.len().max(1) as f64) * 1000.0).round() / 1000.0;
    Ok(result)
}
