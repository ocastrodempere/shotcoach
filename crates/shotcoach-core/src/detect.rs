//! Ball / rim / person detectors: HSV colour blob, YOLOv8n ONNX (sports ball),
//! D-FINE ONNX (ball / rim / person) and BallNet (camera-specific ball model).

use crate::img::{connected_components, morph_open, resize, warm_mask_fast, Frame, ResizeMode};
use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const ORANGE_LO: [u8; 3] = [7, 80, 80];
const ORANGE_HI: [u8; 3] = [20, 255, 255];
const MIN_AREA_PX: usize = 25;

/// Set `ORT_DYLIB_PATH` to the bundled ONNX Runtime when the user has not
/// provided one. This makes ONNX models work out of a fresh download.
pub fn ensure_ort_runtime() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        if std::env::var_os("ORT_DYLIB_PATH").is_some() {
            return;
        }
        let name = if cfg!(windows) {
            "onnxruntime.dll"
        } else if cfg!(target_os = "macos") {
            "libonnxruntime.dylib"
        } else {
            "libonnxruntime.so"
        };
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd.join("runtime"));
            dirs.push(cwd.join("data").join("bin"));
            dirs.push(cwd.clone());
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.join("runtime"));
                dirs.push(dir.to_path_buf());
                if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                    dirs.push(parent.join("runtime"));
                }
            }
        }
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(root) = manifest.parent().and_then(|p| p.parent()) {
            dirs.push(root.join("runtime"));
            dirs.push(root.join("data").join("bin"));
        }
        for dir in dirs {
            let cand = dir.join(name);
            if cand.is_file() {
                std::env::set_var("ORT_DYLIB_PATH", &cand);
                return;
            }
        }
    });
}

/// Locate a bundled model by filename in the usual project/runtime folders.
pub fn resolve_model_path(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("models"));
        dirs.push(cwd.join("data").join("models"));
        dirs.push(cwd.clone());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("models"));
            dirs.push(dir.join("data").join("models"));
            if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                dirs.push(parent.join("models"));
                dirs.push(parent.join("data").join("models"));
            }
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest.parent().and_then(|p| p.parent()) {
        dirs.push(root.join("models"));
        dirs.push(root.join("data").join("models"));
    }
    for dir in dirs {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}


/// HSV colour detector: centroid of the largest orange blob (demo fallback).
pub fn detect_ball_hsv(frame: &Frame) -> Option<(f32, f32)> {
    let mask = warm_mask_fast(frame, ORANGE_LO[0], ORANGE_HI[0], ORANGE_LO[1], ORANGE_LO[2]);
    let mask = morph_open(&mask, frame.width, frame.height, 3);
    let comps = connected_components(&mask, frame.width, frame.height);
    let best = comps.into_iter().filter(|c| c.area >= MIN_AREA_PX).max_by_key(|c| c.area)?;
    let (cx, cy) = best.centroid();
    Some((cx as f32, cy as f32))
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = (a[0] + a[2]).min(b[0] + b[2]);
    let y2 = (a[1] + a[3]).min(b[1] + b[3]);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = a[2] * a[3] + b[2] * b[3] - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Post-process a YOLOv8 `[1, 84, 8400]` output (channel-major flat slice) for
/// the COCO sports-ball class (column 36 = 4 box coords + class 32).
/// Returns the best detection mapped back through the letterbox.
pub fn yolo_postprocess(
    pred: &[f32],
    conf: f32,
    scale: f32,
    pad_x: f32,
    pad_y: f32,
) -> Option<(f32, f32)> {
    const ANCHORS: usize = 8400;
    const ROWS: usize = 84;
    if pred.len() < ANCHORS * ROWS {
        return None;
    }
    let mut boxes: Vec<[f32; 5]> = Vec::new();
    for i in 0..ANCHORS {
        let score = pred[36 * ANCHORS + i];
        if score >= conf {
            let cx = pred[i];
            let cy = pred[ANCHORS + i];
            let bw = pred[2 * ANCHORS + i];
            let bh = pred[3 * ANCHORS + i];
            boxes.push([cx - bw / 2.0, cy - bh / 2.0, bw, bh, score]);
        }
    }
    if boxes.is_empty() {
        return None;
    }
    // Greedy NMS (score descending), IoU threshold 0.45.
    boxes.sort_by(|a, b| b[4].partial_cmp(&a[4]).unwrap_or(std::cmp::Ordering::Equal));
    let mut kept: Vec<[f32; 5]> = Vec::new();
    for b in boxes {
        let rect = [b[0], b[1], b[2], b[3]];
        if kept.iter().all(|k| iou(&rect, &[k[0], k[1], k[2], k[3]]) <= 0.45) {
            kept.push(b);
        }
    }
    let best = kept.first()?;
    let cx = (best[0] + best[2] / 2.0 - pad_x) / scale;
    let cy = (best[1] + best[3] / 2.0 - pad_y) / scale;
    Some((cx, cy))
}

pub struct YoloBallDetector {
    session: ort::session::Session,
    input_name: String,
    conf: f32,
}

impl YoloBallDetector {
    pub fn new(model_path: &Path, conf: f32) -> Result<Self> {
        if !model_path.exists() {
            return Err(anyhow!("model not found: {}", model_path.display()));
        }
        ensure_ort_runtime();
        let env = ort::init().build().map_err(|e| anyhow!("ort environment: {e}"))?;
        let builder = ort::session::Session::builder(&env).map_err(|e| anyhow!("ort builder: {e}"))?;
        let mut builder = builder.with_intra_threads(1).map_err(|e| anyhow!("ort threads: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| anyhow!("loading ONNX model {}: {e}", model_path.display()))?;
        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "images".to_string());
        Ok(YoloBallDetector { session, input_name, conf })
    }

    pub fn detect(&mut self, frame: &Frame) -> Option<(f32, f32)> {
        let size = 640usize;
        let (w, h) = (frame.width, frame.height);
        let scale = (size as f32 / w as f32).min(size as f32 / h as f32);
        let nw = ((w as f32 * scale).round() as usize).max(1);
        let nh = ((h as f32 * scale).round() as usize).max(1);
        let resized = resize(frame, nw, nh, ResizeMode::Bilinear);
        let pad_x = (size - nw) / 2;
        let pad_y = (size - nh) / 2;
        let mut canvas = Frame::new(size, size, [114, 114, 114]);
        for y in 0..nh {
            for x in 0..nw {
                canvas.set_pixel(pad_x + x, pad_y + y, resized.pixel(x, y));
            }
        }
        // NCHW float32 in [0, 1].
        let mut blob = vec![0.0f32; 3 * size * size];
        for i in 0..size * size {
            let p = i * 3;
            blob[i] = canvas.data[p] as f32 / 255.0;
            blob[size * size + i] = canvas.data[p + 1] as f32 / 255.0;
            blob[2 * size * size + i] = canvas.data[p + 2] as f32 / 255.0;
        }
        let tensor = match ort::value::Tensor::<f32>::from_array(([1usize, 3, size, size], blob)) {
            Ok(t) => t,
            Err(_) => return None,
        };
        let outputs = self
            .session
            .run(ort::inputs![self.input_name.as_str() => tensor])
            .ok()?;
        let (_, data) = outputs[0].try_extract_tensor::<f32>().ok()?;
        yolo_postprocess(data, self.conf, scale, pad_x as f32, pad_y as f32)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Detections {
    /// (cx, cy, score, w, h)
    pub balls: Vec<(f32, f32, f32, f32, f32)>,
    /// (cx, cy, score, w, h)
    pub rims: Vec<(f32, f32, f32, f32, f32)>,
    /// (x1, y1, x2, y2, score)
    pub persons: Vec<(f32, f32, f32, f32, f32)>,
}

/// Post-process D-FINE outputs: `logits` (300x3) and `boxes` (300x4,
/// normalised cx, cy, w, h) into frame-pixel detections.
pub fn dfine_postprocess(
    logits: &[f32],
    boxes: &[f32],
    w: usize,
    h: usize,
    conf: f32,
) -> Detections {
    let mut out = Detections::default();
    let n = (logits.len() / 3).min(boxes.len() / 4);
    for i in 0..n {
        let cx = boxes[i * 4];
        let cy = boxes[i * 4 + 1];
        let bw = boxes[i * 4 + 2];
        let bh = boxes[i * 4 + 3];
        let x1 = ((cx - bw * 0.5) * w as f32) as f64;
        let y1 = ((cy - bh * 0.5) * h as f32) as f64;
        let x2 = ((cx + bw * 0.5) * w as f32) as f64;
        let y2 = ((cy + bh * 0.5) * h as f32) as f64;
        for cls in 0..3 {
            let raw = logits[i * 3 + cls].clamp(-60.0, 60.0);
            let prob = 1.0 / (1.0 + (-raw).exp());
            if prob < conf {
                continue;
            }
            let score = prob as f32;
            match cls {
                0 => out.balls.push((((x1 + x2) * 0.5) as f32, ((y1 + y2) * 0.5) as f32, score, (x2 - x1) as f32, (y2 - y1) as f32)),
                1 => out.rims.push((((x1 + x2) * 0.5) as f32, ((y1 + y2) * 0.5) as f32, score, (x2 - x1) as f32, (y2 - y1) as f32)),
                _ => out.persons.push((x1 as f32, y1 as f32, x2 as f32, y2 as f32, score)),
            }
        }
    }
    out
}

pub struct DfineDetector {
    session: ort::session::Session,
    input_name: String,
    conf: f32,
}

impl DfineDetector {
    pub fn new(model_path: &Path, conf: f32) -> Result<Self> {
        if !model_path.exists() {
            return Err(anyhow!("model not found: {}", model_path.display()));
        }
        ensure_ort_runtime();
        let env = ort::init().build().map_err(|e| anyhow!("ort environment: {e}"))?;
        let builder = ort::session::Session::builder(&env).map_err(|e| anyhow!("ort builder: {e}"))?;
        let mut builder = builder
            .with_intra_threads(4)
            .map_err(|e| anyhow!("ort threads: {e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow!("ort threads: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| anyhow!("loading ONNX model {}: {e}", model_path.display()))?;
        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "images".to_string());
        Ok(DfineDetector { session, input_name, conf })
    }

    pub fn detect(&mut self, frame: &Frame, conf: Option<f32>) -> Detections {
        let th = conf.unwrap_or(self.conf);
        let size = 640usize;
        let resized = resize(frame, size, size, ResizeMode::Bilinear);
        let mut blob = vec![0.0f32; 3 * size * size];
        for i in 0..size * size {
            let p = i * 3;
            blob[i] = resized.data[p] as f32 / 255.0;
            blob[size * size + i] = resized.data[p + 1] as f32 / 255.0;
            blob[2 * size * size + i] = resized.data[p + 2] as f32 / 255.0;
        }
        let tensor = match ort::value::Tensor::<f32>::from_array(([1usize, 3, size, size], blob)) {
            Ok(t) => t,
            Err(_) => return Detections::default(),
        };
        let outputs = match self.session.run(ort::inputs![self.input_name.as_str() => tensor]) {
            Ok(o) => o,
            Err(_) => return Detections::default(),
        };
        let logits = outputs[0].try_extract_tensor::<f32>().map(|(_, d)| d.to_vec()).unwrap_or_default();
        let boxes = outputs[1].try_extract_tensor::<f32>().map(|(_, d)| d.to_vec()).unwrap_or_default();
        dfine_postprocess(&logits, &boxes, frame.width, frame.height, th)
    }
}

/// Post-process a BallNet `[1, 5, N]` output (channel-major flat slice:
/// `cx, cy, w, h, score` in input pixels) into frame-pixel ball detections,
/// sorted by score descending.
pub fn ballnet_postprocess(
    pred: &[f32],
    conf: f32,
    scale: f32,
    pad_x: f32,
    pad_y: f32,
) -> Vec<(f32, f32, f32, f32, f32)> {
    let n = pred.len() / 5;
    if n == 0 || scale <= 0.0 {
        return Vec::new();
    }
    let mut balls: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    for i in 0..n {
        let score = pred[4 * n + i];
        if score < conf {
            continue;
        }
        let cx = pred[i];
        let cy = pred[n + i];
        let bw = pred[2 * n + i];
        let bh = pred[3 * n + i];
        balls.push((
            (cx - pad_x) / scale,
            (cy - pad_y) / scale,
            score,
            bw / scale,
            bh / scale,
        ));
    }
    balls.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    balls
}

/// Camera-specific ball detector (YOLO11n fine-tuned on PTZ footage from the
/// pavilion). Input 960x960 RGB letterboxed with 114 padding, output
/// `(1, 5, N)` with `cx, cy, w, h, score` in input pixels.
pub struct BallNetDetector {
    session: ort::session::Session,
    input_name: String,
    conf: f32,
    imgsz: usize,
}

impl BallNetDetector {
    pub fn new(model_path: &Path, conf: f32, imgsz: usize) -> Result<Self> {
        if !model_path.exists() {
            return Err(anyhow!("model not found: {}", model_path.display()));
        }
        ensure_ort_runtime();
        let env = ort::init().build().map_err(|e| anyhow!("ort environment: {e}"))?;
        let builder = ort::session::Session::builder(&env).map_err(|e| anyhow!("ort builder: {e}"))?;
        let mut builder = builder
            .with_intra_threads(8)
            .map_err(|e| anyhow!("ort threads: {e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow!("ort threads: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| anyhow!("loading ONNX model {}: {e}", model_path.display()))?;
        let input_name = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .unwrap_or_else(|| "images".to_string());
        Ok(BallNetDetector {
            session,
            input_name,
            conf,
            imgsz: imgsz.max(32),
        })
    }

    pub fn detect(&mut self, frame: &Frame, conf: Option<f32>) -> Detections {
        let th = conf.unwrap_or(self.conf);
        let size = self.imgsz;
        let (w, h) = (frame.width, frame.height);
        let scale = (size as f32 / w as f32).min(size as f32 / h as f32);
        let nw = ((w as f32 * scale).round() as usize).max(1);
        let nh = ((h as f32 * scale).round() as usize).max(1);
        let resized = resize(frame, nw, nh, ResizeMode::Bilinear);
        let pad_x = (size - nw) / 2;
        let pad_y = (size - nh) / 2;
        let mut canvas = Frame::new(size, size, [114, 114, 114]);
        for y in 0..nh {
            for x in 0..nw {
                canvas.set_pixel(pad_x + x, pad_y + y, resized.pixel(x, y));
            }
        }
        let mut blob = vec![0.0f32; 3 * size * size];
        for i in 0..size * size {
            let p = i * 3;
            blob[i] = canvas.data[p] as f32 / 255.0;
            blob[size * size + i] = canvas.data[p + 1] as f32 / 255.0;
            blob[2 * size * size + i] = canvas.data[p + 2] as f32 / 255.0;
        }
        let tensor = match ort::value::Tensor::<f32>::from_array(([1usize, 3, size, size], blob)) {
            Ok(t) => t,
            Err(_) => return Detections::default(),
        };
        let outputs = match self.session.run(ort::inputs![self.input_name.as_str() => tensor]) {
            Ok(o) => o,
            Err(_) => return Detections::default(),
        };
        let data = outputs[0]
            .try_extract_tensor::<f32>()
            .map(|(_, d)| d.to_vec())
            .unwrap_or_default();
        let balls = ballnet_postprocess(&data, th, scale, pad_x as f32, pad_y as f32);
        Detections {
            balls,
            rims: Vec::new(),
            persons: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballnet_postprocess_maps_and_sorts() {
        // [1, 5, 3]: cx, cy, w, h, score rows.
        let pred = vec![
            100.0, 200.0, 300.0, // cx
            50.0, 60.0, 70.0, // cy
            20.0, 30.0, 40.0, // w
            10.0, 12.0, 14.0, // h
            0.30, 0.80, 0.10, // score
        ];
        let balls = ballnet_postprocess(&pred, 0.25, 0.5, 10.0, 20.0);
        assert_eq!(balls.len(), 2);
        assert!((balls[0].0 - 380.0).abs() < 1e-3);
        assert!((balls[0].1 - 80.0).abs() < 1e-3);
        assert!((balls[0].2 - 0.80).abs() < 1e-6);
        assert!((balls[0].3 - 60.0).abs() < 1e-3);
        assert!((balls[0].4 - 24.0).abs() < 1e-3);
        assert!((balls[1].0 - 180.0).abs() < 1e-3);
        assert!((balls[1].2 - 0.30).abs() < 1e-6);
    }
}
