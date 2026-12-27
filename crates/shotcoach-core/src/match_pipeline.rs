//! Match mode: fixed-camera (or PTZ-tracked) match video -> match analytics
//! dataset (`shotcoach.match.v1`).

use crate::actions::{detect_actions, PersonObs};
use crate::camera_track::{invert_h, track_camera};
use crate::detect::{resolve_model_path, BallNetDetector, DfineDetector, Detections, YoloBallDetector};
use crate::img::{
    apply_h, connected_components, map_points, mat3_inv, mat3_mul, min_enclosing_circle, morph_open,
    perspective_transform, solve_linear, warm_mask_fast, Frame, Mat3,
};
use crate::pipeline::Point3;
use crate::video::{has_cuda, probe, transcode_scale, VideoSampler};
use anyhow::{anyhow, Result};
use chrono::Local;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const HOOP_X: f64 = 0.0;
pub const HOOP_Z: f64 = 1.575;
pub const RIM_HEIGHT: f64 = 3.05;
pub const RIM_RADIUS_M: f64 = 0.225;
pub const COURT_HALF_WIDTH: f64 = 7.5;
pub const COURT_LENGTH: f64 = 14.0;
pub const PAINT_HALF: f64 = 2.45;
pub const PAINT_LEN: f64 = 5.8;
pub const THREE_RADIUS: f64 = 6.75;
pub const CORNER_X: f64 = 6.6;
pub fn corner_z() -> f64 {
    HOOP_Z + (THREE_RADIUS * THREE_RADIUS - CORNER_X * CORNER_X).sqrt()
}

pub const STAGES: [(&str, &str, &str); 5] = [
    ("scan", "Escaneo del vídeo", "Detección del balón (modelo PTZ propio, D-FINE, YOLOv8n o color HSV) y, con cámara móvil, seguimiento del encuadre por homografía sobre el parqué."),
    ("flights", "Segmentación de vuelos", "Los puntos del balón se agrupan en vuelos y se ajusta la parábola de cada uno."),
    ("shots", "Clasificación de tiros", "Anotado o fallado por geometría balón-aro; tipo de fallo y descarte de pases y botes."),
    ("metrics", "Posición y métricas", "Homografía de la pintura, altura de salida, distancia, zona, ángulo de entrada y xFG."),
    ("write", "Generación del dataset", "Eventos de tiro, acciones (ataques, bloqueos, saques…), marcador, cuartos y match.json listo para la interfaz."),
];

pub const MATCH_STAGE_RANGES: [(&str, f64, f64); 5] = [
    ("scan", 0.0, 60.0),
    ("flights", 60.0, 90.0),
    ("shots", 90.0, 94.0),
    ("metrics", 94.0, 97.0),
    ("write", 97.0, 100.0),
];

const ORANGE_LO: [u8; 3] = [5, 70, 70];
const ORANGE_HI: [u8; 3] = [20, 255, 255];
const G: f64 = 9.81;
const HUBER_PX: f64 = 3.0;

pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

pub fn round_n(v: f64, n: i32) -> f64 {
    let p = 10f64.powi(n);
    (v * p).round() / p
}

#[derive(Clone, Debug, Default)]
pub struct RimCfg {
    pub u: f64,
    pub v: f64,
    pub radius_u: Option<f64>,
    pub radius_px: Option<f64>,
}

impl RimCfg {
    pub fn from_value(v: &Value) -> Option<RimCfg> {
        let obj = v.as_object()?;
        let u = obj.get("u")?.as_f64()?;
        let vv = obj.get("v")?.as_f64()?;
        Some(RimCfg {
            u,
            v: vv,
            radius_u: obj.get("radiusU").and_then(|x| x.as_f64()),
            radius_px: obj.get("radiusPx").and_then(|x| x.as_f64()),
        })
    }
}

// ── Calibration ─────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Camera {
    pub width: usize,
    pub height: usize,
    pub p3: [[f64; 4]; 3],
    pub h: Mat3,
    pub focal: f64,
    h_cache: HashMap<i64, Mat3>,
}

fn mat3_vec(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn mat3_col(m: &Mat3, c: usize) -> [f64; 3] {
    [m[0][c], m[1][c], m[2][c]]
}

fn mat3_from_cols(c0: [f64; 3], c1: [f64; 3], c2: [f64; 3]) -> Mat3 {
    [
        [c0[0], c1[0], c2[0]],
        [c0[1], c1[1], c2[1]],
        [c0[2], c1[2], c2[2]],
    ]
}

impl Camera {
    pub fn new(paint: &[(f64, f64)], width: usize, height: usize, rim: Option<&RimCfg>) -> Result<Camera> {
        if paint.len() != 4 {
            return Err(anyhow!("Calibración de pintura degenerada: marca las 4 esquinas de la pintura"));
        }
        let w = width as f64;
        let h = height as f64;
        let src: [(f64, f64); 4] = [
            (paint[0].0 * w, paint[0].1 * h),
            (paint[1].0 * w, paint[1].1 * h),
            (paint[2].0 * w, paint[2].1 * h),
            (paint[3].0 * w, paint[3].1 * h),
        ];
        let dst: [(f64, f64); 4] = [
            (-PAINT_HALF, 0.0),
            (PAINT_HALF, 0.0),
            (-PAINT_HALF, PAINT_LEN),
            (PAINT_HALF, PAINT_LEN),
        ];
        let hmat = perspective_transform(&src, &dst)
            .ok_or_else(|| anyhow!("Calibración de pintura degenerada: marca las 4 esquinas de la pintura"))?;
        if hmat.iter().flatten().any(|v| !v.is_finite()) {
            return Err(anyhow!("Calibración de pintura degenerada: marca las 4 esquinas de la pintura"));
        }
        let g = mat3_inv(&hmat).ok_or_else(|| anyhow!("Calibración de pintura degenerada"))?;
        let cx = w / 2.0;
        let cy = h / 2.0;
        let g1 = mat3_col(&g, 0);
        let g2 = mat3_col(&g, 1);
        let u1 = g1[0] - cx * g1[2];
        let v1 = g1[1] - cy * g1[2];
        let c1 = g1[2];
        let u2 = g2[0] - cx * g2[2];
        let v2 = g2[1] - cy * g2[2];
        let c2 = g2[2];
        let mut f2: Option<f64> = None;
        let denom = c2 * c2 - c1 * c1;
        if denom.abs() > 1e-12 {
            let cand = (u1 * u1 + v1 * v1 - u2 * u2 - v2 * v2) / denom;
            if cand > 0.0 {
                f2 = Some(cand);
            }
        }
        if f2.is_none() && (c1 * c2).abs() > 1e-12 {
            let cand = -(u1 * u2 + v1 * v2) / (c1 * c2);
            if cand > 0.0 {
                f2 = Some(cand);
            }
        }
        let mut f = match f2 {
            Some(v) if (0.15 * w).powi(2) <= v && v <= (6.0 * w).powi(2) => v.sqrt(),
            _ => 0.9 * w,
        };

        let pose = |focal: f64| -> [[f64; 4]; 3] {
            let k = [[focal, 0.0, cx], [0.0, focal, cy], [0.0, 0.0, 1.0]];
            let kinv = mat3_inv(&k).unwrap_or([[1.0 / focal, 0.0, -cx / focal], [0.0, 1.0 / focal, -cy / focal], [0.0, 0.0, 1.0]]);
            let mut m = mat3_mul(&kinv, &g);
            let probe = mat3_vec(&m, [0.0, 0.5 * PAINT_LEN, 1.0]);
            if probe[2] < 0.0 {
                for row in m.iter_mut() {
                    for v in row.iter_mut() {
                        *v = -*v;
                    }
                }
            }
            let n0 = (m[0][0].powi(2) + m[1][0].powi(2) + m[2][0].powi(2)).sqrt();
            let n1 = (m[0][1].powi(2) + m[1][1].powi(2) + m[2][1].powi(2)).sqrt();
            let scale = 2.0 / (n0 + n1);
            let r1 = [m[0][0] * scale, m[1][0] * scale, m[2][0] * scale];
            let r2 = [m[0][1] * scale, m[1][1] * scale, m[2][1] * scale];
            let t = [m[0][2] * scale, m[1][2] * scale, m[2][2] * scale];
            let r3 = [
                r2[1] * r1[2] - r2[2] * r1[1],
                r2[2] * r1[0] - r2[0] * r1[2],
                r2[0] * r1[1] - r2[1] * r1[0],
            ];
            let rt = mat3_from_cols(r1, r3, r2);
            let mut p = [[0.0f64; 4]; 3];
            for row in 0..3 {
                for col in 0..3 {
                    p[row][col] = k[row][0] * rt[0][col] + k[row][1] * rt[1][col] + k[row][2] * rt[2][col];
                }
                p[row][3] = k[row][0] * t[0] + k[row][1] * t[1] + k[row][2] * t[2];
            }
            p
        };

        if let Some(rim) = rim {
            let ru = rim.u * w;
            let rv = rim.v * h;
            let err_of = |p: &[[f64; 4]; 3]| -> Option<f64> {
                let v = [
                    p[0][0] * HOOP_X + p[0][1] * RIM_HEIGHT + p[0][2] * HOOP_Z + p[0][3],
                    p[1][0] * HOOP_X + p[1][1] * RIM_HEIGHT + p[1][2] * HOOP_Z + p[1][3],
                    p[2][0] * HOOP_X + p[2][1] * RIM_HEIGHT + p[2][2] * HOOP_Z + p[2][3],
                ];
                if v[2] <= 1e-6 {
                    return None;
                }
                Some(((v[0] / v[2] - ru).powi(2) + (v[1] / v[2] - rv).powi(2)).sqrt())
            };
            let mut best: Option<(f64, f64)> = None;
            let n = 90usize;
            let lo = 0.3 * w;
            let hi = 4.0 * w;
            let ratio = (hi / lo).powf(1.0 / (n - 1) as f64);
            for i in 0..n {
                let cand = lo * ratio.powi(i as i32);
                if let Some(err) = err_of(&pose(cand)) {
                    if best.map(|b| err < b.0).unwrap_or(true) {
                        best = Some((err, cand));
                    }
                }
            }
            if let Some((_, bf)) = best {
                let lo2 = bf * 0.85;
                let hi2 = bf * 1.15;
                for i in 0..60 {
                    let cand = lo2 + (hi2 - lo2) * i as f64 / 59.0;
                    if let Some(err) = err_of(&pose(cand)) {
                        if err < best.unwrap().0 {
                            best = Some((err, cand));
                        }
                    }
                }
                f = best.unwrap().1;
            }
        }
        let p3 = pose(f);
        Ok(Camera { width, height, p3, h: hmat, focal: f, h_cache: HashMap::new() })
    }

    fn hh_inv(&mut self, height: f64) -> Mat3 {
        let key = (height * 1000.0).round() as i64;
        if let Some(m) = self.h_cache.get(&key) {
            return *m;
        }
        let mut hh = [[0.0f64; 3]; 3];
        for row in 0..3 {
            hh[row][0] = self.p3[row][0];
            hh[row][1] = self.p3[row][2];
            hh[row][2] = self.p3[row][3] + height * self.p3[row][1];
        }
        let inv = mat3_inv(&hh).unwrap_or([[0.0; 3]; 3]);
        self.h_cache.insert(key, inv);
        inv
    }

    pub fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64) {
        let inv = self.hh_inv(height);
        let v = mat3_vec(&inv, [px, py, 1.0]);
        if v[2].abs() < 1e-12 {
            return (f64::NAN, f64::NAN);
        }
        (v[0] / v[2], v[1] / v[2])
    }

    pub fn project(&self, x: f64, y: f64, z: f64) -> Option<(f64, f64)> {
        let v = [
            self.p3[0][0] * x + self.p3[0][1] * y + self.p3[0][2] * z + self.p3[0][3],
            self.p3[1][0] * x + self.p3[1][1] * y + self.p3[1][2] * z + self.p3[1][3],
            self.p3[2][0] * x + self.p3[2][1] * y + self.p3[2][2] * z + self.p3[2][3],
        ];
        if v[2] <= 1e-6 {
            return None;
        }
        Some((v[0] / v[2], v[1] / v[2]))
    }

    pub fn vertical_scale(&self, x: f64, z: f64, height: f64) -> f64 {
        match (self.project(x, height, z), self.project(x, height + 1.0, z)) {
            (Some(a), Some(b)) => ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt().max(1.0),
            _ => 20.0,
        }
    }
}

// ── Court zones ─────────────────────────────────────────────────────────────

pub fn zone_for(x: f64, z: f64, shot_type: &str) -> &'static str {
    if shot_type == "FT" {
        return "ft";
    }
    let dx = x - HOOP_X;
    let dz = z - HOOP_Z;
    let dist = (dx * dx + dz * dz).sqrt();
    if x.abs() >= CORNER_X && z <= corner_z() {
        return if x < 0.0 { "corner_l" } else { "corner_r" };
    }
    if dist > THREE_RADIUS {
        if x.abs() <= PAINT_HALF {
            return "three_c";
        }
        return if x < 0.0 { "three_l" } else { "three_r" };
    }
    if x.abs() <= PAINT_HALF {
        return if z <= PAINT_LEN { "paint_center" } else { "mid_center" };
    }
    if z - HOOP_Z <= x.abs() {
        return if x < 0.0 { "wing_l_top" } else { "wing_r_top" };
    }
    if x < 0.0 { "wing_l_mid" } else { "wing_r_mid" }
}

pub fn shot_type_for(zone: &str) -> &'static str {
    if zone == "ft" {
        return "FT";
    }
    if matches!(zone, "corner_l" | "corner_r" | "three_l" | "three_c" | "three_r") {
        "3P"
    } else {
        "2P"
    }
}

pub fn points_for(shot_type: &str) -> i64 {
    match shot_type {
        "3P" => 3,
        "FT" => 1,
        _ => 2,
    }
}

pub fn xfg_for(shot_type: &str, zone: &str, distance_m: f64) -> f64 {
    if shot_type == "FT" {
        return 0.76;
    }
    if shot_type == "3P" {
        let base = if zone == "corner_l" || zone == "corner_r" { 0.37 } else { 0.36 };
        return round_n(clamp(base - 0.025 * (distance_m - THREE_RADIUS).max(0.0), 0.22, 0.40), 3);
    }
    round_n(clamp(0.58 - 0.035 * (distance_m - 1.5).max(0.0), 0.30, 0.60), 3)
}

pub fn court_uv(x: f64, z: f64) -> (f64, f64) {
    (round_n((x + COURT_HALF_WIDTH) / (2.0 * COURT_HALF_WIDTH), 4), round_n(z / COURT_LENGTH, 4))
}

pub fn quarter_clock(t: f64, quarter_seconds: f64, quarters: i64) -> (i64, f64) {
    let q = ((t / quarter_seconds).floor() as i64 + 1).min(quarters);
    let clock = quarter_seconds - (t - (q - 1) as f64 * quarter_seconds);
    (q, clock.max(0.0))
}

/// Quarter and remaining clock for explicit quarter bounds `[(start, end), ...]`.
pub fn quarter_at(t: f64, bounds: &[(f64, f64)], quarters: i64) -> (i64, f64) {
    for (i, &(start, end)) in bounds.iter().enumerate() {
        if t >= start && t < end {
            return ((i as i64 + 1).min(quarters), (end - t).max(0.0));
        }
    }
    if let Some(&(_start, end)) = bounds.last() {
        if t >= end {
            return ((bounds.len() as i64).min(quarters), 0.0);
        }
    }
    quarter_clock(t, 1.0, quarters)
}

// ── Ball detection helpers ──────────────────────────────────────────────────

fn orange_mask(frame: &Frame) -> Vec<u8> {
    let mask = warm_mask_fast(frame, ORANGE_LO[0], ORANGE_HI[0], ORANGE_LO[1], ORANGE_LO[2]);
    morph_open(&mask, frame.width, frame.height, 3)
}

fn candidates_from_mask(mask: &[u8], w: usize, h: usize, enhanced: bool) -> Vec<(f64, f64, f64, f64)> {
    let comps = connected_components(mask, w, h);
    let mut out = Vec::new();
    for c in comps {
        let area = c.area as f64;
        // At scan widths around 960px a distant ball is only a few pixels
        // across, so allow small blobs and relax roundness slightly.
        let min_area = if enhanced { 4.0 } else { 10.0 };
        let min_round = if enhanced { 0.45 } else { 0.28 };
        if area < min_area || area > 0.02 * (w * h) as f64 {
            continue;
        }
        let (cx, cy, r) = min_enclosing_circle(&c.boundary);
        if r <= 0.0 {
            continue;
        }
        let roundness = area / (std::f64::consts::PI * r * r);
        if roundness < min_round {
            continue;
        }
        out.push((cx, cy, area, roundness));
    }
    out
}

pub struct HsvTracker {
    width: usize,
    last: Option<(i64, f64, f64)>,
    vx: f64,
    vy: f64,
    bg: Option<Vec<f32>>,
    roi: Option<[f64; 4]>,
    exclude: Option<(f64, f64, f64)>,
    missing: usize,
    enhanced: bool,
    last_strength: f64,
}

impl HsvTracker {
    pub fn new(width: usize) -> Self {
        HsvTracker { width, last: None, vx: 0.0, vy: 0.0, bg: None, roi: None, exclude: None, missing: 0, enhanced: false, last_strength: 0.0 }
    }

    pub fn with_roi(width: usize, roi: Option<[f64; 4]>) -> Self {
        HsvTracker { width, last: None, vx: 0.0, vy: 0.0, bg: None, roi, exclude: None, missing: 0, enhanced: roi.is_some(), last_strength: 0.0 }
    }

    pub fn with_exclude(mut self, u: f64, v: f64, radius_px: f64) -> Self {
        self.exclude = Some((u, v, radius_px));
        self
    }

    fn update(&mut self, frame_idx: i64, x: f64, y: f64, fps: f64) {
        self.missing = 0;
        if let Some((lf, lx, ly)) = self.last {
            let dt = (frame_idx - lf) as f64 / fps;
            if dt > 0.0 && dt <= 0.8 {
                self.vx = (x - lx) / dt;
                self.vy = (y - ly) / dt;
            }
        }
        self.last = Some((frame_idx, x, y));
    }

    pub fn select(&mut self, cands: &[(f64, f64, f64, f64)], frame_idx: i64, fps: f64) -> Option<(f64, f64)> {
        if cands.is_empty() {
            return None;
        }
        if !self.enhanced {
            if let Some((lf, lx, ly)) = self.last {
                let gap = (frame_idx - lf) as f64 / fps;
                if gap <= 0.8 {
                    let px = lx + self.vx * gap;
                    let py = ly + self.vy * gap;
                    let gate = (0.06 * self.width as f64).max(24.0)
                        + (self.vx * self.vx + self.vy * self.vy).sqrt() * gap * 0.6;
                    let mut best: Option<(f64, f64)> = None;
                    let mut best_d = gate;
                    for &(cx, cy, _area, _round) in cands {
                        let d = ((cx - px).powi(2) + (cy - py).powi(2)).sqrt();
                        if d < best_d {
                            best_d = d;
                            best = Some((cx, cy));
                        }
                    }
                    if let Some(b) = best {
                        self.update(frame_idx, b.0, b.1, fps);
                        return Some(b);
                    }
                }
            }
            let best = cands
                .iter()
                .max_by(|a, b| (a.2 * a.3).partial_cmp(&(b.2 * b.3)).unwrap_or(std::cmp::Ordering::Equal))
                .copied()
                .unwrap();
            self.update(frame_idx, best.0, best.1, fps);
            return Some((best.0, best.1));
        }
        if let Some((lf, lx, ly)) = self.last {
            let gap = (frame_idx - lf) as f64 / fps;
            if gap <= 2.0 {
                let px = lx + self.vx * gap;
                let py = ly + self.vy * gap;
                let speed = (self.vx * self.vx + self.vy * self.vy).sqrt();
                let gate = (0.07 * self.width as f64).max(26.0) + speed * gap * 0.6;
                let mut best: Option<(f64, f64, f64, f64)> = None;
                let mut best_score = f64::NEG_INFINITY;
                for &(cx, cy, area, round) in cands {
                    let d = ((cx - px).powi(2) + (cy - py).powi(2)).sqrt();
                    if d > gate {
                        continue;
                    }
                    let strength = area * round;
                    let score = strength / (1.0 + 0.4 * d / gate);
                    if score > best_score {
                        best_score = score;
                        best = Some((cx, cy, strength, d));
                    }
                }
                if let Some((bx, by, strength, _dist)) = best {
                    let down_jump = by - py;
                    let suspicious = down_jump > 0.03 * self.width as f64
                        && by > 0.235 * self.width as f64
                        && strength < 1.5 * self.last_strength.max(10.0);
                    if !suspicious {
                        self.update(frame_idx, bx, by, fps);
                        self.last_strength = strength;
                        return Some((bx, by));
                    }
                }
                // Keep the prediction alive across brief occlusions (rim, net,
                // players) instead of jumping to an unrelated blob.
                self.missing += 1;
                if self.missing <= 16 {
                    return None;
                }
            }
        }
        let best = cands
            .iter()
            .max_by(|a, b| (a.2 * a.3).partial_cmp(&(b.2 * b.3)).unwrap_or(std::cmp::Ordering::Equal))
            .copied()
            .unwrap();
        self.update(frame_idx, best.0, best.1, fps);
        self.last_strength = best.2 * best.3;
        Some((best.0, best.1))
    }

    fn apply_bg_legacy(&mut self, mask: &[u8]) -> Vec<u8> {
        let total = mask.len();
        let cur: Vec<f32> = mask.iter().map(|&v| v as f32 / 255.0).collect();
        match self.bg.as_mut() {
            Some(bg) if bg.len() == total => {
                for i in 0..total {
                    bg[i] = bg[i] * 0.96 + cur[i] * 0.04;
                }
            }
            _ => self.bg = Some(cur),
        }
        let bg = self.bg.as_ref().unwrap();
        let mut moving = vec![0u8; total];
        for i in 0..total {
            if bg[i] <= 0.5 {
                moving[i] = mask[i];
            }
        }
        moving
    }

    pub fn call(&mut self, frame: &Frame, frame_idx: i64, fps: f64) -> Option<(f64, f64)> {
        if !self.enhanced {
            let mask = orange_mask(frame);
            let moving = self.apply_bg_legacy(&mask);
            let cands = candidates_from_mask(&moving, frame.width, frame.height, false);
            return self.select(&cands, frame_idx, fps);
        }
        let w = frame.width;
        let h = frame.height;
        self.width = w;
        let roi = self.roi.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let x0 = ((roi[0] * w as f64).floor() as isize).clamp(0, w as isize) as usize;
        let y0 = ((roi[1] * h as f64).floor() as isize).clamp(0, h as isize) as usize;
        let x1 = ((roi[2] * w as f64).ceil() as isize).clamp(x0 as isize, w as isize) as usize;
        let y1 = ((roi[3] * h as f64).ceil() as isize).clamp(y0 as isize, h as isize) as usize;
        let rw = x1.saturating_sub(x0);
        let rh = y1.saturating_sub(y0);
        if rw < 4 || rh < 4 {
            return None;
        }
        let need = rw * rh * 3;
        let mut fresh = false;
        if self.bg.as_ref().map(|b| b.len()).unwrap_or(0) != need {
            self.bg = Some(vec![0.0; need]);
            fresh = true;
        }
        let bg = self.bg.as_mut().unwrap();
        let data = &frame.data;
        let fw = w;
        let mut mask = vec![0u8; rw * rh];
        for y in 0..rh {
            let sy = y0 + y;
            let row = sy * fw;
            for x in 0..rw {
                let sx = x0 + x;
                let p = (row + sx) * 3;
                let r = data[p] as f32;
                let g = data[p + 1] as f32;
                let b = data[p + 2] as f32;
                let i = y * rw + x;
                let q = i * 3;
                if fresh {
                    bg[q] = r;
                    bg[q + 1] = g;
                    bg[q + 2] = b;
                    continue;
                }
                let diff = (r - bg[q]).abs() + (g - bg[q + 1]).abs() + (b - bg[q + 2]).abs();
                if diff > 55.0 {
                    let ri = r as i32;
                    let gi = g as i32;
                    let bi = b as i32;
                    let max = ri.max(gi).max(bi);
                    if max >= 70 && max == ri {
                        let min = ri.min(gi).min(bi);
                        let delta = max - min;
                        let gb = gi - bi;
                        if delta > 0 && gb >= 0 {
                            let sat = 510 * delta >= (2 * 70 - 1) * max;
                            let num = 60 * gb;
                            let hue = num >= (2 * ORANGE_LO[0] as i32 - 1) * delta
                                && num < (2 * ORANGE_HI[0] as i32 + 1) * delta;
                            if sat && hue {
                                mask[i] = 255;
                            }
                        }
                    }
                }
                bg[q] += 0.04 * (r - bg[q]);
                bg[q + 1] += 0.04 * (g - bg[q + 1]);
                bg[q + 2] += 0.04 * (b - bg[q + 2]);
            }
        }
        if fresh {
            return None;
        }
        let mask = morph_open(&mask, rw, rh, 3);
        let mut cands = candidates_from_mask(&mask, rw, rh, true);
        let wf = w as f64;
        let hf = h as f64;
        for (cx, cy, _, _) in cands.iter_mut() {
            *cx += x0 as f64;
            *cy += y0 as f64;
        }
        cands.retain(|&(cx, cy, _, _)| {
            cx / wf >= 0.015 && cx / wf <= 0.985 && cy / hf >= 0.015 && cy / hf <= 0.985
        });
        if let Some((u, v, r)) = self.exclude {
            let ex = u * wf;
            let ey = v * hf;
            let rp = (r * wf).max(10.0);
            cands.retain(|&(cx, cy, _, _)| ((cx - ex).powi(2) + (cy - ey).powi(2)).sqrt() > rp);
        }
        self.select(&cands, frame_idx, fps)
    }
}

pub struct RefTracker {
    width: usize,
    last: Option<(i64, f64, f64)>,
    vx: f64,
    vy: f64,
}

impl RefTracker {
    pub fn new(width: usize) -> Self {
        RefTracker { width, last: None, vx: 0.0, vy: 0.0 }
    }

    fn update_state(&mut self, frame_idx: i64, x: f64, y: f64, fps: f64) {
        if let Some((lf, lx, ly)) = self.last {
            let dt = (frame_idx - lf) as f64 / fps;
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

    pub fn update(&mut self, frame_idx: i64, cands: &[(f64, f64, f64)], fps: f64) -> Option<(f64, f64)> {
        if cands.is_empty() {
            return None;
        }
        if let Some((lf, lx, ly)) = self.last {
            let gap = (frame_idx - lf) as f64 / fps;
            if gap > 0.0 && gap <= 0.7 {
                let px = lx + self.vx * gap;
                let py = ly + self.vy * gap;
                let gate = (0.055 * self.width as f64).max(26.0) + (self.vx * self.vx + self.vy * self.vy).sqrt() * gap * 0.75;
                let mut best: Option<(f64, f64)> = None;
                let mut best_score = -1e9f64;
                for &(x, y, conf) in cands {
                    let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                    if d > gate {
                        continue;
                    }
                    let score = conf - 0.45 * d / gate;
                    if score > best_score {
                        best_score = score;
                        best = Some((x, y));
                    }
                }
                if let Some(b) = best {
                    self.update_state(frame_idx, b.0, b.1, fps);
                    return Some(b);
                }
            }
        }
        let best = cands
            .iter()
            .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
            .copied()
            .unwrap();
        if best.2 < 0.35 {
            return None;
        }
        self.update_state(frame_idx, best.0, best.1, fps);
        Some((best.0, best.1))
    }
}

pub fn torso_hue(frame: &Frame, x1: f64, y1: f64, x2: f64, y2: f64) -> Option<f64> {
    let (w, h) = (frame.width as f64, frame.height as f64);
    let bw = x2 - x1;
    let bh = y2 - y1;
    if bw < 4.0 || bh < 8.0 {
        return None;
    }
    let tx1 = (x1 + 0.2 * bw).max(0.0) as usize;
    let tx2 = (x2 - 0.2 * bw).min(w) as usize;
    let ty1 = (y1 + 0.15 * bh).max(0.0) as usize;
    let ty2 = (y1 + 0.55 * bh).min(h) as usize;
    if tx2 <= tx1 + 2 || ty2 <= ty1 + 2 {
        return None;
    }
    let mut hist = [0usize; 180];
    let mut count = 0usize;
    for y in ty1..ty2.min(frame.height) {
        for x in tx1..tx2.min(frame.width) {
            let p = frame.pixel(x, y);
            let (hh, s, v) = crate::img::rgb_to_hsv(p[0], p[1], p[2]);
            if s >= 70 && v >= 50 {
                hist[hh as usize] += 1;
                count += 1;
            }
        }
    }
    if count < 12 {
        return None;
    }
    let mut best = 0usize;
    for i in 1..180 {
        if hist[i] > hist[best] {
            best = i;
        }
    }
    Some(best as f64)
}

pub enum DetectOut {
    Point(f64, f64),
    Dict(Detections),
}

pub enum Detector {
    Dfine(DfineDetector),
    Yolo(YoloBallDetector),
    Hsv(HsvTracker),
    Ballnet {
        ball: BallNetDetector,
        scene: Option<DfineDetector>,
    },
}

impl Detector {
    pub fn name(&self) -> &'static str {
        match self {
            Detector::Dfine(_) => "dfine",
            Detector::Yolo(_) => "yolo",
            Detector::Hsv(_) => "hsv",
            Detector::Ballnet { .. } => "ballnet",
        }
    }

    pub fn call(&mut self, frame: &Frame, idx: i64, fps: f64) -> Option<DetectOut> {
        match self {
            Detector::Dfine(d) => {
                let det = d.detect(frame, None);
                Some(DetectOut::Dict(det))
            }
            Detector::Yolo(y) => y.detect(frame).map(|(x, y)| DetectOut::Point(x as f64, y as f64)),
            Detector::Hsv(t) => t.call(frame, idx, fps).map(|(x, y)| DetectOut::Point(x, y)),
            Detector::Ballnet { ball, scene } => {
                let det = match scene {
                    Some(scene_det) => {
                        let (scene_res, ball_res) = rayon::join(
                            || scene_det.detect(frame, None),
                            || ball.detect(frame, None),
                        );
                        let mut out = scene_res;
                        out.balls = ball_res.balls;
                        out
                    }
                    None => ball.detect(frame, None),
                };
                Some(DetectOut::Dict(det))
            }
        }
    }
}

pub fn make_detector(config: &Value, width: usize, _prefer_dfine: bool) -> Result<(Detector, String)> {
    let choice = config
        .get("detector")
        .and_then(|v| v.as_str())
        .unwrap_or("auto")
        .to_lowercase();
    let model_for = |key: &str, name: &str| -> Option<PathBuf> {
        match config.get(key).and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => Some(PathBuf::from(s)),
            _ => resolve_model_path(name),
        }
    };
    let explicit = |key: &str| {
        config
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false)
    };
    let dconf = config.get("dfineConf").and_then(|v| v.as_f64()).unwrap_or(0.25) as f32;
    let load_scene = || -> Option<DfineDetector> {
        let path = model_for("dfineModelPath", "dfine-s-ball-fp16.onnx")?;
        if path.exists() {
            DfineDetector::new(&path, dconf).ok()
        } else {
            None
        }
    };
    let load_ballnet = |path: &Path| -> Result<BallNetDetector> {
        let conf = config.get("ballnetConf").and_then(|v| v.as_f64()).unwrap_or(0.25) as f32;
        let imgsz = config.get("ballnetImgsz").and_then(|v| v.as_u64()).unwrap_or(960) as usize;
        BallNetDetector::new(path, conf, imgsz)
    };

    if choice == "ballnet" || choice == "ptz" {
        let Some(path) = model_for("ballnetModelPath", "ballnet-ptz.onnx") else {
            return Err(anyhow!("FileNotFoundError: modelo BallNet PTZ no encontrado"));
        };
        if !path.exists() {
            return Err(anyhow!("FileNotFoundError: {}", path.display()));
        }
        let ball = load_ballnet(&path)?;
        let scene = load_scene();
        return Ok((Detector::Ballnet { ball, scene }, "ballnet".to_string()));
    }
    if choice == "auto" {
        // Bundled profile: BallNet PTZ first (trained for our cameras), then
        // D-FINE, then YOLO, and finally the HSV fallback.
        if let Some(path) = model_for("ballnetModelPath", "ballnet-ptz.onnx") {
            if path.exists() {
                if let Ok(ball) = load_ballnet(&path) {
                    let scene = load_scene();
                    return Ok((Detector::Ballnet { ball, scene }, "ballnet".to_string()));
                }
            }
        }
        if let Some(path) = model_for("dfineModelPath", "dfine-s-ball-fp16.onnx") {
            if path.exists() {
                if let Ok(det) = DfineDetector::new(&path, dconf) {
                    return Ok((Detector::Dfine(det), "dfine".to_string()));
                }
            }
        }
        if let Some(path) = model_for("modelPath", "yolov8n.onnx") {
            if path.exists() {
                if let Ok(yolo) = YoloBallDetector::new(&path, 0.25) {
                    return Ok((Detector::Yolo(yolo), "yolo".to_string()));
                }
            }
        }
    }
    if choice == "dfine" {
        let Some(path) = model_for("dfineModelPath", "dfine-s-ball-fp16.onnx") else {
            return Err(anyhow!("FileNotFoundError: modelo D-FINE no encontrado"));
        };
        if !path.exists() {
            return Err(anyhow!("FileNotFoundError: {}", path.display()));
        }
        let det = DfineDetector::new(&path, dconf)?;
        return Ok((Detector::Dfine(det), "dfine".to_string()));
    }
    if choice == "yolo" {
        let Some(path) = model_for("modelPath", "yolov8n.onnx") else {
            return Err(anyhow!("FileNotFoundError: modelo YOLO no encontrado"));
        };
        if !path.exists() {
            return Err(anyhow!("FileNotFoundError: {}", path.display()));
        }
        let yolo = YoloBallDetector::new(&path, 0.25)?;
        return Ok((Detector::Yolo(yolo), "yolo".to_string()));
    }
    let _ = explicit;
    let roi = config.get("roi").and_then(|v| v.as_array()).and_then(|a| {
        if a.len() == 4 {
            Some([
                a[0].as_f64()?,
                a[1].as_f64()?,
                a[2].as_f64()?,
                a[3].as_f64()?,
            ])
        } else {
            None
        }
    });
    let rim = config.get("rim").and_then(|r| {
        let u = r.get("u")?.as_f64()?;
        let v = r.get("v")?.as_f64()?;
        let ru = r.get("radiusU").and_then(|x| x.as_f64()).unwrap_or(0.012);
        Some((u, v, ru * 2.2))
    });
    let enhanced = roi.is_some()
        || config.get("fallback2d").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut hsv = if enhanced {
        HsvTracker::with_roi(width, roi)
    } else {
        HsvTracker::new(width)
    };
    if enhanced {
        if let Some((u, v, r)) = rim {
            hsv = hsv.with_exclude(u, v, r);
        }
    }
    Ok((Detector::Hsv(hsv), "hsv".to_string()))
}

// ── Chunked scan ────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct RawPersonObs {
    pub x: f64,
    pub y: f64,
    pub hue: Option<f64>,
    pub conf: f64,
}


#[allow(clippy::too_many_arguments)]
pub fn scan_chunks(
    input_path: &Path,
    stride: i64,
    scan_w: usize,
    scan_h: usize,
    work_w: usize,
    work_h: usize,
    hwaccel: bool,
    detector: &mut Detector,
    fps: f64,
    chunk_frames: f64,
    num_chunks: usize,
    total_frames: i64,
    mut progress: Option<&mut dyn FnMut(usize, f64)>,
    frame_map: Option<&HashMap<i64, Mat3>>,
    mut tracker: Option<&mut RefTracker>,
    mut details_sink: Option<&mut Vec<(i64, Vec<RawPersonObs>)>>,
    mut on_chunk: impl FnMut(usize, Vec<Point3>, i64, bool),
) -> Result<()> {
    let mut sampler = VideoSampler::open(input_path, stride, scan_w, scan_h, hwaccel)?;
    let tracking = frame_map.is_some();
    let scale = work_w as f64 / scan_w as f64;
    let mut next_idx: i64 = 0;
    let mut eof = false;
    let batch_size = 16usize;
    for k in 0..num_chunks {
        let end_frame = if k < num_chunks - 1 {
            Some(((k + 1) as f64 * chunk_frames).round() as i64)
        } else {
            None
        };
        let chunk_start = next_idx;
        let chunk_len = if let Some(ef) = end_frame {
            (ef - chunk_start).max(1)
        } else if total_frames > chunk_start {
            total_frames - chunk_start
        } else {
            (chunk_frames.round() as i64).max(1)
        };
        let mut chunk_points: Vec<Point3> = Vec::new();
        while !eof {
            if let Some(ef) = end_frame {
                if next_idx >= ef {
                    break;
                }
            }
            let mut batch: Vec<(i64, Frame)> = Vec::with_capacity(batch_size);
            while batch.len() < batch_size {
                if let Some(ef) = end_frame {
                    if next_idx >= ef {
                        break;
                    }
                }
                match sampler.next_frame() {
                    Some((idx, frame)) => {
                        next_idx = idx + stride;
                        batch.push((idx, frame));
                    }
                    None => {
                        eof = true;
                        break;
                    }
                }
            }
            if batch.is_empty() {
                break;
            }
            let hits: Vec<Option<DetectOut>> = batch
                .iter()
                .map(|(idx, f)| detector.call(f, *idx, fps))
                .collect();
            for ((idx, small), hit) in batch.iter().zip(hits.into_iter()) {
                let Some(hit) = hit else { continue };
                if tracking {
                    let Some(hinv) = frame_map.and_then(|m| m.get(idx)) else { continue };
                    match hit {
                        DetectOut::Dict(det) => {
                            let mut cands: Vec<(f64, f64, f64)> = Vec::new();
                            for &(bx, by, bc, _bw, _bh) in &det.balls {
                                let (rx, ry) = apply_h(hinv, bx as f64 * scale, by as f64 * scale);
                                if rx.is_finite() && ry.is_finite() {
                                    cands.push((rx, ry, bc as f64));
                                }
                            }
                            if let Some(tr) = tracker.as_deref_mut() {
                                if let Some(best) = tr.update(*idx, &cands, fps) {
                                    chunk_points.push((*idx, best.0, best.1));
                                }
                            }
                            if let Some(sink) = details_sink.as_deref_mut() {
                                let mut persons: Vec<RawPersonObs> = Vec::new();
                                for &(x1, y1, x2, y2, pc) in &det.persons {
                                    if pc < 0.4 {
                                        continue;
                                    }
                                    let bh = (y2 - y1) as f64 * scale;
                                    if bh < 0.05 * work_h as f64 {
                                        continue;
                                    }
                                    let fx = (x1 + x2) as f64 * 0.5 * scale;
                                    let fy = y2 as f64 * scale;
                                    let (rx, ry) = apply_h(hinv, fx, fy);
                                    if !(rx.is_finite() && ry.is_finite()) {
                                        continue;
                                    }
                                    persons.push(RawPersonObs {
                                        x: rx,
                                        y: ry,
                                        hue: torso_hue(small, x1 as f64, y1 as f64, x2 as f64, y2 as f64),
                                        conf: pc as f64,
                                    });
                                }
                                if !persons.is_empty() {
                                    sink.push((*idx, persons));
                                }
                            }
                        }
                        DetectOut::Point(x, y) => {
                            let (rx, ry) = apply_h(hinv, x * scale, y * scale);
                            if rx.is_finite() && ry.is_finite() {
                                chunk_points.push((*idx, rx, ry));
                            }
                        }
                    }
                } else {
                    match hit {
                        DetectOut::Dict(det) => {
                            if let Some(best) = det
                                .balls
                                .iter()
                                .max_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal))
                            {
                                chunk_points.push((*idx, best.0 as f64 * scale, best.1 as f64 * scale));
                            }
                            if let Some(sink) = details_sink.as_deref_mut() {
                                let mut persons: Vec<RawPersonObs> = Vec::new();
                                for &(x1, y1, x2, y2, pc) in &det.persons {
                                    if pc < 0.4 {
                                        continue;
                                    }
                                    let bh = (y2 - y1) as f64 * scale;
                                    if bh < 0.05 * work_h as f64 {
                                        continue;
                                    }
                                    let fx = (x1 + x2) as f64 * 0.5 * scale;
                                    let fy = y2 as f64 * scale;
                                    persons.push(RawPersonObs {
                                        x: fx,
                                        y: fy,
                                        hue: torso_hue(small, x1 as f64, y1 as f64, x2 as f64, y2 as f64),
                                        conf: pc as f64,
                                    });
                                }
                                if !persons.is_empty() {
                                    sink.push((*idx, persons));
                                }
                            }
                        }
                        DetectOut::Point(x, y) => {
                            chunk_points.push((*idx, x * scale, y * scale));
                        }
                    }
                }
            }
            if let Some(p) = progress.as_deref_mut() {
                let done = (next_idx - chunk_start) as f64 / chunk_len as f64;
                p(k, done.min(1.0));
            }
        }
        let last_frame = if next_idx > 0 { next_idx - stride } else { -1 };
        on_chunk(k, chunk_points, last_frame, eof);
        if eof {
            break;
        }
    }
    Ok(())
}

// ── Flight windows & 3D reconstruction ──────────────────────────────────────

pub fn runs(points: &[Point3], max_gap: i64) -> Vec<Vec<Point3>> {
    let mut out: Vec<Vec<Point3>> = Vec::new();
    let mut cur: Vec<Point3> = Vec::new();
    for &p in points {
        if let Some(last) = cur.last() {
            if p.0 - last.0 > max_gap {
                out.push(std::mem::take(&mut cur));
            }
        }
        cur.push(p);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[derive(Clone, Debug)]
pub struct Fit {
    pub frame0: f64,
    pub t_end: f64,
    pub x0: f64,
    pub vx: f64,
    pub y0: f64,
    pub vy: f64,
    pub ay: f64,
    pub t_apex: f64,
    pub y_apex: f64,
    pub x_apex: f64,
    pub rms: f64,
    pub n: usize,
}

pub fn fit_window(run: &[Point3], a: usize, b: usize, fps: f64) -> Option<Fit> {
    let slice = &run[a..=b];
    if slice.len() < 4 {
        return None;
    }
    let frames: Vec<f64> = slice.iter().map(|p| p.0 as f64).collect();
    let xs: Vec<f64> = slice.iter().map(|p| p.1).collect();
    let ys: Vec<f64> = slice.iter().map(|p| p.2).collect();
    let t: Vec<f64> = frames.iter().map(|f| (f - frames[0]) / fps).collect();
    let t_end = *t.last()?;
    if t_end <= 0.05 {
        return None;
    }
    // Linear fit x(t) = vx t + x0.
    let n = t.len() as f64;
    let mt = t.iter().sum::<f64>() / n;
    let mx = xs.iter().sum::<f64>() / n;
    let mut cov = 0.0;
    let mut var = 0.0;
    for i in 0..t.len() {
        cov += (t[i] - mt) * (xs[i] - mx);
        var += (t[i] - mt) * (t[i] - mt);
    }
    if var <= 0.0 {
        return None;
    }
    let vx = cov / var;
    let x0 = mx - vx * mt;
    let coef = crate::pipeline::polyfit2(&t, &ys)?;
    let (ay, vy, y0) = (coef[0], coef[1], coef[2]);
    if ay <= 1e-3 {
        return None;
    }
    let t_apex = -vy / (2.0 * ay);
    if !(t_apex > 0.02 && t_apex < t_end - 0.02) {
        return None;
    }
    let mut sum = 0.0;
    for i in 0..t.len() {
        let resid = ys[i] - (y0 + vy * t[i] + ay * t[i] * t[i]);
        sum += resid * resid;
    }
    let rms = (sum / t.len() as f64).sqrt();
    Some(Fit {
        frame0: frames[0],
        t_end,
        x0,
        vx,
        y0,
        vy,
        ay,
        t_apex,
        y_apex: y0 + vy * t_apex + ay * t_apex * t_apex,
        x_apex: x0 + vx * t_apex,
        rms,
        n: t.len(),
    })
}

pub fn flight_windows(run: &[Point3], fps: f64, _width: usize, height: usize) -> Vec<(usize, usize)> {
    let n = run.len();
    if n < 5 {
        return Vec::new();
    }
    let ys: Vec<f64> = run.iter().map(|p| p.2).collect();
    let mut apexes: Vec<usize> = Vec::new();
    for i in 1..n - 1 {
        if ys[i] <= ys[i - 1] && ys[i] <= ys[i + 1] {
            apexes.push(i);
        }
    }
    let mut argmin = 0usize;
    for i in 1..n {
        if ys[i] < ys[argmin] {
            argmin = i;
        }
    }
    apexes.push(argmin);
    apexes.sort_by(|&a, &b| ys[a].partial_cmp(&ys[b]).unwrap_or(std::cmp::Ordering::Equal));
    apexes.dedup();
    let rms_limit = (4.0f64).max(0.018 * height as f64);
    let mut windows = Vec::new();
    let mut used = vec![false; n];
    for apex in apexes {
        if used[apex] {
            continue;
        }
        // Retry wider seeds: a jittered apex neighbourhood can poison the
        // 5-point fit while a wider window still captures the parabola.
        let mut seed: Option<(usize, usize, Fit)> = None;
        let mut last_rms_fail = false;
        for half in [2usize, 3, 4, 6, 8] {
            let (sa, sb) = (apex.saturating_sub(half), (apex + half).min(n - 1));
            if sb - sa + 1 < 4 {
                continue;
            }
            match fit_window(run, sa, sb, fps) {
                Some(f) if f.rms <= rms_limit => {
                    if half > 2 {
                        crate::diag::bump("win:seed_widened");
                    }
                    seed = Some((sa, sb, f));
                    break;
                }
                Some(_) => last_rms_fail = true,
                None => {}
            }
        }
        let (mut a, mut b, mut fit) = match seed {
            Some(v) => v,
            None => {
                if last_rms_fail {
                    crate::diag::bump("win:apex_fit_rms");
                } else {
                    crate::diag::bump("win:apex_fit_none");
                }
                continue;
            }
        };
        loop {
            let mut grew = false;
            if a > 0 && (b - a) < 45 {
                if let Some(f2) = fit_window(run, a - 1, b, fps) {
                    if f2.rms <= rms_limit {
                        a -= 1;
                        fit = f2;
                        grew = true;
                    }
                }
            }
            if b < n - 1 && (b - a) < 45 {
                if let Some(f2) = fit_window(run, a, b + 1, fps) {
                    if f2.rms <= rms_limit {
                        b += 1;
                        fit = f2;
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
        if b - a + 1 < 5 {
            crate::diag::bump("win:too_short");
            continue;
        }
        let rise = fit.y0 - fit.y_apex;
        crate::diag::sample("win:rise", rise);
        if rise < (5.0f64).max(0.02 * height as f64) {
            crate::diag::bump("win:rise_too_small");
            continue;
        }
        crate::diag::bump("win:accepted");
        windows.push((a, b));
        for u in used.iter_mut().take(b + 1).skip(a) {
            *u = true;
        }
    }
    windows
}

fn project_residuals(sol: &[f64; 7], t: &[f64], xs: &[f64], ys: &[f64], p: &[[f64; 4]; 3]) -> Vec<f64> {
    let (xr, yr, zr, vx, vy, vz, dt_rel) = (sol[0], sol[1], sol[2], sol[3], sol[4], sol[5], sol[6]);
    let mut out = Vec::with_capacity(2 * t.len());
    for i in 0..t.len() {
        let tau = t[i] + dt_rel;
        let x = xr + vx * tau;
        let y = yr + vy * tau - 0.5 * G * tau * tau;
        let z = zr + vz * tau;
        let q0 = p[0][0] * x + p[0][1] * y + p[0][2] * z + p[0][3];
        let q1 = p[1][0] * x + p[1][1] * y + p[1][2] * z + p[1][3];
        let q2 = p[2][0] * x + p[2][1] * y + p[2][2] * z + p[2][3];
        out.push(q0 / q2 - xs[i]);
        out.push(q1 / q2 - ys[i]);
    }
    out
}

fn prior_residuals(sol: &[f64; 7], dt_mid: f64, dt_max: f64) -> [f64; 7] {
    let (xr, yr, zr, _vx, vy, _vz, dt_rel) = (sol[0], sol[1], sol[2], sol[3], sol[4], sol[5], sol[6]);
    let apex = yr + vy * vy / (2.0 * G);
    [
        10.0 * (yr - 2.1),
        6.0 * (2.7 - apex).max(0.0),
        6.0 * (apex - 7.5).max(0.0),
        4.0 * (-8.5 - xr).max(0.0) + 4.0 * (xr - 8.5).max(0.0),
        4.0 * (-1.5 - zr).max(0.0) + 4.0 * (zr - 15.0).max(0.0),
        25.0 * (dt_rel - dt_mid),
        40.0 * (-dt_rel).max(0.0) + 40.0 * (dt_rel - dt_max).max(0.0),
    ]
}

fn huber_cost(sol: &[f64; 7], t: &[f64], xs: &[f64], ys: &[f64], p: &[[f64; 4]; 3], dt_mid: f64, dt_max: f64) -> f64 {
    let r = project_residuals(sol, t, xs, ys, p);
    let mut sum = 0.0;
    for v in &r {
        let a = v.abs();
        sum += if a <= HUBER_PX { 0.5 * v * v } else { HUBER_PX * (a - 0.5 * HUBER_PX) };
    }
    let pr = prior_residuals(sol, dt_mid, dt_max);
    sum + 0.5 * pr.iter().map(|v| v * v).sum::<f64>()
}

#[allow(clippy::too_many_arguments)]
fn lm_fit(t: &[f64], xs: &[f64], ys: &[f64], init: [f64; 7], p: &[[f64; 4]; 3], dt_mid: f64, dt_max: f64, iters: usize) -> ([f64; 7], f64) {
    let mut sol = init;
    let mut lam = 1e-2;
    let mut r = project_residuals(&sol, t, xs, ys, p);
    let mut cost = huber_cost(&sol, t, xs, ys, p, dt_mid, dt_max);
    for _ in 0..iters {
        let prev_cost = cost;
        let wgt: Vec<f64> = r
            .iter()
            .map(|v| {
                let a = v.abs();
                if a <= HUBER_PX { 1.0 } else { HUBER_PX / a.max(1e-9) }
            })
            .collect();
        let sw: Vec<f64> = wgt.iter().map(|w| w.sqrt()).collect();
        let m = r.len();
        let mut jw = vec![vec![0.0f64; 7]; m];
        for k in 0..7 {
            let mut d = sol;
            d[k] += 1e-3;
            let rk = project_residuals(&d, t, xs, ys, p);
            for i in 0..m {
                jw[i][k] = (rk[i] - r[i]) / 1e-3 * sw[i];
            }
        }
        let rw: Vec<f64> = (0..m).map(|i| r[i] * sw[i]).collect();
        let pr = prior_residuals(&sol, dt_mid, dt_max);
        let mut jp = vec![vec![0.0f64; 7]; 7];
        for k in 0..7 {
            let mut d = sol;
            d[k] += 1e-3;
            let pk = prior_residuals(&d, dt_mid, dt_max);
            for i in 0..7 {
                jp[i][k] = (pk[i] - pr[i]) / 1e-3;
            }
        }
        let mut a = vec![vec![0.0f64; 7]; 7];
        for i in 0..7 {
            for j in 0..7 {
                let mut v = 0.0;
                for row in 0..m {
                    v += jw[row][i] * jw[row][j];
                }
                for row in 0..7 {
                    v += jp[row][i] * jp[row][j];
                }
                if i == j {
                    v += lam;
                }
                a[i][j] = v;
            }
        }
        let mut bvec = vec![0.0f64; 7];
        for i in 0..7 {
            let mut v = 0.0;
            for row in 0..m {
                v += jw[row][i] * rw[row];
            }
            for row in 0..7 {
                v += jp[row][i] * pr[row];
            }
            bvec[i] = -v;
        }
        let step = match solve_linear(a, bvec) {
            Some(s) => s,
            None => break,
        };
        let mut new_sol = sol;
        for i in 0..7 {
            new_sol[i] += step[i];
        }
        let c2 = huber_cost(&new_sol, t, xs, ys, p, dt_mid, dt_max);
        if c2 < cost {
            sol = new_sol;
            r = project_residuals(&sol, t, xs, ys, p);
            cost = c2;
            lam = (lam * 0.4).max(1e-8);
            if prev_cost - cost < 1e-5 {
                break;
            }
        } else {
            lam = (lam * 5.0).min(1e8);
        }
    }
    (sol, cost)
}

#[allow(clippy::too_many_arguments)]
fn reconstruct_flight(
    run: &[Point3],
    a: usize,
    b: usize,
    fps: f64,
    cam: &mut Camera,
    dt_mid: f64,
    dt_max: f64,
) -> Option<([f64; 7], Vec<f64>, Vec<f64>, Vec<f64>)> {
    let slice = &run[a..=b];
    let frames: Vec<f64> = slice.iter().map(|p| p.0 as f64).collect();
    let xs: Vec<f64> = slice.iter().map(|p| p.1).collect();
    let ys: Vec<f64> = slice.iter().map(|p| p.2).collect();
    let t: Vec<f64> = frames.iter().map(|f| (f - frames[0]) / fps).collect();
    if t.len() < 5 || *t.last()? <= 0.05 {
        return None;
    }
    let p = cam.p3;
    let (rx, rz) = cam.court_at(xs[0], ys[0], 2.1);
    let dist = ((rx - HOOP_X).powi(2) + (rz - HOOP_Z).powi(2)).sqrt();
    if dist < 0.3 {
        crate::diag::bump("rec:under_rim");
        return None;
    }
    let ux = (HOOP_X - rx) / dist;
    let uz = (HOOP_Z - rz) / dist;
    let mut best: Option<([f64; 7], f64)> = None;
    for factor in [0.7, 1.0, 1.4] {
        let vh = dist / (t[t.len() - 1] * 0.8).max(0.6) * factor;
        for vy0 in [5.5, 6.5, 7.5] {
            let init = [rx, 2.1, rz, ux * vh, vy0, uz * vh, dt_mid];
            let (sol, cost) = lm_fit(&t, &xs, &ys, init, &p, dt_mid, dt_max, 80);
            if best.map(|b| cost < b.1).unwrap_or(true) {
                best = Some((sol, cost));
            }
        }
    }
    let mut sol = match best {
        Some(b) => b.0,
        None => {
            crate::diag::bump("rec:no_fit");
            return None;
        }
    };
    for _ in 0..3 {
        let (y0, vy) = (sol[1], sol[4]);
        let disc = vy * vy - 2.0 * G * (RIM_HEIGHT - y0);
        if disc < 0.0 {
            break;
        }
        let t_rim = (vy + disc.sqrt()) / G;
        let t_cut = t_rim - sol[6] + 0.06;
        let keep: Vec<usize> = (0..t.len()).filter(|&i| t[i] <= t_cut).collect();
        if keep.len() < 6 || keep.len() == t.len() {
            break;
        }
        let tk: Vec<f64> = keep.iter().map(|&i| t[i]).collect();
        let xk: Vec<f64> = keep.iter().map(|&i| xs[i]).collect();
        let yk: Vec<f64> = keep.iter().map(|&i| ys[i]).collect();
        let (s2, _c) = lm_fit(&tk, &xk, &yk, sol, &p, dt_mid, dt_max, 80);
        sol = s2;
    }
    Some((sol, t, xs, ys))
}

fn miss_type_3d(tx: f64, tz: f64, rx: f64, rz: f64) -> &'static str {
    let (ox, oz) = (tx - HOOP_X, tz - HOOP_Z);
    let mut ux = HOOP_X - rx;
    let mut uz = HOOP_Z - rz;
    let l = (ux * ux + uz * uz).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    ux /= l;
    uz /= l;
    let along = ox * ux + oz * uz;
    let perp = ox * (-uz) + oz * ux;
    if along.abs() >= perp.abs() {
        if along > 0.0 { "long" } else { "short" }
    } else if perp > 0.0 {
        "right"
    } else {
        "left"
    }
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_window(
    run: &[Point3],
    a: usize,
    b: usize,
    fps: f64,
    cam: &mut Camera,
    dt_mid: f64,
    dt_max: f64,
) -> Option<Value> {
    let (sol, t, xs, ys) = match reconstruct_flight(run, a, b, fps, cam, dt_mid, dt_max) {
        Some(v) => v,
        None => {
            crate::diag::bump("ev:reconstruct_fail");
            return None;
        }
    };
    let (x0, y0, z0, vx, vy, vz, dt_rel) = (sol[0], sol[1], sol[2], sol[3], sol[4], sol[5], sol[6]);
    let apex = y0 + vy * vy / (2.0 * G);
    let dist = ((x0 - HOOP_X).powi(2) + (z0 - HOOP_Z).powi(2)).sqrt();
    crate::diag::sample("ev:x0", x0);
    crate::diag::sample("ev:y0", y0);
    crate::diag::sample("ev:z0", z0);
    crate::diag::sample("ev:apex", apex);
    crate::diag::sample("ev:dist", dist);
    crate::diag::sample("ev:vy", vy);
    crate::diag::sample("ev:t_len", t.len() as f64);
    if !(1.2..=3.2).contains(&y0) {
        crate::diag::bump("ev:release_height");
        crate::diag::sample("bad_y0", y0);
        return None;
    }
    if !(2.6..=8.5).contains(&apex) {
        crate::diag::bump("ev:apex_height");
        crate::diag::sample("bad_apex", apex);
        return None;
    }
    if x0.abs() > 8.5 || z0 < -1.5 || z0 > 15.0 {
        crate::diag::bump("ev:release_off_court");
        crate::diag::sample("off_x0", x0);
        crate::diag::sample("off_z0", z0);
        return None;
    }
    if !(0.4..=11.5).contains(&dist) {
        crate::diag::bump("ev:distance");
        crate::diag::sample("bad_dist", dist);
        return None;
    }
    let disc = vy * vy - 2.0 * G * (RIM_HEIGHT - y0);
    if disc < 0.0 {
        crate::diag::bump("ev:rim_unreachable");
        return None;
    }
    let t_rim = (vy + disc.sqrt()) / G;
    if !(0.25..=4.0).contains(&t_rim) {
        crate::diag::bump("ev:rim_time");
        return None;
    }
    let tx = x0 + vx * t_rim;
    let tz = z0 + vz * t_rim;
    let d_rim = ((tx - HOOP_X).powi(2) + (tz - HOOP_Z).powi(2)).sqrt();
    let r = project_residuals(&sol, &t, &xs, &ys, &cam.p3);
    let rms = (r.iter().map(|v| v * v).sum::<f64>() / r.len() as f64).sqrt();
    crate::diag::sample("ev:rms", rms);
    let rms_limit = (4.5f64).max(0.024 * cam.height as f64);
    if rms > rms_limit {
        crate::diag::bump("ev:rms");
        crate::diag::sample("bad_rms", rms);
        return None;
    }
    let t_floor = (vy + (vy * vy + 2.0 * G * (y0 - 0.12).max(0.0)).sqrt()) / G;
    let fx = x0 + vx * t_floor;
    let fz = z0 + vz * t_floor;
    let d_floor = ((fx - HOOP_X).powi(2) + (fz - HOOP_Z).powi(2)).sqrt();
    let make_r = RIM_RADIUS_M;
    let miss_r = 3.2 * RIM_RADIUS_M;
    let (outcome, miss_type, tgt): (&str, Option<&str>, (f64, f64)) = if d_rim <= make_r {
        ("made", None, (HOOP_X, HOOP_Z))
    } else if d_rim <= miss_r {
        ("miss", Some(miss_type_3d(tx, tz, x0, z0)), (tx, tz))
    } else if d_rim <= 2.6 && apex >= 3.5 && d_floor <= 3.0 {
        ("miss", Some("airball"), (tx, tz))
    } else {
        crate::diag::bump("ev:rim_distance");
        return None;
    };
    crate::diag::bump("ev:accepted");
    let vh = (vx * vx + vz * vz).sqrt();
    let vy_rim = vy - G * t_rim;
    let entry = (-vy_rim).max(0.05).atan2(vh.max(0.05)).to_degrees();
    let release_angle = vy.max(0.05).atan2(vh.max(0.05)).to_degrees();
    let t_apex = vy / G;
    let apex_dist = vh * t_apex;
    Some(json!({
        "outcome": outcome,
        "missType": miss_type,
        "release": [x0, y0, z0],
        "velocity": [vx, vy, vz],
        "dtRel": dt_rel,
        "apexHeight": apex,
        "apexDistance": apex_dist,
        "tRim": t_rim,
        "entryAngle": entry,
        "releaseAngle": release_angle,
        "target": [tgt.0, tgt.1],
        "distance": dist,
        "rms": rms,
        "startFrame": (run[a].0 as f64 - dt_rel * fps).round() as i64,
        "endFrame": (run[a].0 as f64 + (t_rim - dt_rel) * fps).round() as i64,
    }))
}


/// 2D fallback used when the 3D camera model cannot reconstruct flights
/// (rough calibration or distant ball). Fits the arc around each local apex
/// and classifies the shot against the calibrated rim position.
fn detect_shots_2d(
    runs: &[Vec<Point3>],
    fps: f64,
    cam: &mut Camera,
    rim: &RimCfg,
    rim_r: f64,
    work_w: usize,
    work_h: usize,
    hoop: i64,
) -> Vec<Value> {
    let rim_x = rim.u * work_w as f64;
    let rim_y = rim.v * work_h as f64;
    let r = rim_r.max(4.0);
    let mut out: Vec<Value> = Vec::new();
    let mut last_t = -1e9f64;
    for run in runs {
        if run.len() < 5 {
            continue;
        }
        for i in 1..run.len() - 1 {
            if !(run[i].2 <= run[i - 1].2 && run[i].2 <= run[i + 1].2) {
                continue;
            }
            let t_ap = run[i].0 as f64 / fps;
            let mut half = 0.35f64;
            let mut lo = run.partition_point(|p| (p.0 as f64 / fps) < t_ap - half);
            let mut hi = run.partition_point(|p| (p.0 as f64 / fps) <= t_ap + half);
            if hi - lo < 4 {
                half = 0.65;
                lo = run.partition_point(|p| (p.0 as f64 / fps) < t_ap - half);
                hi = run.partition_point(|p| (p.0 as f64 / fps) <= t_ap + half);
            }
            if hi - lo < 4 {
                continue;
            }
            let slice = &run[lo..hi];
            let ts: Vec<f64> = slice.iter().map(|p| p.0 as f64 / fps).collect();
            let xs: Vec<f64> = slice.iter().map(|p| p.1).collect();
            let ys: Vec<f64> = slice.iter().map(|p| p.2).collect();
            let coef = match crate::pipeline::polyfit2(&ts, &ys) {
                Some(c) => c,
                None => {
                    crate::diag::bump("f2d:polyfit");
                    continue;
                }
            };
            let (a2, b2, c2) = (coef[0], coef[1], coef[2]);
            if a2 <= 1e-4 {
                crate::diag::bump("f2d:not_opening");
                continue;
            }
            let t_apex = -b2 / (2.0 * a2);
            let y_apex = a2 * t_apex * t_apex + b2 * t_apex + c2;
            if y_apex > rim_y + 1.2 * r {
                        continue;
            }
            let n = ts.len() as f64;
            let mt = ts.iter().sum::<f64>() / n;
            let mx = xs.iter().sum::<f64>() / n;
            let mut cov = 0.0;
            let mut var = 0.0;
            for j in 0..ts.len() {
                cov += (ts[j] - mt) * (xs[j] - mx);
                var += (ts[j] - mt) * (ts[j] - mt);
            }
            if var <= 0.0 {
                continue;
            }
            let vx = cov / var;
            let x0 = mx - vx * mt;
            let disc = b2 * b2 - 4.0 * a2 * (c2 - rim_y);
            if disc < 0.0 {
                continue;
            }
            let sq = disc.sqrt();
            let r1 = (-b2 - sq) / (2.0 * a2);
            let r2 = (-b2 + sq) / (2.0 * a2);
            let t_rim = r1.max(r2);
            if t_rim <= t_apex + 0.02 || t_rim - t_ap > 2.5 {
                crate::diag::bump("f2d:rim_time");
                continue;
            }
            if t_ap - last_t < 1.5 {
                crate::diag::bump("f2d:too_close");
                continue;
            }
            let x_rim = vx * t_rim + x0;
            let dx = x_rim - rim_x;
            crate::diag::sample("f2d:dx_over_r", dx.abs() / r);
            if dx.abs() <= r * 1.05 {
                crate::diag::sample("f2d:made_dx_r", dx.abs() / r);
            }
            // Never emit "made" from 2D: dx≈0 candidates still miss in depth
            // (verified on footage: 3/3 made were false, one at dx/r=0.026).
            let (outcome, miss_type) = if dx.abs() <= r * 1.05 {
                crate::diag::bump("f2d:made_suppressed");
                ("miss", Some(if dx < 0.0 { "left" } else { "right" }))
            } else if dx.abs() <= r * 3.0 {
                ("miss", Some(if dx < 0.0 { "left" } else { "right" }))
            } else if dx.abs() <= r * 5.5 && y_apex < rim_y - 1.5 * r {
                ("miss", Some("airball"))
            } else {
                crate::diag::bump("f2d:rim_offset");
                continue;
            };
            crate::diag::bump("f2d:accepted");
            let (ux, uz) = cam.court_at(slice[0].1, slice[0].2, 2.0);
            let (ux, uz) = if ux.is_finite() && uz.is_finite() {
                (ux, uz)
            } else {
                (0.0, 4.0)
            };
            let dist = ((ux - HOOP_X).powi(2) + (uz - HOOP_Z).powi(2)).sqrt();
            let zone = zone_for(ux, uz, "2P");
            let shot_type = shot_type_for(zone);
            let scale = cam.vertical_scale(ux, uz, 2.0).max(1.0);
            let rise_m = ((slice[0].2 - y_apex) / scale).clamp(0.2, 5.0);
            let t_rel = slice[0].0 as f64 / fps;
            let t_end = t_rim;
            let cand = json!({
                "outcome": outcome,
                "missType": miss_type,
                "release": [ux, 2.1, uz],
                "velocity": [0.0, 4.5, 0.0],
                "dtRel": 0.0,
                "apexHeight": 2.1 + rise_m,
                "apexDistance": rise_m * 0.8,
                "tRim": (t_end - t_rel).max(0.2),
                "entryAngle": 48.0,
                "releaseAngle": 48.0,
                "target": [HOOP_X, HOOP_Z],
                "distance": dist,
                "rms": 1.0,
                "startFrame": (t_rel * fps).round() as i64,
                "endFrame": (t_end * fps).round() as i64,
                "_order": out.len() as i64,
                "_fallback2d": true,
                "_zone": zone,
                "_shotType": shot_type,
                "_hoop": hoop,
            });
            out.push(cand);
            last_t = t_ap;
        }
    }
    out
}

// ── Teams / roster ──────────────────────────────────────────────────────────

fn build_teams(config: &Value) -> Value {
    let mut teams = Map::new();
    for side in ["home", "away"] {
        let t = config.get("teams").and_then(|v| v.get(side)).cloned().unwrap_or(Value::Null);
        let roster_cfg = config
            .get("players")
            .and_then(|v| v.get(side))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut roster: Vec<Value> = Vec::new();
        for (i, p) in roster_cfg.iter().enumerate() {
            let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if name.is_empty() {
                continue;
            }
            let number = p
                .get("number")
                .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                .unwrap_or(0);
            roster.push(json!({
                "id": format!("{side}-p{}", i + 1),
                "number": number,
                "name": name,
                "position": p.get("position").and_then(|v| v.as_str()).unwrap_or(""),
                "starter": true,
                "heightM": 1.9,
            }));
        }
        roster.push(json!({
            "id": format!("{side}-unassigned"),
            "number": 0,
            "name": "Sin asignar",
            "position": "",
            "starter": true,
            "heightM": 1.9,
        }));
        let default_name = if side == "home" { "Local" } else { "Visitante" };
        let default_short = if side == "home" { "LOC" } else { "VIS" };
        let default_color = if side == "home" { "#0054a6" } else { "#3f4a56" };
        let name = t.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(default_name);
        let short = t.get("short").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(default_short);
        let color = t.get("color").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(default_color);
        let coach = t.get("coach").and_then(|v| v.as_str()).unwrap_or("");
        teams.insert(
            side.to_string(),
            json!({
                "id": side,
                "name": name,
                "short": short,
                "color": color,
                "coach": coach,
                "roster": roster,
            }),
        );
    }
    Value::Object(teams)
}

// ── Events / dataset ────────────────────────────────────────────────────────

fn atomic_write_json(path: &Path, payload: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(payload)?;
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("match.json")));
    std::fs::write(&tmp, &text)?;
    for _ in 0..25 {
        match std::fs::rename(&tmp, path) {
            Ok(_) => return Ok(()),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
    std::fs::write(path, &text)?;
    let _ = std::fs::remove_file(&tmp);
    Ok(())
}

fn dedupe_candidates(candidates: &[Value], fps: f64) -> Vec<Value> {
    let mut ordered: Vec<Value> = candidates.to_vec();
    ordered.sort_by(|a, b| {
        let sa = a["startFrame"].as_i64().unwrap_or(0);
        let sb = b["startFrame"].as_i64().unwrap_or(0);
        sa.cmp(&sb).then_with(|| {
            let oa = a.get("_order").and_then(|v| v.as_i64()).unwrap_or(0);
            let ob = b.get("_order").and_then(|v| v.as_i64()).unwrap_or(0);
            oa.cmp(&ob)
        })
    });
    let mut kept: Vec<Value> = Vec::new();
    let min_gap = (2.0 * fps) as i64;
    for cand in ordered {
        let sf = cand["startFrame"].as_i64().unwrap_or(0);
        if let Some(prev) = kept.last() {
            let psf = prev["startFrame"].as_i64().unwrap_or(0);
            let pend = prev["endFrame"].as_i64().unwrap_or(psf);
            if sf - psf < min_gap || sf < pend {
                let clen = cand["endFrame"].as_i64().unwrap_or(0) - sf;
                let plen = prev["endFrame"].as_i64().unwrap_or(0) - psf;
                if clen > plen {
                    *kept.last_mut().unwrap() = cand;
                }
                continue;
            }
        }
        kept.push(cand);
    }
    kept
}

#[allow(clippy::too_many_arguments)]
fn build_events(
    kept: &[Value],
    fps: f64,
    q_seconds: f64,
    quarters: i64,
    attacking: &str,
    switch_half: bool,
    duration: f64,
    height: usize,
    q_bounds: Option<&[(f64, f64)]>,
) -> Vec<Value> {
    let mut events = Vec::new();
    for cand in kept {
        let rx = cand["release"][0].as_f64().unwrap_or(0.0);
        let y0 = cand["release"][1].as_f64().unwrap_or(0.0);
        let rz = cand["release"][2].as_f64().unwrap_or(0.0);
        let dist = cand["distance"].as_f64().unwrap_or(0.0);
        let zone = zone_for(rx, rz, "2P");
        let shot_type = shot_type_for(zone);
        let points_val = points_for(shot_type);
        let start_frame = cand["startFrame"].as_i64().unwrap_or(0);
        let end_frame = cand["endFrame"].as_i64().unwrap_or(0);
        let t = round_n((start_frame as f64 / fps).max(0.0), 2);
        let t_end = round_n((end_frame as f64 / fps).max(t), 2);
        let (q, clock) = match q_bounds {
            Some(b) if !b.is_empty() => quarter_at(t, b, quarters),
            _ => quarter_clock(t, q_seconds, quarters),
        };
        let mut team = if switch_half && t >= duration / 2.0 {
            if attacking == "home" { "away" } else { "home" }
        } else {
            attacking
        };
        if cand.get("_hoop").and_then(|v| v.as_i64()) == Some(2) {
            team = if team == "home" { "away" } else { "home" };
        }
        let player = format!("{team}-unassigned");
        let tgt = (cand["target"][0].as_f64().unwrap_or(0.0), cand["target"][1].as_f64().unwrap_or(0.0));
        let apex_h = cand["apexHeight"].as_f64().unwrap_or(0.0);
        let parabola = json!({
            "releaseHeightM": round_n(y0, 2),
            "apexHeightM": round_n(apex_h, 2),
            "apexDistanceM": round_n(cand["apexDistance"].as_f64().unwrap_or(0.0), 2),
            "entryAngleDeg": round_n(clamp(cand["entryAngle"].as_f64().unwrap_or(0.0), 18.0, 82.0), 1),
            "releaseAngleDeg": round_n(clamp(cand["releaseAngle"].as_f64().unwrap_or(0.0), 18.0, 85.0), 1),
            "flightTimeS": round_n(cand["tRim"].as_f64().unwrap_or(0.0), 2),
            "arcType": if apex_h >= 4.75 { "high" } else if apex_h >= 4.15 { "normal" } else { "flat" },
            "targetDistanceM": round_n(((tgt.0 - rx).powi(2) + (tgt.1 - rz).powi(2)).sqrt(), 2),
            "xfg": xfg_for(shot_type, zone, dist),
        });
        let (tu, tv) = court_uv(tgt.0, tgt.1);
        let (u, v) = court_uv(rx, rz);
        let rms = cand["rms"].as_f64().unwrap_or(0.0);
        let mut ev = json!({
            "id": format!("s-{:03}", events.len() + 1),
            "type": "shot",
            "t": t,
            "tEnd": t_end,
            "q": q,
            "clock": round_n(clock, 1),
            "team": team,
            "player": player,
            "outcome": cand["outcome"],
            "points": points_val,
            "shotType": shot_type,
            "zone": zone,
            "u": u,
            "v": v,
            "courtX": round_n(rx, 2),
            "courtZ": round_n(rz, 2),
            "distanceM": round_n(dist, 2),
            "playType": "Sin clasificar",
            "parabola": parabola,
            "flags": {"fastBreak": false, "secondChance": false, "offTurnover": false, "clutch": false},
            "shotClock": 0,
            "scoreAfter": {"home": 0, "away": 0},
            "targetU": tu,
            "targetV": tv,
            "targetCourtX": round_n(tgt.0, 2),
            "targetCourtZ": round_n(tgt.1, 2),
            "releaseFrame": start_frame,
            "endFrame": end_frame,
            "confidence": round_n((1.0 - rms / (4.5f64).max(0.024 * height as f64)).max(0.0), 2),
        });
        if cand["outcome"].as_str() == Some("miss") {
            if let Some(mt) = cand.get("missType").and_then(|v| v.as_str()) {
                ev["missType"] = json!(mt);
            }
        }
        events.push(ev);
    }
    events
}

fn score_events(events: &mut Vec<Value>, q_seconds: f64, quarters: i64) -> (Value, Vec<Value>) {
    events.sort_by(|a, b| {
        let ta = a["t"].as_f64().unwrap_or(0.0);
        let tb = b["t"].as_f64().unwrap_or(0.0);
        ta.partial_cmp(&tb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or(""))
            })
    });
    let mut score = [0i64; 2];
    let mut quarter_scores: Vec<[i64; 3]> = (1..=quarters).map(|q| [q, 0, 0]).collect();
    let mut shot_n = 0;
    let mut action_n = 0;
    for ev in events.iter_mut() {
        if ev["type"].as_str() == Some("shot") {
            shot_n += 1;
            ev["id"] = json!(format!("s-{shot_n:03}"));
            let before = score;
            let team_idx = if ev["team"].as_str() == Some("away") { 1 } else { 0 };
            if ev["outcome"].as_str() == Some("made") {
                let pts = ev["points"].as_i64().unwrap_or(0);
                score[team_idx] += pts;
                let q = ev["q"].as_i64().unwrap_or(1) as usize;
                if q >= 1 && q <= quarter_scores.len() {
                    quarter_scores[q - 1][1 + team_idx] += pts;
                }
            }
            ev["scoreAfter"] = json!({"home": score[0], "away": score[1]});
            let q = ev["q"].as_i64().unwrap_or(0);
            let clock = ev["clock"].as_f64().unwrap_or(0.0);
            let clutch = q_seconds >= 300.0
                && q == quarters
                && clock <= 300.0
                && (before[0] - before[1]).abs() <= 5;
            ev["flags"]["clutch"] = json!(clutch);
        } else {
            action_n += 1;
            ev["id"] = json!(format!("a-{action_n:03}"));
            ev["scoreAfter"] = json!({"home": score[0], "away": score[1]});
        }
    }
    let qs: Vec<Value> = quarter_scores
        .iter()
        .map(|q| json!({"q": q[0], "home": q[1], "away": q[2]}))
        .collect();
    (json!({"home": score[0], "away": score[1]}), qs)
}

#[allow(clippy::too_many_arguments)]
fn build_dataset(
    config: &Value,
    match_date: &str,
    competition: &str,
    venue: &str,
    q_seconds: f64,
    quarters: i64,
    teams: &Value,
    attacking: &str,
    switch_half: bool,
    events: &[Value],
    score: &Value,
    quarter_scores: &[Value],
    fps: f64,
    orig_w: usize,
    orig_h: usize,
    orig_frames: i64,
    duration: f64,
    work_w: usize,
    work_h: usize,
    downscaled: bool,
    detector_name: &str,
    rim_cfg: &RimCfg,
    rim_r: f64,
    paint: &[(f64, f64)],
    partial: bool,
    progress: f64,
    camera_meta: Option<Value>,
    actions: Option<&[Value]>,
) -> Value {
    let match_id = config
        .get("matchId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("match-{match_date}"));
    let starters_home: Vec<String> = teams["home"]["roster"]
        .as_array()
        .map(|r| r.iter().filter_map(|p| p["id"].as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let starters_away: Vec<String> = teams["away"]["roster"]
        .as_array()
        .map(|r| r.iter().filter_map(|p| p["id"].as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let match_obj = json!({
        "id": match_id,
        "date": match_date,
        "competition": competition,
        "venue": venue,
        "quarterSeconds": q_seconds.round() as i64,
        "quarters": quarters,
        "status": if partial { "live" } else { "final" },
        "teams": teams,
        "starters": {"home": starters_home, "away": starters_away},
        "finalScore": score,
        "quarterScores": quarter_scores,
    });
    let shot_events: Vec<&Value> = events.iter().filter(|e| e["type"].as_str() == Some("shot")).collect();
    let made = shot_events.iter().filter(|e| e["outcome"].as_str() == Some("made")).count();
    let action_events: Vec<Value> = match actions {
        Some(a) => a.to_vec(),
        None => events.iter().filter(|e| e["type"].as_str() == Some("action")).cloned().collect(),
    };
    let mut by_kind: Map<String, Value> = Map::new();
    for a in &action_events {
        let k = a.get("kind").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let cur = by_kind.get(&k).and_then(|v| v.as_i64()).unwrap_or(0);
        by_kind.insert(k, json!(cur + 1));
    }
    let mut cam_meta = camera_meta.unwrap_or_else(|| json!({"mode": "fixed"}));
    if cam_meta.get("mode").is_none() {
        cam_meta["mode"] = json!("fixed");
    }
    let stages: Vec<Value> = STAGES
        .iter()
        .map(|(id, title, desc)| json!({"id": id, "title": title, "desc": desc}))
        .collect();
    json!({
        "schema": shotcoach_version::MATCH_SCHEMA,
        "generatedAt": Local::now().format("%Y-%m-%d").to_string(),
        "match": match_obj,
        "events": events,
        "meta": {
            "video": {
                "fps": round_n(fps, 2),
                "width": orig_w,
                "height": orig_h,
                "frames": orig_frames,
                "durationS": round_n(duration, 2),
            },
            "workSize": {"width": work_w, "height": work_h},
            "downscaled": downscaled,
            "detector": detector_name,
            "camera": cam_meta,
            "calibration": {
                "rim": {"u": rim_cfg.u, "v": rim_cfg.v, "radiusU": round_n(rim_r / work_w as f64, 5)},
                "paint": paint.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(),
            },
            "shots": shot_events.len(),
            "made": made,
            "miss": shot_events.len() - made,
            "actions": {"count": action_events.len(), "byKind": by_kind},
            "rejectedFlights": 0,
            "attackingTeam": attacking,
            "switchAtHalf": switch_half,
            "partial": partial,
            "progress": round_n(progress, 1),
            "stages": stages,
            "notes": [
                "Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado.",
                "Equipo, jugador, tipo de jugada y tiros libres se asignan en la revisión; no se inventan rebotes, faltas ni pérdidas.",
                "Con cámara móvil (PTZ) el encuadre se sigue por homografía sobre el parqué y las trayectorias se llevan al fotograma de referencia.",
                "Las acciones (ataques, bloqueos, saques, pases, rebotes, pérdidas) son heurísticas a partir del balón y de las posiciones de los jugadores; revísalas antes de darlas por buenas.",
            ],
        },
    })
}

fn global_progress(stage: &str, fraction: f64) -> f64 {
    let (lo, hi) = MATCH_STAGE_RANGES
        .iter()
        .find(|(id, _, _)| *id == stage)
        .map(|(_, lo, hi)| (*lo, *hi))
        .unwrap_or((0.0, 100.0));
    round_n(lo + (hi - lo) * clamp(fraction, 0.0, 1.0), 1)
}

// ── Main entry point ────────────────────────────────────────────────────────

struct Reporter<'a> {
    cell: std::cell::RefCell<Option<&'a mut dyn FnMut(&str, f64, &str)>>,
}

impl<'a> Reporter<'a> {
    fn call(&self, stage: &str, frac: f64, msg: &str) {
        if let Some(p) = self.cell.borrow_mut().as_deref_mut() {
            p(stage, frac, msg);
        }
    }
}

pub fn process_match(
    input_path: &Path,
    out_dir: &Path,
    config: &Value,
    mut progress: Option<&mut dyn FnMut(&str, f64, &str)>,
    mut on_partial: Option<&mut dyn FnMut(&Value)>,
) -> Result<Value> {
    if !input_path.exists() {
        return Err(anyhow!("FileNotFoundError: {}", input_path.display()));
    }
    std::fs::create_dir_all(out_dir)?;

    let rim_cfg = config.get("rim").and_then(RimCfg::from_value);
    let paint: Vec<(f64, f64)> = config
        .get("paint")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default();
    let rim_cfg = match rim_cfg {
        Some(r) if paint.len() == 4 => r,
        _ => return Err(anyhow!("Falta la calibración: marca el aro y las 4 esquinas de la pintura")),
    };

    let rim2_cfg = config.get("rim2").and_then(RimCfg::from_value);
    let paint2: Vec<(f64, f64)> = config
        .get("paint2")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| Some((p.get(0)?.as_f64()?, p.get(1)?.as_f64()?)))
                .collect()
        })
        .unwrap_or_default();

    let info = probe(input_path)?;
    let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
    let orig_w = info.width;
    let orig_h = info.height;
    let mut orig_frames = info.frames;
    let duration0 = if orig_frames > 0 { orig_frames as f64 / fps } else { 0.0 };

    let max_scan_width = config
        .get("maxScanWidth")
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(1280)
        .max(2) as usize;

    let reporter = Reporter { cell: std::cell::RefCell::new(progress.take()) };

    let mut work_w = orig_w;
    let mut work_h = orig_h;
    let mut downscaled = false;
    let work_file = out_dir.join("work.mp4");
    if orig_w > max_scan_width {
        let new_w = max_scan_width.max(2) & !1;
        let mut new_h = ((orig_h as f64 * new_w as f64 / orig_w as f64).round() as usize).max(2);
        if new_h % 2 == 1 {
            new_h += 1;
        }
        work_w = new_w;
        work_h = new_h;
        downscaled = true;
    }
    let hwaccel = has_cuda() && orig_h >= 1440;

    let result = (|| -> Result<Value> {
        let stride = config.get("stride").and_then(|v| v.as_i64()).unwrap_or(3).max(1);
        let scan_width = config.get("scanWidth").and_then(|v| v.as_i64()).unwrap_or(960).max(1) as usize;
        let mut rim_r = if let Some(ru) = rim_cfg.radius_u {
            ru * work_w as f64
        } else if let Some(rp) = rim_cfg.radius_px {
            rp * (work_w as f64 / orig_w as f64)
        } else {
            config.get("rimRadiusFrac").and_then(|v| v.as_f64()).unwrap_or(0.045) * work_w as f64
        };
        rim_r = rim_r.max(3.0);
        let rim2_r = if let Some(r2) = &rim2_cfg {
            if let Some(ru) = r2.radius_u {
                ru * work_w as f64
            } else if let Some(rp) = r2.radius_px {
                rp * (work_w as f64 / orig_w as f64)
            } else {
                rim_r
            }
        } else {
            rim_r
        }
        .max(3.0);

        let mut cam = Camera::new(&paint, work_w, work_h, Some(&rim_cfg))?;
        let mut cam2: Option<Camera> = if let (Some(r2), true) = (&rim2_cfg, paint2.len() == 4) {
            Some(Camera::new(&paint2, work_w, work_h, Some(r2))?)
        } else {
            None
        };
        let dt_mid = 0.5 * stride as f64 / fps;
        let dt_max = stride as f64 / fps;

        let camera_mode = config
            .get("cameraMode")
            .and_then(|v| v.as_str())
            .unwrap_or("fixed")
            .to_lowercase();
        let tracking = camera_mode == "tracking";
        let (mut detector, detector_name) = make_detector(config, work_w, tracking)?;
        let mut work_path = input_path.to_path_buf();
        if tracking && downscaled {
            reporter.call("scan", 0.0, "Creando copia de trabajo");
            transcode_scale(input_path, &work_file, work_w, work_h, hwaccel)?;
            work_path = work_file.clone();
        }
        let scan_w = work_w.min(scan_width);
        let scan_h = if scan_w == work_w {
            work_h
        } else {
            ((work_h as f64 * scan_w as f64 / work_w as f64).round() as usize).max(1)
        };

        let teams = build_teams(config);
        let mut attacking = config
            .get("attackingTeam")
            .and_then(|v| v.as_str())
            .unwrap_or("home")
            .to_lowercase();
        if attacking != "home" && attacking != "away" {
            attacking = "home".to_string();
        }
        let switch_half = config.get("switchAtHalf").and_then(|v| v.as_bool()).unwrap_or(false);
        let quarters = config.get("quarters").and_then(|v| v.as_i64()).unwrap_or(4).max(1);
        let q_seconds_cfg = config.get("quarterSeconds").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let mut q_seconds = q_seconds_cfg;
        if q_seconds <= 0.0 {
            q_seconds = ((duration0.max(1.0)) / quarters as f64).ceil().max(1.0);
        }
        let q_bounds: Option<Vec<(f64, f64)>> = config
            .get("quarterBounds")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let a = p.as_array()?;
                        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|b| !b.is_empty());
        let match_date = config
            .get("date")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
        let competition = config.get("competition").and_then(|v| v.as_str()).unwrap_or("Partido").to_string();
        let venue = config.get("venue").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let mut chunk_seconds = config.get("chunkSeconds").and_then(|v| v.as_f64()).unwrap_or(45.0);
        if chunk_seconds <= 0.0 {
            chunk_seconds = 45.0;
        }
        let total_duration = if duration0 > 0.0 { duration0 } else { 1.0 / fps };
        chunk_seconds = chunk_seconds.max(total_duration / 2000.0);
        let num_chunks = ((total_duration / chunk_seconds).ceil() as usize).max(1);
        let chunk_frames = (chunk_seconds * fps).max(1.0);

        let scan_base = if tracking && downscaled { 0.1 } else { 0.0 };
        let scan_span = 1.0 - scan_base;
        reporter.call("scan", scan_base, "Detectando el balón");

        let mut frame_map: Option<HashMap<i64, Mat3>> = None;
        let mut ref_tracker: Option<RefTracker> = None;
        let mut raw_details: Vec<(i64, Vec<RawPersonObs>)> = Vec::new();
        let mut camera_meta = json!({"mode": "fixed"});
        if tracking {
            let ref_frame_cfg = config.get("refFrame").and_then(|v| v.as_i64());
            let ref_frame = if let Some(rf) = ref_frame_cfg {
                rf
            } else {
                let ref_time = config.get("refTime").and_then(|v| v.as_f64()).unwrap_or(0.0);
                (ref_time * fps).round() as i64
            };
            let ref_frame = ref_frame.clamp(0, (orig_frames - 1).max(0));
            reporter.call("scan", scan_base, "Siguiendo la cámara");
            let court_poly = mat3_inv(&cam.h).map(|h_court_img| {
                map_points(
                    &h_court_img,
                    &[
                        (-COURT_HALF_WIDTH, 0.0),
                        (COURT_HALF_WIDTH, 0.0),
                        (COURT_HALF_WIDTH, COURT_LENGTH),
                        (-COURT_HALF_WIDTH, COURT_LENGTH),
                    ],
                )
            });
            let track_stride = config
                .get("trackStride")
                .and_then(|v| v.as_i64())
                .unwrap_or(stride)
                .max(stride);
            let track_width = config
                .get("trackWidth")
                .and_then(|v| v.as_i64())
                .unwrap_or(640)
                .clamp(160, 1280) as usize;
            let track = track_camera(
                &work_path,
                ref_frame,
                track_stride,
                work_w,
                work_h,
                track_width,
                court_poly.as_deref(),
                Some(&mut |f| {
                    reporter.call("scan", scan_base + 0.22 * scan_span * f, "Siguiendo la cámara");
                }),
            )?;
            let mut tracked_inv: Vec<(i64, Mat3)> = track
                .homographies
                .iter()
                .filter_map(|(fi, hm)| invert_h(hm).map(|inv| (*fi, inv)))
                .collect();
            tracked_inv.sort_by_key(|(fi, _)| *fi);
            let mut fmap: HashMap<i64, Mat3> = HashMap::new();
            let lerp_mat = |a: &Mat3, b: &Mat3, f: f64| -> Mat3 {
                let mut m = [[0.0f64; 3]; 3];
                for r in 0..3 {
                    for c in 0..3 {
                        m[r][c] = a[r][c] + (b[r][c] - a[r][c]) * f;
                    }
                }
                m
            };
            // Fill the whole sampling grid. Frames inside a tracked span are
            // interpolated; short gaps are bridged by holding the nearest valid
            // homography so the scan does not drop the ball while the camera
            // briefly loses the floor. Holes longer than `max_hold_frames` are
            // still dropped: extrapolating a pan is worse than losing frames.
            let max_hold = config
                .get("trackMaxHold")
                .and_then(|v| v.as_i64())
                .unwrap_or(4)
                .max(0)
                * track_stride;
            if !tracked_inv.is_empty() {
                let total_f = orig_frames.max(1);
                let mut cursor = 0usize;
                let mut idx = 0i64;
                while idx < total_f {
                    while cursor + 1 < tracked_inv.len() && tracked_inv[cursor + 1].0 <= idx {
                        cursor += 1;
                    }
                    let (i0, h0) = &tracked_inv[cursor];
                    if *i0 == idx {
                        fmap.insert(idx, *h0);
                    } else if cursor + 1 < tracked_inv.len() && *i0 < idx {
                        let (i1, h1) = &tracked_inv[cursor + 1];
                        let span = (*i1 - *i0).max(1) as f64;
                        fmap.insert(idx, lerp_mat(h0, h1, (idx - *i0) as f64 / span));
                    } else if idx > *i0 && idx - *i0 <= max_hold {
                        fmap.insert(idx, *h0);
                    } else if idx < *i0 && *i0 - idx <= max_hold {
                        fmap.insert(idx, *h0);
                    }
                    idx += stride;
                }
            }
            frame_map = Some(fmap);
            ref_tracker = Some(RefTracker::new(work_w));
            camera_meta = json!({
                "mode": "tracking",
                "refFrame": ref_frame,
                "refTime": round_n(ref_frame as f64 / fps, 2),
                "coverage": track.coverage,
                "tracked": track.tracked,
                "lost": track.lost,
                "focal": round_n(cam.focal, 1),
            });
            reporter.call(
                "scan",
                scan_base + 0.22 * scan_span,
                &format!("Cámara seguida en el {}% de los fotogramas", (track.coverage * 100.0).round()),
            );
        }

        let gap_factor = config
            .get("maxGapFactor")
            .and_then(|v| v.as_i64())
            .unwrap_or(15)
            .max(9);
        let max_gap = stride * gap_factor;
        crate::diag::reset();
        let mut runs_list: Vec<Vec<Point3>> = Vec::new();
        let mut windows_by_run: Vec<Option<Vec<(usize, usize)>>> = Vec::new();
        let mut windows_len_by_run: Vec<usize> = Vec::new();
        let mut cache: HashMap<(i64, i64), Option<Value>> = HashMap::new();
        let mut cached_candidates: Vec<Value> = Vec::new();
        let mut window_order = 0i64;
        let mut points_count = 0usize;
        let mut last_scanned = -1i64;
        let mut eof = false;

        {
            let mut on_chunk = |k: usize, chunk_points: Vec<Point3>, last_frame: i64, chunk_eof: bool| {
                last_scanned = last_frame;
                eof = chunk_eof;
                points_count += chunk_points.len();
                for p in chunk_points {
                    if let Some(last_run) = runs_list.last_mut() {
                        if p.0 - last_run[last_run.len() - 1].0 <= max_gap {
                            last_run.push(p);
                            continue;
                        }
                    }
                    runs_list.push(vec![p]);
                    windows_by_run.push(None);
                    windows_len_by_run.push(0);
                }
                for ri in 0..runs_list.len() {
                    let is_last = ri == runs_list.len() - 1;
                    let run = &runs_list[ri];
                    let run_ended = !is_last || eof || (last_scanned - run[run.len() - 1].0 > max_gap);
                    let wins = if windows_by_run[ri].is_none() || windows_len_by_run[ri] != run.len() {
                        let w = flight_windows(run, fps, work_w, work_h);
                        windows_by_run[ri] = Some(w.clone());
                        windows_len_by_run[ri] = run.len();
                        w
                    } else {
                        windows_by_run[ri].clone().unwrap()
                    };
                    for (a, b) in wins {
                        if !(run_ended || b < run.len() - 1 || (b - a) >= 45) {
                            continue;
                        }
                        let key = (run[a].0, run[b].0);
                        if cache.contains_key(&key) {
                            continue;
                        }
                        let cand = evaluate_window(run, a, b, fps, &mut cam, dt_mid, dt_max).or_else(|| {
                            crate::diag::bump("ev:cam2_tried");
                            let c2 = cam2.as_mut()?;
                            evaluate_window(run, a, b, fps, c2, dt_mid, dt_max).map(|mut c| {
                                c["_hoop"] = json!(2);
                                c
                            })
                        });
                        if let Some(mut c) = cand {
                            c["_order"] = json!(window_order);
                            cached_candidates.push(c.clone());
                            cache.insert(key, Some(c));
                        } else {
                            cache.insert(key, None);
                        }
                        window_order += 1;
                    }
                }
                let chunk_frac = if eof { 1.0 } else { (k + 1) as f64 / num_chunks as f64 };
                let scan_frac = scan_base + scan_span * chunk_frac;
                let mut kept = dedupe_candidates(&cached_candidates, fps);
                if kept.is_empty() && config.get("fallback2d").and_then(|v| v.as_bool()).unwrap_or(false) {
                    kept = detect_shots_2d(&runs_list, fps, &mut cam, &rim_cfg, rim_r, work_w, work_h, 1);
                    if let (Some(c2), Some(r2)) = (cam2.as_mut(), rim2_cfg.as_ref()) {
                        kept.extend(detect_shots_2d(&runs_list, fps, c2, r2, rim2_r, work_w, work_h, 2));
                        kept = dedupe_candidates(&kept, fps);
                    }
                }
                let mut events = build_events(&kept, fps, q_seconds, quarters, &attacking, switch_half, duration0, work_h, q_bounds.as_deref());
                let (score, qs) = score_events(&mut events, q_seconds, quarters);
                let partial = build_dataset(
                    config,
                    &match_date,
                    &competition,
                    &venue,
                    q_seconds,
                    quarters,
                    &teams,
                    &attacking,
                    switch_half,
                    &events,
                    &score,
                    &qs,
                    fps,
                    orig_w,
                    orig_h,
                    orig_frames,
                    duration0,
                    work_w,
                    work_h,
                    downscaled,
                    &detector_name,
                    &rim_cfg,
                    rim_r,
                    &paint,
                    true,
                    global_progress("scan", scan_frac),
                    Some(camera_meta.clone()),
                    None,
                );
                let _ = atomic_write_json(&out_dir.join("match.json"), &partial);
                if let Some(cb) = on_partial.as_deref_mut() {
                    cb(&partial);
                }
                let shots = partial["meta"]["shots"].as_i64().unwrap_or(0);
                reporter.call("scan", scan_frac, &format!("Tramo {}/{} · {} tiros", k + 1, num_chunks, shots));
            };
            let mut scan_progress = |k: usize, frac: f64| {
                reporter.call(
                    "scan",
                    scan_base + scan_span * (k as f64 + clamp(frac, 0.0, 1.0)) / num_chunks as f64,
                    &format!("Tramo {}/{}", k + 1, num_chunks),
                );
            };
            scan_chunks(
                &work_path,
                stride,
                scan_w,
                scan_h,
                work_w,
                work_h,
                hwaccel,
                &mut detector,
                fps,
                chunk_frames,
                num_chunks,
                orig_frames,
                Some(&mut scan_progress),
                frame_map.as_ref(),
                ref_tracker.as_mut(),
                Some(&mut raw_details),
                &mut on_chunk,
            )?;
        }

        let mut details_sink: Vec<(i64, Vec<PersonObs>)> = Vec::new();
        for (fi, persons) in raw_details {
            let mut out = Vec::new();
            for p in persons {
                let (cx_, cz_) = cam.court_at(p.x, p.y, 0.0);
                if !(cx_.is_finite() && cz_.is_finite()) {
                    continue;
                }
                if cx_.abs() > 10.5 || cz_ < -3.0 || cz_ > 17.0 {
                    continue;
                }
                out.push(PersonObs { x: cx_, z: cz_, hue: p.hue, conf: p.conf });
            }
            if !out.is_empty() {
                details_sink.push((fi, out));
            }
        }

        if orig_frames <= 0 {
            orig_frames = (last_scanned + 1).max(0);
            let duration = if fps > 0.0 { orig_frames as f64 / fps } else { 0.0 };
            if q_seconds_cfg <= 0.0 {
                q_seconds = ((duration.max(1.0)) / quarters as f64).ceil().max(1.0);
            }
        }
        let duration = if orig_frames > 0 { orig_frames as f64 / fps } else { duration0 };
        reporter.call("scan", 1.0, &format!("{points_count} detecciones de balón"));
        reporter.call("flights", 0.0, "Segmentando vuelos");

        let mut final_windows: Vec<(i64, usize, usize, usize)> = Vec::new();
        let mut order = 0i64;
        for (ri, run) in runs_list.iter().enumerate() {
            for (a, b) in flight_windows(run, fps, work_w, work_h) {
                final_windows.push((order, ri, a, b));
                order += 1;
            }
        }
        let mut final_candidates: Vec<Value> = Vec::new();
        for (i, (order_i, ri, a, b)) in final_windows.iter().enumerate() {
            let run = &runs_list[*ri];
            let key = (run[*a].0, run[*b].0);
            let cand = if let Some(c) = cache.get(&key) {
                c.clone()
            } else {
                let c = evaluate_window(run, *a, *b, fps, &mut cam, dt_mid, dt_max).or_else(|| {
                    crate::diag::bump("ev:cam2_tried");
                    let c2 = cam2.as_mut()?;
                    evaluate_window(run, *a, *b, fps, c2, dt_mid, dt_max).map(|mut c| {
                        c["_hoop"] = json!(2);
                        c
                    })
                });
                cache.insert(key, c.clone());
                reporter.call("flights", (i + 1) as f64 / final_windows.len() as f64, "Evaluando vuelos");
                c
            };
            if let Some(mut c) = cand {
                c["_order"] = json!(order_i);
                final_candidates.push(c);
            }
        }
        reporter.call("flights", 1.0, &format!("{} vuelos hacia el aro", final_candidates.len()));
        reporter.call("shots", 0.0, "Clasificando tiros");
        let mut kept = dedupe_candidates(&final_candidates, fps);
        if config.get("fallback2d").and_then(|v| v.as_bool()).unwrap_or(false) {
            // Merge 2D fallback candidates even when 3D accepted some: the
            // 3D path rejects real shots the 2D opening test still catches.
            let n_3d = kept.len();
            let mut merged = kept;
            merged.extend(detect_shots_2d(&runs_list, fps, &mut cam, &rim_cfg, rim_r, work_w, work_h, 1));
            if let (Some(c2), Some(r2)) = (cam2.as_mut(), rim2_cfg.as_ref()) {
                merged.extend(detect_shots_2d(&runs_list, fps, c2, r2, rim2_r, work_w, work_h, 2));
            }
            kept = dedupe_candidates(&merged, fps);
            crate::diag::bump_n("f2d:merged_extra", kept.len().saturating_sub(n_3d));
        }
        let mut events = build_events(&kept, fps, q_seconds, quarters, &attacking, switch_half, duration, work_h, q_bounds.as_deref());
        reporter.call("shots", 1.0, &format!("{} tiros detectados", events.len()));

        let mut actions: Vec<Value> = Vec::new();
        let include_ball_actions = config
            .get("ballOnlyActions")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if tracking || !details_sink.is_empty() || include_ball_actions {
            reporter.call("metrics", 0.0, "Detectando acciones");
            let all_points: Vec<Point3> = runs_list.iter().flatten().copied().collect();
            actions = detect_actions(
                &all_points,
                &details_sink,
                &mut cam,
                &events,
                fps,
                stride,
                q_seconds,
                quarters,
                &attacking,
                switch_half,
                duration,
            );
            events.extend(actions.iter().cloned());
            reporter.call("metrics", 0.5, &format!("{} acciones detectadas", actions.len()));
        }
        reporter.call("metrics", 0.0, "Calculando marcador y cuartos");
        let (score, qs) = score_events(&mut events, q_seconds, quarters);
        reporter.call("metrics", 1.0, "Métricas listas");
        reporter.call("write", 0.0, "Escribiendo match.json");
        let final_ds = build_dataset(
            config,
            &match_date,
            &competition,
            &venue,
            q_seconds,
            quarters,
            &teams,
            &attacking,
            switch_half,
            &events,
            &score,
            &qs,
            fps,
            orig_w,
            orig_h,
            orig_frames,
            duration,
            work_w,
            work_h,
            downscaled,
            &detector_name,
            &rim_cfg,
            rim_r,
            &paint,
            false,
            100.0,
            Some(camera_meta),
            Some(&actions),
        );
        atomic_write_json(&out_dir.join("match.json"), &final_ds)?;
        reporter.call("write", 1.0, "match.json listo");
        crate::diag::dump("filters");
        Ok(final_ds)
    })();

    if work_file.exists() {
        let _ = std::fs::remove_file(&work_file);
    }
    result
}
