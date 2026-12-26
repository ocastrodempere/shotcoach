//! Moving-camera (PTZ) tracking: per-frame homography from a reference frame,
//! estimated with pure-Rust FAST + rotated BRIEF features, brute-force Hamming
//! matching and RANSAC homography. Follows the legacy SIFT tracker's policy
//! (forward/backward chains from the reference frame, direct re-anchoring when
//! the reference matches strongly, sanity checks on every step).

use std::collections::HashMap;
use std::path::Path;

use crate::detect::bgr_to_hsv;
use crate::geom::{homography_from_4, homography_lsq, mat3_apply, mat3_inv, mat3_mul, Mat3};
use crate::video::FrameStream;

const MIN_F2F_INLIERS: usize = 12;
const MIN_REF_INLIERS: usize = 25;
const STRONG_REF_INLIERS: usize = 40;
const RATIO: f32 = 0.75;
const RANSAC_PX: f32 = 3.0;
const MAX_FEATURES: usize = 600;

#[derive(Clone)]
pub struct Features {
    pub pts: Vec<(f32, f32)>,
    pub desc: Vec<[u64; 4]>,
}

impl Features {
    fn len(&self) -> usize {
        self.pts.len()
    }
}

pub struct TrackResult {
    pub homographies: HashMap<i32, Mat3>,
    pub tracked: usize,
    pub lost: usize,
    pub coverage: f64,
    pub ref_features: usize,
}

pub struct TrackParams {
    pub ref_frame: i32,
    pub stride: i64,
    pub work_w: i64,
    pub work_h: i64,
    pub track_width: i64,
}

fn identity() -> Mat3 {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}

// ── Floor mask (wood / painted blue / white lines, overlays cut out) ─────────
fn floor_mask(bgr: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut m = vec![0u8; w * h];
    for i in 0..w * h {
        let (hh, s, v) = bgr_to_hsv(bgr[i * 3], bgr[i * 3 + 1], bgr[i * 3 + 2]);
        let wood = hh >= 8 && hh <= 32 && s >= 25 && s <= 150 && v >= 110;
        let blue = hh >= 90 && hh <= 128 && s >= 70 && v >= 60;
        let white = v >= 140 && s <= 60;
        if wood || blue || white {
            m[i] = 1;
        }
    }
    let k = ((h.min(w) as f64 * 0.012).round() as usize).max(3) | 1;
    // close(k) = dilate then erode
    let dil = morph_max(&m, w, h, k, true);
    let closed = morph_min(&dil, w, h, k, true);
    // open(5) = erode(5) then dilate(5); use k=5
    let er = morph_min(&closed, w, h, 5, false);
    let mut opened = morph_max(&er, w, h, 5, false);
    for y in (0.86 * h as f64) as usize..h {
        for x in 0..w {
            opened[y * w + x] = 0;
        }
    }
    for y in 0..h {
        for x in (0.78 * w as f64) as usize..w {
            opened[y * w + x] = 0;
        }
    }
    for y in 0..(0.14 * h as f64) as usize {
        for x in 0..(0.20 * w as f64) as usize {
            opened[y * w + x] = 0;
        }
    }
    for y in 0..(0.12 * h as f64) as usize {
        for x in (0.84 * w as f64) as usize..w {
            opened[y * w + x] = 0;
        }
    }
    opened
}

fn morph_max(m: &[u8], w: usize, h: usize, k: usize, border_max: bool) -> Vec<u8> {
    let r = (k / 2) as isize;
    let mut tmp = vec![0u8; w * h];
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut v = 0u8;
            for dx in -r..=r {
                let nx = x as isize + dx;
                if nx < 0 || nx >= w as isize {
                    if border_max { v = 1; break; }
                    continue;
                }
                if m[y * w + nx as usize] != 0 { v = 1; break; }
            }
            tmp[y * w + x] = v;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut v = 0u8;
            for dy in -r..=r {
                let ny = y as isize + dy;
                if ny < 0 || ny >= h as isize {
                    if border_max { v = 1; break; }
                    continue;
                }
                if tmp[ny as usize * w + x] != 0 { v = 1; break; }
            }
            out[y * w + x] = v;
        }
    }
    out
}

fn morph_min(m: &[u8], w: usize, h: usize, k: usize, border_max: bool) -> Vec<u8> {
    // erosion: pixel stays 1 only if all neighbours are 1; out-of-bounds is treated like the DFS border
    let r = (k / 2) as isize;
    let mut tmp = vec![0u8; w * h];
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut v = 1u8;
            for dx in -r..=r {
                let nx = x as isize + dx;
                if nx < 0 || nx >= w as isize {
                    if !border_max { v = 0; break; }
                    continue;
                }
                if m[y * w + nx as usize] == 0 { v = 0; break; }
            }
            tmp[y * w + x] = v;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut v = 1u8;
            for dy in -r..=r {
                let ny = y as isize + dy;
                if ny < 0 || ny >= h as isize {
                    if !border_max { v = 0; break; }
                    continue;
                }
                if tmp[ny as usize * w + x] == 0 { v = 0; break; }
            }
            out[y * w + x] = v;
        }
    }
    out
}

// ── FAST-9 corners ───────────────────────────────────────────────────────────
const CIRCLE: [(i32, i32); 16] = [
    (0, -3), (1, -3), (2, -2), (3, -1), (3, 0), (3, 1), (2, 2), (1, 3),
    (0, 3), (-1, 3), (-2, 2), (-3, 1), (-3, 0), (-3, -1), (-2, -2), (-1, -3),
];

fn fast_corners(gray: &[u8], mask: &[u8], w: usize, h: usize, threshold: i32) -> Vec<(usize, usize, i32)> {
    let mut out = Vec::new();
    for y in 4..h.saturating_sub(4) {
        for x in 4..w.saturating_sub(4) {
            if mask[y * w + x] == 0 {
                continue;
            }
            let p = gray[y * w + x] as i32;
            let mut vals = [0i32; 16];
            for (i, &(dx, dy)) in CIRCLE.iter().enumerate() {
                vals[i] = gray[(y as i32 + dy) as usize * w + (x as i32 + dx) as usize] as i32 - p;
            }
            // 9 contiguous brighter or darker
            let mut best_arc = 0i32;
            'outer: for start in 0..16 {
                let sign = if vals[start] >= 0 { 1 } else { -1 };
                let mut score = i32::MAX;
                for k in 0..9 {
                    let v = vals[(start + k) % 16] * sign;
                    if v < threshold {
                        continue 'outer;
                    }
                    if v < score {
                        score = v;
                    }
                }
                if score > best_arc {
                    best_arc = score;
                }
            }
            if best_arc > 0 {
                out.push((x, y, best_arc));
            }
        }
    }
    out
}

fn select_corners(mut cands: Vec<(usize, usize, i32)>, w: usize, h: usize) -> Vec<(f32, f32)> {
    // score map for non-max suppression (3x3)
    let mut score = vec![0i32; w * h];
    for &(x, y, s) in &cands {
        score[y * w + x] = s;
    }
    cands.retain(|&(x, y, s)| {
        let mut keep = true;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = (x as i32 + dx) as usize;
                let ny = (y as i32 + dy) as usize;
                if score[ny * w + nx] > s {
                    keep = false;
                    break;
                }
            }
            if !keep {
                break;
            }
        }
        keep
    });
    cands.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)).then(a.0.cmp(&b.0)));
    // spatial bucket selection: one point per 4px cell, up to MAX_FEATURES
    let mut taken: HashMap<(usize, usize), ()> = HashMap::new();
    let mut pts = Vec::with_capacity(MAX_FEATURES);
    for (x, y, _) in cands {
        let key = (x / 3, y / 3);
        if taken.contains_key(&key) {
            continue;
        }
        taken.insert(key, ());
        pts.push((x as f32, y as f32));
        if pts.len() >= MAX_FEATURES {
            break;
        }
    }
    pts
}

fn integral(gray: &[u8], w: usize, h: usize) -> Vec<u32> {
    let mut ii = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0u32;
        for x in 0..w {
            row += gray[y * w + x] as u32;
            ii[(y + 1) * (w + 1) + (x + 1)] = ii[y * (w + 1) + (x + 1)] + row;
        }
    }
    ii
}

#[inline]
fn box_avg(ii: &[u32], w: usize, x: i32, y: i32) -> i32 {
    // 3x3 box average centred at (x, y) using summed-area table
    let x0 = (x - 1).max(0) as usize;
    let y0 = (y - 1).max(0) as usize;
    let x1 = (x + 2).max(0) as usize;
    let y1 = (y + 2).max(0) as usize;
    let stride = w + 1;
    let sum = ii[y1 * stride + x1] + ii[y0 * stride + x0] - ii[y0 * stride + x1] - ii[y1 * stride + x0];
    (sum / 9) as i32
}

/// Deterministic BRIEF pair table (dx, dy) rotated by orientation.
fn brief_pairs() -> &'static [(f32, f32, f32, f32); 256] {
    use std::sync::OnceLock;
    static PAIRS: OnceLock<[(f32, f32, f32, f32); 256]> = OnceLock::new();
    PAIRS.get_or_init(|| {
        let mut state: u64 = 0x9e3779b97f4a7c15;
        let mut next = || -> f32 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (((state >> 33) as u32) as f32 / (u32::MAX >> 1) as f32) * 2.0 - 1.0
        };
        let mut out = [(0.0f32, 0.0f32, 0.0f32, 0.0f32); 256];
        for p in out.iter_mut() {
            loop {
                let ax = next() * 9.0;
                let ay = next() * 9.0;
                let bx = next() * 9.0;
                let by = next() * 9.0;
                if ax * ax + ay * ay <= 81.0 && bx * bx + by * by <= 81.0 && (ax - bx).abs() + (ay - by).abs() > 2.0 {
                    *p = (ax, ay, bx, by);
                    break;
                }
            }
        }
        out
    })
}

/// Describe one keypoint (already has orientation).
fn describe(ii: &[u32], w: usize, x: f32, y: f32, angle: f32) -> [u64; 4] {
    let (s, c) = angle.sin_cos();
    let pairs = brief_pairs();
    let mut desc = [0u64; 4];
    for (bit, &(ax, ay, bx, by)) in pairs.iter().enumerate() {
        let rax = c * ax - s * ay;
        let ray = s * ax + c * ay;
        let rbx = c * bx - s * by;
        let rby = s * bx + c * by;
        let va = box_avg(ii, w, (x + rax).round() as i32, (y + ray).round() as i32);
        let vb = box_avg(ii, w, (x + rbx).round() as i32, (y + rby).round() as i32);
        if va < vb {
            desc[bit / 64] |= 1u64 << (bit % 64);
        }
    }
    desc
}

fn orientation(gray: &[u8], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let xi = x.round() as i32;
    let yi = y.round() as i32;
    let r = 7i32;
    let mut m10 = 0.0f64;
    let mut m01 = 0.0f64;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy > r * r {
                continue;
            }
            let nx = xi + dx;
            let ny = yi + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let v = gray[ny as usize * w + nx as usize] as f64;
            m10 += dx as f64 * v;
            m01 += dy as f64 * v;
        }
    }
    m01.atan2(m10) as f32
}

/// Features of one BGR frame at w × h.
pub fn compute_features(bgr: &[u8], w: usize, h: usize) -> Features {
    let mut gray = vec![0u8; w * h];
    for i in 0..w * h {
        let b = bgr[i * 3] as u32;
        let g = bgr[i * 3 + 1] as u32;
        let r = bgr[i * 3 + 2] as u32;
        gray[i] = ((r * 299 + g * 587 + b * 114) / 1000) as u8;
    }
    let mut mask = floor_mask(bgr, w, h);
    // region: top 18% cut out (score bugs and lineup overlays)
    let top_cut = (0.18 * h as f64) as usize;
    for y in 0..top_cut {
        for x in 0..w {
            mask[y * w + x] = 0;
        }
    }
    let corners = fast_corners(&gray, &mask, w, h, 18);
    let pts = select_corners(corners, w, h);
    let ii = integral(&gray, w, h);
    let mut desc = Vec::with_capacity(pts.len());
    for &(x, y) in &pts {
        let ang = orientation(&gray, w, h, x, y);
        desc.push(describe(&ii, w, x, y, ang));
    }
    Features { pts, desc }
}

#[inline]
fn hamming(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    (a[0] ^ b[0]).count_ones() + (a[1] ^ b[1]).count_ones() + (a[2] ^ b[2]).count_ones() + (a[3] ^ b[3]).count_ones()
}

/// Ratio-test matches between two feature sets: (index in a, index in b).
fn match_features(fa: &Features, fb: &Features) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if fa.len() < 8 || fb.len() < 8 {
        return out;
    }
    for i in 0..fa.len() {
        let mut best = (u32::MAX, usize::MAX);
        let mut second = u32::MAX;
        for j in 0..fb.len() {
            let d = hamming(&fa.desc[i], &fb.desc[j]);
            if d < best.0 {
                second = best.0;
                best = (d, j);
            } else if d < second {
                second = d;
            }
        }
        if best.1 == usize::MAX {
            continue;
        }
        if second == u32::MAX || (best.0 as f32) < RATIO * (second as f32) {
            out.push((i, best.1));
        }
    }
    out
}

fn corners(w: f32, h: f32) -> [(f32, f32); 4] {
    [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
}

fn sane_motion(g: &Mat3, w: f32, h: f32) -> bool {
    if g.iter().flatten().any(|v| !v.is_finite()) {
        return false;
    }
    let c0 = corners(w, h);
    let mut mapped = [(0.0f32, 0.0f32); 4];
    for i in 0..4 {
        let (mx, my) = mat3_apply(g, c0[i].0 as f64, c0[i].1 as f64);
        if !mx.is_finite() || !my.is_finite() {
            return false;
        }
        mapped[i] = (mx as f32, my as f32);
    }
    let mut shift = 0.0f32;
    for i in 0..4 {
        shift += ((mapped[i].0 - c0[i].0).powi(2) + (mapped[i].1 - c0[i].1).powi(2)).sqrt();
    }
    if shift / 4.0 > 0.45 * w {
        return false;
    }
    let area0 = (w * h) as f32;
    let tri1 = 0.5 * ((mapped[1].0 - mapped[0].0) * (mapped[2].1 - mapped[0].1) - (mapped[2].0 - mapped[0].0) * (mapped[1].1 - mapped[0].1)).abs();
    let tri2 = 0.5 * ((mapped[2].0 - mapped[0].0) * (mapped[3].1 - mapped[0].1) - (mapped[3].0 - mapped[0].0) * (mapped[2].1 - mapped[0].1)).abs();
    let ratio = (tri1 + tri2) / area0;
    if !(0.55..=1.8).contains(&ratio) {
        return false;
    }
    let det = g[0][0] * g[1][1] - g[0][1] * g[1][0];
    det > 0.0
}

fn corner_distance(ha: &Mat3, hb: &Mat3, w: f32, h: f32) -> f32 {
    let c = corners(w, h);
    let mut sum = 0.0f32;
    for &(x, y) in &c {
        let a = mat3_apply(ha, x as f64, y as f64);
        let b = mat3_apply(hb, x as f64, y as f64);
        sum += (((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()) as f32;
    }
    sum / 4.0
}

/// RANSAC homography between two feature sets. Returns (H, inliers).
pub fn match_homography(fa: &Features, fb: &Features, min_inliers: usize) -> Option<(Mat3, usize)> {
    let matches = match_features(fa, fb);
    if matches.len() < 8 {
        return None;
    }
    let src: Vec<[f64; 2]> = matches.iter().map(|&(i, _)| [fa.pts[i].0 as f64, fa.pts[i].1 as f64]).collect();
    let dst: Vec<[f64; 2]> = matches.iter().map(|&(_, j)| [fb.pts[j].0 as f64, fb.pts[j].1 as f64]).collect();
    let n = matches.len();
    let mut state: u64 = 0x2545F4914F6CDD1D;
    let mut next = || -> usize {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 33) as usize) % n
    };
    let count_inliers = |h: &Mat3| -> usize {
        let mut cnt = 0;
        for k in 0..n {
            let (u, v) = mat3_apply(h, src[k][0], src[k][1]);
            if !u.is_finite() || !v.is_finite() {
                continue;
            }
            if ((u - dst[k][0]).powi(2) + (v - dst[k][1]).powi(2)).sqrt() <= RANSAC_PX as f64 {
                cnt += 1;
            }
        }
        cnt
    };
    let mut best: Option<(Mat3, usize)> = None;
    for _ in 0..300 {
        let mut idx = [0usize; 4];
        let mut ok = true;
        for k in 0..4 {
            idx[k] = next();
            for j in 0..k {
                if idx[j] == idx[k] {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if !ok {
            continue;
        }
        let s4 = [src[idx[0]], src[idx[1]], src[idx[2]], src[idx[3]]];
        let d4 = [dst[idx[0]], dst[idx[1]], dst[idx[2]], dst[idx[3]]];
        let Some(h) = homography_from_4(&s4, &d4) else { continue };
        if h.iter().flatten().any(|v| !v.is_finite()) {
            continue;
        }
        let inl = count_inliers(&h);
        if inl > best.as_ref().map(|b| b.1).unwrap_or(0) {
            best = Some((h, inl));
        }
    }
    let (mut h, mut inl) = best?;
    if inl < min_inliers {
        return None;
    }
    // Refine on all inliers (least squares) and re-count.
    let mut s_in = Vec::new();
    let mut d_in = Vec::new();
    for k in 0..n {
        let (u, v) = mat3_apply(&h, src[k][0], src[k][1]);
        if u.is_finite() && ((u - dst[k][0]).powi(2) + (v - dst[k][1]).powi(2)).sqrt() <= RANSAC_PX as f64 {
            s_in.push(src[k]);
            d_in.push(dst[k]);
        }
    }
    if let Some(h2) = homography_lsq(&s_in, &d_in) {
        let in2 = count_inliers(&h2);
        if in2 >= inl {
            h = h2;
            inl = in2;
        }
    }
    if inl < min_inliers {
        return None;
    }
    Some((h, inl))
}

/// Estimate the homography reference→frame for every sampled frame.
pub fn track_camera(video: &Path, params: &TrackParams, mut progress: impl FnMut(f64)) -> Result<TrackResult, String> {
    if !video.exists() {
        return Err(format!("Cannot open video: {}", video.display()));
    }
    let info = crate::video::probe(video).map_err(|e| e.to_string())?;
    let total = info.frames.max(1) as i32;
    let stride = params.stride.max(1);
    let ref_frame = (params.ref_frame.max(0).min(total - 1) / stride as i32) * stride as i32;

    let track_w = params.track_width.min(params.work_w).max(2) as usize;
    let track_w = track_w - (track_w % 2);
    let track_h = ((params.work_h as f64 * track_w as f64 / params.work_w as f64).round() as usize).max(2);
    let track_h = track_h - (track_h % 2);
    let s = track_w as f64 / params.work_w as f64;
    let to_work = |h: &Mat3| -> Mat3 {
        // S_inv @ H @ S  with S = diag(s, s, 1)
        [
            [h[0][0], h[0][1] / s, h[0][2] / s],
            [h[1][0] * s, h[1][1], h[1][2]],
            [h[2][0] * s, h[2][1], h[2][2]],
        ]
    };
    let tw = track_w as f32;
    let th = track_h as f32;

    let mut stream = FrameStream::open(video, stride, track_w, track_h).map_err(|e| e.to_string())?;
    let sampled_total = ((total + stride as i32 - 1) / stride as i32).max(1) as f64;

    let mut before: Vec<(i32, Features)> = Vec::new();
    let mut ref_feat: Option<Features> = None;
    let mut h_track: HashMap<i32, Mat3> = HashMap::new();
    let mut modes: HashMap<i32, &'static str> = HashMap::new();
    let mut state = FwdState { prev_feat: None, h_cur: identity(), last_good: None };
    let mut done = 0f64;
    let mut ref_features = 0usize;

    let try_ref = |feat: &Features, ref_f: &Features, h_acc: Option<&Mat3>, tol: f32| -> Option<Mat3> {
        let (hr, inl) = match_homography(ref_f, feat, MIN_REF_INLIERS)?;
        if !sane_motion(&hr, tw, th) {
            return None;
        }
        if inl >= STRONG_REF_INLIERS {
            return Some(hr);
        }
        if let Some(ha) = h_acc {
            if corner_distance(&hr, ha, tw, th) > tol * tw {
                return None;
            }
        }
        Some(hr)
    };

    while let Some((idx, frame)) = stream.next_frame() {
        if idx < ref_frame as i64 {
            let feat = compute_features(&frame, track_w, track_h);
            before.push((idx as i32, feat));
            done += 1.0;
            progress((done / sampled_total).min(1.0));
            continue;
        }
        if idx == ref_frame as i64 {
            let feat = compute_features(&frame, track_w, track_h);
            ref_features = feat.len();
            h_track.insert(ref_frame, identity());
            modes.insert(ref_frame, "ref");
            // Backward chain from the reference through the stored frames.
            let mut edge_feat = feat.clone();
            let mut h_cur = identity();
            let mut last_good: Option<Mat3> = None;
            for (i, f) in before.iter().rev() {
                let mut mode = "lost";
                if let Some((g, _)) = match_homography(f, &edge_feat, MIN_F2F_INLIERS) {
                    if let Some(ginv) = mat3_inv(&g) {
                        if sane_motion(&ginv, tw, th) {
                            h_cur = mat3_mul(&ginv, &h_cur);
                            mode = "f2f";
                            edge_feat = f.clone();
                        }
                    }
                }
                let h_acc = if mode != "lost" { Some(h_cur) } else { last_good };
                if let Some(hr) = try_ref(f, &feat, h_acc.as_ref(), if mode != "lost" { 0.06 } else { 0.15 }) {
                    h_cur = hr;
                    mode = "ref";
                    edge_feat = f.clone();
                }
                if mode != "lost" {
                    h_track.insert(*i, to_work(&h_cur));
                    last_good = Some(h_cur);
                }
                modes.insert(*i, if mode == "ref" { "ref" } else { if mode == "f2f" { "f2f" } else { "lost" } });
                done += 1.0;
                progress((done / sampled_total).min(1.0));
            }
            state.prev_feat = Some(feat.clone());
            state.h_cur = identity();
            state.last_good = None;
            ref_feat = Some(feat);
            done += 1.0;
            progress((done / sampled_total).min(1.0));
            continue;
        }
        // Forward from the reference.
        let feat = compute_features(&frame, track_w, track_h);
        let mut mode = "lost";
        if let Some(prev) = &state.prev_feat {
            if let Some((g, _)) = match_homography(prev, &feat, MIN_F2F_INLIERS) {
                if sane_motion(&g, tw, th) {
                    state.h_cur = mat3_mul(&g, &state.h_cur);
                    mode = "f2f";
                    state.prev_feat = Some(feat.clone());
                }
            }
        }
        let h_acc = if mode != "lost" { Some(state.h_cur) } else { state.last_good };
        if let Some(rf) = &ref_feat {
            if let Some(hr) = try_ref(&feat, rf, h_acc.as_ref(), if mode != "lost" { 0.06 } else { 0.15 }) {
                state.h_cur = hr;
                mode = "ref";
                state.prev_feat = Some(feat.clone());
            }
        }
        if mode != "lost" {
            h_track.insert(idx as i32, to_work(&state.h_cur));
            state.last_good = Some(state.h_cur);
        }
        modes.insert(idx as i32, if mode == "ref" { "ref" } else if mode == "f2f" { "f2f" } else { "lost" });
        done += 1.0;
        progress((done / sampled_total).min(1.0));
    }

    let sampled: Vec<i32> = (0..total).step_by(stride as usize).collect();
    let tracked = sampled.iter().filter(|i| h_track.contains_key(i)).count();
    let lost = sampled.len().saturating_sub(tracked);
    Ok(TrackResult {
        homographies: h_track,
        tracked,
        lost,
        coverage: (tracked as f64 / sampled.len().max(1) as f64 * 1000.0).round() / 1000.0,
        ref_features,
    })
}

struct FwdState {
    prev_feat: Option<Features>,
    h_cur: Mat3,
    last_good: Option<Mat3>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_image(w: usize, h: usize, seed: u64) -> Vec<u8> {
        // Wooden floor with line markings and random painted shapes (BGR).
        let mut img = vec![0u8; w * h * 3];
        let mut state = seed | 1;
        let mut rnd = || -> u64 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            state >> 33
        };
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                // wood: BGR ~ (50, 90, 140) with plank stripes
                let plank = ((y / 12) % 2) as u8 * 8;
                img[i] = 45 + plank;
                img[i + 1] = 85 + plank;
                img[i + 2] = 130 + plank;
            }
        }
        // white court lines
        for k in 0..6 {
            let lx = (w / 8 + k * w / 10) as i32;
            for y in 0..h {
                for dx in 0..2 {
                    let x = lx + dx;
                    if x >= 0 && (x as usize) < w {
                        let i = (y * w + x as usize) * 3;
                        img[i] = 230;
                        img[i + 1] = 230;
                        img[i + 2] = 230;
                    }
                }
            }
        }
        // random blue/red painted blobs (texture)
        for _ in 0..40 {
            let cx = (rnd() % w as u64) as i32;
            let cy = (rnd() % h as u64) as i32;
            let r = 4 + (rnd() % 10) as i32;
            let col = if rnd() % 2 == 0 { [150, 60, 40] } else { [40, 60, 150] };
            for y in (cy - r).max(0)..(cy + r).min(h as i32) {
                for x in (cx - r).max(0)..(cx + r).min(w as i32) {
                    if (x - cx).pow(2) + (y - cy).pow(2) <= r * r {
                        let i = (y as usize * w + x as usize) * 3;
                        img[i] = col[0];
                        img[i + 1] = col[1];
                        img[i + 2] = col[2];
                    }
                }
            }
        }
        img
    }

    fn warp_bgr(src: &[u8], w: usize, h: usize, h_mat: &Mat3) -> Vec<u8> {
        // destination pixel (x,y) samples source at H^-1 (x,y)
        let inv = mat3_inv(h_mat).unwrap();
        let mut out = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = mat3_apply(&inv, x as f64, y as f64);
                let sx = sx.round() as i64;
                let sy = sy.round() as i64;
                let i = (y * w + x) * 3;
                if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                    let si = (sy as usize * w + sx as usize) * 3;
                    out[i] = src[si];
                    out[i + 1] = src[si + 1];
                    out[i + 2] = src[si + 2];
                }
            }
        }
        out
    }

    #[test]
    fn features_and_homography_recover_a_camera_pan() {
        let (w, h) = (640, 360);
        let img_a = synth_image(w, h, 7);
        // Pan/zoom homography: shift right 25px, down 8px, 4% zoom.
        let known: Mat3 = [[1.04, 0.0, -25.0], [0.0, 1.04, -8.0], [0.0, 0.0, 1.0]];
        let img_b = warp_bgr(&img_a, w, h, &known);
        let fa = compute_features(&img_a, w, h);
        let fb = compute_features(&img_b, w, h);
        assert!(fa.len() > 50, "features: {}", fa.len());
        // Ignore the masked bottom/right strips by comparing inside the visible floor area.
        let (est, inliers) = match_homography(&fa, &fb, MIN_F2F_INLIERS).expect("homography");
        assert!(inliers >= 20, "inliers {inliers}");
        let mut err = 0.0;
        for &(x, y) in &[(150.0, 80.0), (400.0, 120.0), (300.0, 220.0), (500.0, 250.0)] {
            let k = mat3_apply(&known, x, y);
            let e = mat3_apply(&est, x, y);
            err += ((k.0 - e.0).powi(2) + (k.1 - e.1).powi(2)).sqrt();
        }
        err /= 4.0;
        assert!(err < 2.0, "mean corner error {err}");
    }
}
