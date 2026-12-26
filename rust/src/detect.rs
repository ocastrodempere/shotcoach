//! Ball / person detection: pure-Rust HSV blob tracker and ONNX Runtime models
//! (YOLOv8n sports ball, D-FINE basketball, BallNet PTZ) through `ort`.

use std::path::Path;
use std::sync::OnceLock;

use crate::config::MatchConfig;

#[derive(Clone, Debug, Default)]
pub struct Detection {
    /// (cx, cy, conf, w, h) in frame pixels
    pub balls: Vec<(f32, f32, f32, f32, f32)>,
    pub rims: Vec<(f32, f32, f32, f32, f32)>,
    /// (x1, y1, x2, y2, conf) in frame pixels
    pub persons: Vec<(f32, f32, f32, f32, f32)>,
}

pub trait Detector: Send {
    fn detect(&mut self, frame_idx: i64, bgr: &[u8], w: usize, h: usize) -> Detection;
}

// ── Colour helpers (OpenCV-compatible HSV) ─────────────────────────────────
#[inline]
pub fn bgr_to_hsv(b: u8, g: u8, r: u8) -> (u8, u8, u8) {
    let (rf, gf, bf) = (r as f32, g as f32, b as f32);
    let v = rf.max(gf).max(bf);
    let mn = rf.min(gf).min(bf);
    let diff = v - mn;
    let s = if v > 0.0 { (diff * 255.0 / v).round() as u8 } else { 0 };
    let mut h = 0.0f32;
    if diff > 0.0 {
        if v == rf {
            h = 60.0 * (gf - bf) / diff;
            if h < 0.0 {
                h += 360.0;
            }
        } else if v == gf {
            h = 120.0 + 60.0 * (bf - rf) / diff;
        } else {
            h = 240.0 + 60.0 * (rf - gf) / diff;
        }
    }
    let hu = (((h / 2.0).round() as i32).rem_euclid(180)) as u8;
    (hu, s, v as u8)
}

#[inline]
fn in_range(h: u8, s: u8, v: u8, lo: (u8, u8, u8), hi: (u8, u8, u8)) -> bool {
    h >= lo.0 && h <= hi.0 && s >= lo.1 && s <= hi.1 && v >= lo.2 && v <= hi.2
}

/// Binary mask of warm-orange pixels (same range as the legacy `_orange_mask`).
pub fn orange_mask(bgr: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut m = vec![0u8; w * h];
    for i in 0..w * h {
        let (hh, s, v) = bgr_to_hsv(bgr[i * 3], bgr[i * 3 + 1], bgr[i * 3 + 2]);
        if in_range(hh, s, v, (5, 70, 70), (24, 255, 255)) {
            m[i] = 1;
        }
    }
    m
}

fn morph_open_3x3(mask: &mut [u8], w: usize, h: usize) {
    // erode then dilate with a 3x3 square (border shrinks)
    let src = mask.to_vec();
    let eroded = &mut mask[..];
    for y in 0..h {
        for x in 0..w {
            let mut keep = true;
            'nb: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 || src[ny as usize * w + nx as usize] == 0 {
                        keep = false;
                        break 'nb;
                    }
                }
            }
            eroded[y * w + x] = if keep { 1 } else { 0 };
        }
    }
    let src2 = mask.to_vec();
    for y in 0..h {
        for x in 0..w {
            let mut on = false;
            'nb: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 && src2[ny as usize * w + nx as usize] != 0 {
                        on = true;
                        break 'nb;
                    }
                }
            }
            mask[y * w + x] = if on { 1 } else { 0 };
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub cx: f64,
    pub cy: f64,
    pub area: f64,
    pub roundness: f64,
    pub x0: usize,
    pub x1: usize,
    pub y0: usize,
    pub y1: usize,
}

/// Connected blobs in a binary mask.
pub fn mask_blobs(mask: &[u8], w: usize, h: usize) -> Vec<Blob> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let max_area = 0.02 * (w * h) as f64;
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if mask[start] == 0 || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut area = 0usize;
        let mut sx = 0usize;
        let mut sy = 0usize;
        let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0usize, usize::MAX, 0usize);
        while let Some(idx) = stack.pop() {
            let x = idx % w;
            let y = idx / w;
            area += 1;
            sx += x;
            sy += y;
            if x < x0 { x0 = x; }
            if x > x1 { x1 = x; }
            if y < y0 { y0 = y; }
            if y > y1 { y1 = y; }
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx >= 0 && ny >= 0 && nx < w as i32 && ny < h as i32 {
                    let ni = ny as usize * w + nx as usize;
                    if mask[ni] != 0 && !seen[ni] {
                        seen[ni] = true;
                        stack.push(ni);
                    }
                }
            }
        }
        let area_f = area as f64;
        if area_f < 10.0 || area_f > max_area {
            continue;
        }
        let bw = (x1 - x0 + 1) as f64;
        let bh = (y1 - y0 + 1) as f64;
        let r = bw.max(bh) * 0.5;
        if r <= 0.0 {
            continue;
        }
        let roundness = area_f / (std::f64::consts::PI * r * r);
        if roundness < 0.28 {
            continue;
        }
        out.push(Blob { cx: sx as f64 / area as f64, cy: sy as f64 / area as f64, area: area_f, roundness, x0, x1, y0, y1 });
    }
    out
}

/// Sub-pixel centroid refined with saturation-weighted orange pixels inside the
/// blob box. Chroma subsampling and lossy codecs bias a plain binary centroid;
/// weighting by colour strength halves the error on real and synthetic footage.
pub fn refine_blob_centroid(bgr: &[u8], w: usize, h: usize, b: &Blob) -> (f64, f64) {
    let x0 = b.x0.saturating_sub(1);
    let x1 = (b.x1 + 1).min(w - 1);
    let y0 = b.y0.saturating_sub(1);
    let y1 = (b.y1 + 1).min(h - 1);
    let (mut sw, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let i = (y * w + x) * 3;
            let (hh, s, v) = bgr_to_hsv(bgr[i], bgr[i + 1], bgr[i + 2]);
            if hh >= 3 && hh <= 28 && s >= 45 && v >= 45 {
                let weight = (s as f64 / 255.0).powi(2) * (v as f64 / 255.0);
                sw += weight;
                sx += weight * x as f64;
                sy += weight * y as f64;
            }
        }
    }
    if sw > 1e-6 { (sx / sw, sy / sw) } else { (b.cx, b.cy) }
}

/// Stateless HSV candidate detector (all orange blobs, conf = area·roundness).
pub struct HsvCandidates;

impl Detector for HsvCandidates {
    fn detect(&mut self, _frame_idx: i64, bgr: &[u8], w: usize, h: usize) -> Detection {
        let mut mask = orange_mask(bgr, w, h);
        morph_open_3x3(&mut mask, w, h);
        let cands = mask_blobs(&mask, w, h);
        let mut balls: Vec<(f32, f32, f32, f32, f32)> = cands
            .iter()
            .map(|b| {
                let (cx, cy) = refine_blob_centroid(bgr, w, h, b);
                (cx as f32, cy as f32, (b.area * b.roundness / 1000.0) as f32, 0.0, 0.0)
            })
            .collect();
        balls.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        Detection { balls, ..Default::default() }
    }
}

/// Stateful HSV tracker: running background model + constant-velocity gating
/// (same behaviour as the legacy `_HsvTracker`).
pub struct HsvTrackerDetector {
    width: usize,
    last: Option<(i64, f32, f32)>,
    vx: f32,
    vy: f32,
    bg: Option<Vec<f32>>,
    fps: f64,
}

impl HsvTrackerDetector {
    pub fn new(width: usize) -> Self {
        HsvTrackerDetector { width, last: None, vx: 0.0, vy: 0.0, bg: None, fps: 25.0 }
    }
    fn update(&mut self, idx: i64, x: f32, y: f32, fps: f64) {
        if let Some((lf, lx, ly)) = self.last {
            let dt = (idx - lf) as f32 / fps as f32;
            if dt > 0.0 && dt <= 0.8 {
                self.vx = (x - lx) / dt;
                self.vy = (y - ly) / dt;
            }
        }
        self.last = Some((idx, x, y));
    }
}

impl HsvTrackerDetector {
    pub fn set_fps(&mut self, fps: f64) {
        self.fps = fps;
    }
}

impl Detector for HsvTrackerDetector {
    fn detect(&mut self, idx: i64, bgr: &[u8], w: usize, h: usize) -> Detection {
        let fps = self.fps;
        let mask = orange_mask(bgr, w, h);
        let n = w * h;
        match &mut self.bg {
            Some(bg) if bg.len() == n => {
                for i in 0..n {
                    let cur = if mask[i] != 0 { 1.0f32 } else { 0.0 };
                    bg[i] = bg[i] * 0.96 + cur * 0.04;
                }
            }
            _ => {
                self.bg = Some(mask.iter().map(|&v| if v != 0 { 1.0f32 } else { 0.0 }).collect());
            }
        }
        let bg = self.bg.as_ref().unwrap();
        let mut moving = vec![0u8; n];
        for i in 0..n {
            if mask[i] != 0 && bg[i] <= 0.5 {
                moving[i] = 1;
            }
        }
        let cands = mask_blobs(&moving, w, h);
        if cands.is_empty() {
            return Detection::default();
        }
        if let Some((lf, lx, ly)) = self.last {
            let gap = (idx - lf) as f32 / fps as f32;
            if gap <= 0.8 {
                let px = lx + self.vx * gap;
                let py = ly + self.vy * gap;
                let gate = ((0.06 * self.width as f32).max(24.0)) + (self.vx.hypot(self.vy)) * gap * 0.6;
                let mut best: Option<(f32, f32, f32, f32)> = None;
                for b in &cands {
                    let d = ((b.cx as f32 - px).powi(2) + (b.cy as f32 - py).powi(2)).sqrt();
                    if d < gate && (best.is_none() || d < best.unwrap().2) {
                        best = Some((b.cx as f32, b.cy as f32, d, (b.area * b.roundness / 1000.0) as f32));
                    }
                }
                if let Some((bx, by, _, conf)) = best {
                    let blob = cands
                        .iter()
                        .min_by(|a, b| {
                            ((a.cx as f32 - bx).powi(2) + (a.cy as f32 - by).powi(2))
                                .partial_cmp(&((b.cx as f32 - bx).powi(2) + (b.cy as f32 - by).powi(2)))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .unwrap();
                    let (rx, ry) = refine_blob_centroid(bgr, w, h, blob);
                    self.update(idx, rx as f32, ry as f32, fps);
                    return Detection { balls: vec![(rx as f32, ry as f32, conf, 0.0, 0.0)], ..Default::default() };
                }
            }
        }
        let best = cands
            .iter()
            .max_by(|a, b| (a.area * a.roundness).partial_cmp(&(b.area * b.roundness)).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap();
        let (cx, cy) = refine_blob_centroid(bgr, w, h, best);
        let (cx, cy) = (cx as f32, cy as f32);
        self.update(idx, cx, cy, fps);
        Detection { balls: vec![(cx, cy, (best.area * best.roundness / 1000.0) as f32, 0.0, 0.0)], ..Default::default() }
    }
}

/// Tracks ball candidates in reference-frame pixels across sampled frames.
pub struct RefTracker {
    width: f32,
    last: Option<(i64, f32, f32)>,
    vx: f32,
    vy: f32,
}

impl RefTracker {
    pub fn new(width: usize) -> Self {
        RefTracker { width: width as f32, last: None, vx: 0.0, vy: 0.0 }
    }
    pub fn update(&mut self, frame_idx: i64, cands: &[(f32, f32, f32)], fps: f64) -> Option<(f32, f32)> {
        if cands.is_empty() {
            return None;
        }
        if let Some((lf, lx, ly)) = self.last {
            let gap = (frame_idx - lf) as f32 / fps as f32;
            if gap > 0.0 && gap <= 0.7 {
                let px = lx + self.vx * gap;
                let py = ly + self.vy * gap;
                let gate = (0.055 * self.width).max(26.0) + self.vx.hypot(self.vy) * gap * 0.75;
                let mut best: Option<(f32, f32, f32)> = None;
                for &(x, y, conf) in cands {
                    let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                    if d > gate {
                        continue;
                    }
                    let score = conf - 0.45 * d / gate;
                    if best.is_none() || score > best.unwrap().2 {
                        best = Some((x, y, score));
                    }
                }
                if let Some((bx, by, _)) = best {
                    self.set(frame_idx, bx, by, fps);
                    return Some((bx, by));
                }
            }
        }
        let (x, y, conf) = cands
            .iter()
            .copied()
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap();
        if conf < 0.35 {
            return None;
        }
        self.set(frame_idx, x, y, fps);
        Some((x, y))
    }
    fn set(&mut self, frame_idx: i64, x: f32, y: f32, fps: f64) {
        if let Some((lf, lx, ly)) = self.last {
            let dt = (frame_idx - lf) as f32 / fps as f32;
            if dt > 0.0 && dt <= 0.7 {
                let nvx = (x - lx) / dt;
                let nvy = (y - ly) / dt;
                self.vx = 0.55 * self.vx + 0.45 * nvx;
                self.vy = 0.55 * self.vy + 0.45 * nvy;
            } else {
                self.vx = 0.0;
                self.vy = 0.0;
            }
        }
        self.last = Some((frame_idx, x, y));
    }
}

/// Dominant saturated hue of a person box's torso (OpenCV H 0..179).
pub fn torso_hue(bgr: &[u8], w: usize, h: usize, x1: f32, y1: f32, x2: f32, y2: f32) -> Option<f64> {
    let bw = x2 - x1;
    let bh = y2 - y1;
    if bw < 4.0 || bh < 8.0 {
        return None;
    }
    let tx1 = (x1 + 0.2 * bw).max(0.0) as i64;
    let tx2 = ((x2 - 0.2 * bw).min(w as f32)) as i64;
    let ty1 = (y1 + 0.15 * bh).max(0.0) as i64;
    let ty2 = ((y1 + 0.55 * bh).min(h as f32)) as i64;
    if tx2 - tx1 < 3 || ty2 - ty1 < 3 {
        return None;
    }
    let mut hist = [0usize; 180];
    let mut count = 0usize;
    for y in ty1..ty2 {
        for x in tx1..tx2 {
            let i = (y as usize * w + x as usize) * 3;
            let (hh, s, v) = bgr_to_hsv(bgr[i], bgr[i + 1], bgr[i + 2]);
            if s >= 70 && v >= 50 {
                hist[hh as usize] += 1;
                count += 1;
            }
        }
    }
    if count < 12 {
        return None;
    }
    let best = (0..180).max_by_key(|&i| hist[i]).unwrap_or(0);
    Some(best as f64)
}

// ── ONNX Runtime ─────────────────────────────────────────────────────────────
static ORT_ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

fn ort_env() -> Result<ort::environment::Environment, String> {
    ORT_ENV
        .get_or_init(|| {
            let candidates = [
                std::env::var("SHOTCOACH_ORT_LIB").ok(),
                std::env::var("ORT_DYLIB_PATH").ok(),
            ];
            let mut paths: Vec<String> = candidates.into_iter().flatten().collect();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    paths.push(dir.join("libonnxruntime.dylib").to_string_lossy().to_string());
                    paths.push(dir.join("libonnxruntime.so").to_string_lossy().to_string());
                }
            }
            paths.push("/opt/homebrew/lib/libonnxruntime.dylib".to_string());
            paths.push("/usr/local/lib/libonnxruntime.dylib".to_string());
            for pyver in ["3.14", "3.13", "3.12"] {
                for ver in ["1.32.0", "1.31.0", "1.30.0", "1.29.0", "1.28.0", "1.27.0"] {
                    paths.push(format!(
                        "/opt/homebrew/lib/python{pyver}/site-packages/onnxruntime/capi/libonnxruntime.{ver}.dylib"
                    ));
                }
            }
            let mut last_err = String::from("ONNX Runtime library not found (set ORT_DYLIB_PATH)");
            for p in paths {
                if !Path::new(&p).exists() {
                    continue;
                }
                match ort::init_from(&p).map_err(|e| e.to_string()).and_then(|b| b.build().map_err(|e| e.to_string())) {
                    Ok(env) => return Ok(env),
                    Err(e) => last_err = format!("{p}: {e}"),
                }
            }
            Err(last_err)
        })
        .clone()
}

fn build_session(model: &Path, threads: usize) -> Result<ort::session::Session, String> {
    let env = ort_env()?;
    let mut builder = ort::session::Session::builder(&env).map_err(|e| e.to_string())?;
    builder = builder.with_intra_threads(threads.max(1)).map_err(|e| e.to_string())?;
    builder.commit_from_file(model).map_err(|e| e.to_string())
}

/// Bilinear resize of BGR24 into an NCHW f32 RGB tensor of `dw × dh`.
fn resize_nchw(bgr: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    let mut out = vec![0f32; 3 * dw * dh];
    let sxr = sw as f32 / dw as f32;
    let syr = sh as f32 / dh as f32;
    for y in 0..dh {
        let fy = ((y as f32 + 0.5) * syr - 0.5).max(0.0).min(sh as f32 - 1.0);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = fy - y0 as f32;
        for x in 0..dw {
            let fx = ((x as f32 + 0.5) * sxr - 0.5).max(0.0).min(sw as f32 - 1.0);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let wx = fx - x0 as f32;
            let p00 = (y0 * sw + x0) * 3;
            let p01 = (y0 * sw + x1) * 3;
            let p10 = (y1 * sw + x0) * 3;
            let p11 = (y1 * sw + x1) * 3;
            let idx = y * dw + x;
            for c in 0..3 {
                let ci = 2 - c; // RGB channel c -> BGR byte index
                let v00 = bgr[p00 + ci] as f32;
                let v01 = bgr[p01 + ci] as f32;
                let v10 = bgr[p10 + ci] as f32;
                let v11 = bgr[p11 + ci] as f32;
                let top = v00 * (1.0 - wx) + v01 * wx;
                let bot = v10 * (1.0 - wx) + v11 * wx;
                out[c * dw * dh + idx] = (top * (1.0 - wy) + bot * wy) / 255.0;
            }
        }
    }
    out
}

/// Letterbox BGR24 into a square NCHW f32 RGB tensor (pad 114). Returns (tensor, scale, pad_x, pad_y).
fn letterbox_nchw(bgr: &[u8], sw: usize, sh: usize, size: usize) -> (Vec<f32>, f32, i32, i32) {
    let scale = (size as f32 / sw as f32).min(size as f32 / sh as f32);
    let nw = (sw as f32 * scale).round() as usize;
    let nh = (sh as f32 * scale).round() as usize;
    let pad_x = ((size - nw) / 2) as i32;
    let pad_y = ((size - nh) / 2) as i32;
    let mut out = vec![114.0f32 / 255.0; 3 * size * size];
    let sxr = sw as f32 / nw as f32;
    let syr = sh as f32 / nh as f32;
    for y in 0..nh {
        let fy = ((y as f32 + 0.5) * syr - 0.5).max(0.0).min(sh as f32 - 1.0);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let wy = fy - y0 as f32;
        for x in 0..nw {
            let fx = ((x as f32 + 0.5) * sxr - 0.5).max(0.0).min(sw as f32 - 1.0);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let wx = fx - x0 as f32;
            let p00 = (y0 * sw + x0) * 3;
            let p01 = (y0 * sw + x1) * 3;
            let p10 = (y1 * sw + x0) * 3;
            let p11 = (y1 * sw + x1) * 3;
            let ox = x as i32 + pad_x;
            let oy = y as i32 + pad_y;
            if ox < 0 || oy < 0 || ox >= size as i32 || oy >= size as i32 {
                continue;
            }
            let idx = oy as usize * size + ox as usize;
            for (c, ci) in [(0usize, 2usize), (1, 1), (2, 0)] {
                let v00 = bgr[p00 + ci] as f32;
                let v01 = bgr[p01 + ci] as f32;
                let v10 = bgr[p10 + ci] as f32;
                let v11 = bgr[p11 + ci] as f32;
                let top = v00 * (1.0 - wx) + v01 * wx;
                let bot = v10 * (1.0 - wx) + v11 * wx;
                out[c * size * size + idx] = (top * (1.0 - wy) + bot * wy) / 255.0;
            }
        }
    }
    (out, scale, pad_x, pad_y)
}

pub enum OnnxKind {
    Dfine,
    Yolo,
    BallNet,
}

pub struct OnnxDetector {
    session: ort::session::Session,
    input_name: String,
    kind: OnnxKind,
    conf: f32,
    imgsz: usize,
}

impl OnnxDetector {
    pub fn new(model: &Path, kind: OnnxKind, conf: f32, imgsz: usize, threads: usize) -> Result<Self, String> {
        if !model.exists() {
            return Err(format!("modelo no encontrado: {}", model.display()));
        }
        let session = build_session(model, threads)?;
        let input_name = session.inputs().first().map(|i| i.name().to_string()).unwrap_or_else(|| "images".to_string());
        Ok(OnnxDetector { session, input_name, kind, conf, imgsz })
    }

    fn run(&mut self, blob: Vec<f32>, dims: [usize; 4]) -> Result<ort::session::SessionOutputs<'_>, String> {
        let tensor = ort::value::Tensor::from_array((dims, blob)).map_err(|e| e.to_string())?;
        self.session.run(ort::inputs![self.input_name.as_str() => tensor]).map_err(|e| e.to_string())
    }
}

impl Detector for OnnxDetector {
    fn detect(&mut self, _frame_idx: i64, bgr: &[u8], w: usize, h: usize) -> Detection {
        match self.kind {
            OnnxKind::Dfine => self.detect_dfine(bgr, w, h),
            OnnxKind::Yolo => self.detect_yolo(bgr, w, h),
            OnnxKind::BallNet => self.detect_ballnet(bgr, w, h),
        }
    }
}

impl OnnxDetector {
    fn detect_dfine(&mut self, bgr: &[u8], w: usize, h: usize) -> Detection {
        let size = self.imgsz; // 640
        let conf = self.conf;
        let blob = resize_nchw(bgr, w, h, size, size);
        let Ok(outs) = self.run(blob, [1, 3, size, size]) else { return Detection::default() };
        let Ok((_, logits)) = outs[0].try_extract_tensor::<f32>() else { return Detection::default() };
        let Ok((_, boxes)) = outs[1].try_extract_tensor::<f32>() else { return Detection::default() };
        let n = logits.len() / 3;
        let mut det = Detection::default();
        for i in 0..n {
            let prob = |c: usize| -> f32 {
                let z = logits[i * 3 + c].clamp(-60.0, 60.0);
                1.0 / (1.0 + (-z).exp())
            };
            let cx = boxes[i * 4] * w as f32;
            let cy = boxes[i * 4 + 1] * h as f32;
            let bw = boxes[i * 4 + 2] * w as f32;
            let bh = boxes[i * 4 + 3] * h as f32;
            let score_ball = prob(0);
            if score_ball >= conf {
                det.balls.push((cx, cy, score_ball, bw, bh));
            }
            let score_rim = prob(1);
            if score_rim >= conf {
                det.rims.push((cx, cy, score_rim, bw, bh));
            }
            let score_person = prob(2);
            if score_person >= conf {
                det.persons.push((cx - bw * 0.5, cy - bh * 0.5, cx + bw * 0.5, cy + bh * 0.5, score_person));
            }
        }
        det
    }

    fn detect_yolo(&mut self, bgr: &[u8], w: usize, h: usize) -> Detection {
        let size = self.imgsz; // 640
        let conf = self.conf;
        let (blob, scale, pad_x, pad_y) = letterbox_nchw(bgr, w, h, size);
        let Ok(outs) = self.run(blob, [1, 3, size, size]) else { return Detection::default() };
        let Ok((shape, pred)) = outs[0].try_extract_tensor::<f32>() else { return Detection::default() };
        // YOLOv8 output: (1, 84, N) → class scores at channel 36 for every anchor.
        let channels = 84usize;
        let n = pred.len() / channels;
        let mut best: Option<(f32, f32, f32)> = None;
        for i in 0..n {
            let s = pred[36 * n + i];
            if s >= conf && (best.is_none() || s > best.unwrap().0) {
                let cx = pred[i];
                let cy = pred[n + i];
                best = Some((s, cx, cy));
            }
        }
        let _ = shape;
        let mut det = Detection::default();
        if let Some((s, cx, cy)) = best {
            let ox = (cx - pad_x as f32) / scale;
            let oy = (cy - pad_y as f32) / scale;
            det.balls.push((ox, oy, s, 0.0, 0.0));
        }
        det
    }

    fn detect_ballnet(&mut self, bgr: &[u8], w: usize, h: usize) -> Detection {
        let size = self.imgsz; // 960
        let conf = self.conf;
        let (blob, scale, pad_x, pad_y) = letterbox_nchw(bgr, w, h, size);
        let Ok(outs) = self.run(blob, [1, 3, size, size]) else { return Detection::default() };
        let Ok((_, out)) = outs[0].try_extract_tensor::<f32>() else { return Detection::default() };
        // (1, 5, N): cx, cy, w, h, score in input pixels.
        let n = out.len() / 5;
        let mut balls: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
        for i in 0..n {
            let s = out[4 * n + i];
            if s < conf {
                continue;
            }
            let cx = (out[i] - pad_x as f32) / scale;
            let cy = (out[n + i] - pad_y as f32) / scale;
            let bw = out[2 * n + i] / scale;
            let bh = out[3 * n + i] / scale;
            balls.push((cx, cy, s, bw, bh));
        }
        balls.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        Detection { balls, ..Default::default() }
    }
}

/// Combines a dedicated ball detector with an optional scene detector (D-FINE:
/// rims and people). Balls come from the ball model; both models run on two
/// threads at once like the legacy hybrid adapter.
pub struct HybridDetector {
    pub ball: Box<dyn Detector>,
    pub scene: Option<Box<dyn Detector>>,
}

impl Detector for HybridDetector {
    fn detect(&mut self, frame_idx: i64, bgr: &[u8], w: usize, h: usize) -> Detection {
        if let Some(scene) = self.scene.as_mut() {
            let (scene_det, ball_det) = std::thread::scope(|s| {
                let ball_ref = self.ball.as_mut();
                let t = s.spawn(|| ball_ref.detect(frame_idx, bgr, w, h));
                let sd = scene.detect(frame_idx, bgr, w, h);
                let bd = t.join().unwrap_or_default();
                (sd, bd)
            });
            let mut out = scene_det;
            out.balls = ball_det.balls;
            out
        } else {
            self.ball.detect(frame_idx, bgr, w, h)
        }
    }
}

fn cfg_path(v: &Option<String>, default: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(v.clone().unwrap_or_else(|| default.to_string()))
}

/// Build the detector selected by the config. Returns (detector, name).
pub fn make_detector(config: &MatchConfig, width: usize, prefer_dfine: bool) -> Result<(Box<dyn Detector>, String), String> {
    let choice = config.detector_choice();
    let dfine_path = cfg_path(&config.dfine_model_path, "data/models/dfine-s-ball-fp16.onnx");
    let dfine_conf = config.dfine_conf.unwrap_or(0.25) as f32;
    let scene = || -> Option<Box<dyn Detector>> {
        if dfine_path.exists() {
            match OnnxDetector::new(&dfine_path, OnnxKind::Dfine, dfine_conf, 640, 4) {
                Ok(d) => Some(Box::new(d) as Box<dyn Detector>),
                Err(_) => None,
            }
        } else {
            None
        }
    };
    if choice == "ballnet" || choice == "ptz" {
        let path = cfg_path(&config.ballnet_model_path, "data/models/ballnet-ptz.onnx");
        let conf = config.ballnet_conf.unwrap_or(0.25) as f32;
        let imgsz = config.ballnet_imgsz.unwrap_or(960).max(64) as usize;
        let ball = OnnxDetector::new(&path, OnnxKind::BallNet, conf, imgsz, 8)?;
        let sc = scene();
        return Ok((Box::new(HybridDetector { ball: Box::new(ball), scene: sc }), "ballnet".to_string()));
    }
    let yolo_path = cfg_path(&config.model_path, "data/models/yolov8n.onnx");
    let use_dfine = choice == "dfine" || (choice == "auto" && (prefer_dfine || !yolo_path.exists()));
    if use_dfine {
        if dfine_path.exists() {
            match OnnxDetector::new(&dfine_path, OnnxKind::Dfine, dfine_conf, 640, 4) {
                Ok(d) => return Ok((Box::new(d), "dfine".to_string())),
                Err(e) => {
                    if choice == "dfine" {
                        return Err(e);
                    }
                }
            }
        } else if choice == "dfine" {
            return Err(format!("modelo no encontrado: {}", dfine_path.display()));
        }
    }
    if choice == "auto" || choice == "yolo" {
        let path = yolo_path;
        if path.exists() {
            match OnnxDetector::new(&path, OnnxKind::Yolo, 0.25, 640, 4) {
                Ok(yolo) => {
                    let sc = scene();
                    return Ok((Box::new(HybridDetector { ball: Box::new(yolo), scene: sc }), "yolo".to_string()));
                }
                Err(e) => {
                    if choice == "yolo" {
                        return Err(e);
                    }
                }
            }
        } else if choice == "yolo" {
            return Err(format!("modelo no encontrado: {}", path.display()));
        }
    }
    Ok((Box::new(HsvTrackerDetector::new(width)), "hsv".to_string()))
}
