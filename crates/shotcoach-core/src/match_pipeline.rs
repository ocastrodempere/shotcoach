//! Match mode: fixed-camera (or PTZ-tracked) match video -> match analytics
//! dataset (`shotcoach.match.v1`).

use crate::actions::{detect_actions, PersonObs};
use crate::camera_track::{invert_h, track_camera};
use crate::detect::{
    resolve_model_path, BallNetDetector, Detections, DfineDetector, YoloBallDetector,
};
use crate::img::{
    apply_h, connected_components, map_points, mat3_inv, mat3_mul, min_enclosing_circle,
    morph_open, perspective_transform, solve_linear, warm_mask_fast, Frame, Mat3,
};
use crate::pipeline::Point3;
use crate::video::{has_cuda, probe, transcode_scale, VideoSampler};
use anyhow::{anyhow, Result};
use chrono::Local;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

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

/// Reorder clicked paint corners to [baseline, baseline, free-throw,
/// free-throw] (the correspondence `Camera::new` assumes), however the user
/// clicked them. The baseline edge is the hull edge closest to the rim
/// point; the remaining corners keep hull adjacency so each free-throw
/// corner pairs with the baseline corner on its own side. A global mirror
/// (left/right) may remain: paint+rim geometry is symmetric under it.
fn order_paint_corners(paint: &[(f64, f64)], rim: Option<&RimCfg>) -> [(f64, f64); 4] {
    let pts: [(f64, f64); 4] = [paint[0], paint[1], paint[2], paint[3]];
    let Some(rim) = rim else { return pts };
    let (cx, cy) = (
        pts.iter().map(|p| p.0).sum::<f64>() / 4.0,
        pts.iter().map(|p| p.1).sum::<f64>() / 4.0,
    );
    let mut hull = pts;
    hull.sort_by(|a, b| {
        (a.1 - cy)
            .atan2(a.0 - cx)
            .partial_cmp(&(b.1 - cy).atan2(b.0 - cx))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let seg_dist = |a: (f64, f64), b: (f64, f64)| -> f64 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 <= f64::EPSILON {
            0.0
        } else {
            (((rim.u - a.0) * dx + (rim.v - a.1) * dy) / len2).clamp(0.0, 1.0)
        };
        ((rim.u - (a.0 + t * dx)).powi(2) + (rim.v - (a.1 + t * dy)).powi(2)).sqrt()
    };
    let mut base = 0usize;
    let mut best = f64::INFINITY;
    for i in 0..4 {
        let d = seg_dist(hull[i], hull[(i + 1) % 4]);
        if d < best {
            best = d;
            base = i;
        }
    }
    [
        hull[base],
        hull[(base + 1) % 4],
        hull[(base + 3) % 4],
        hull[(base + 2) % 4],
    ]
}

impl Camera {
    pub fn new(
        paint: &[(f64, f64)],
        width: usize,
        height: usize,
        rim: Option<&RimCfg>,
    ) -> Result<Camera> {
        if paint.len() != 4 {
            return Err(anyhow!(
                "Calibración de pintura degenerada: marca las 4 esquinas de la pintura"
            ));
        }
        let w = width as f64;
        let h = height as f64;
        let ordered = order_paint_corners(paint, rim);
        let src: [(f64, f64); 4] = [
            (ordered[0].0 * w, ordered[0].1 * h),
            (ordered[1].0 * w, ordered[1].1 * h),
            (ordered[2].0 * w, ordered[2].1 * h),
            (ordered[3].0 * w, ordered[3].1 * h),
        ];
        let dst: [(f64, f64); 4] = [
            (-PAINT_HALF, 0.0),
            (PAINT_HALF, 0.0),
            (-PAINT_HALF, PAINT_LEN),
            (PAINT_HALF, PAINT_LEN),
        ];
        let hmat = perspective_transform(&src, &dst).ok_or_else(|| {
            anyhow!("Calibración de pintura degenerada: marca las 4 esquinas de la pintura")
        })?;
        if hmat.iter().flatten().any(|v| !v.is_finite()) {
            return Err(anyhow!(
                "Calibración de pintura degenerada: marca las 4 esquinas de la pintura"
            ));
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
            let kinv = mat3_inv(&k).unwrap_or([
                [1.0 / focal, 0.0, -cx / focal],
                [0.0, 1.0 / focal, -cy / focal],
                [0.0, 0.0, 1.0],
            ]);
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
                    p[row][col] =
                        k[row][0] * rt[0][col] + k[row][1] * rt[1][col] + k[row][2] * rt[2][col];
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
        Ok(Camera {
            width,
            height,
            p3,
            h: hmat,
            focal: f,
            h_cache: HashMap::new(),
        })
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
        return if z <= PAINT_LEN {
            "paint_center"
        } else {
            "mid_center"
        };
    }
    if z - HOOP_Z <= x.abs() {
        return if x < 0.0 { "wing_l_top" } else { "wing_r_top" };
    }
    if x < 0.0 {
        "wing_l_mid"
    } else {
        "wing_r_mid"
    }
}

pub fn shot_type_for(zone: &str) -> &'static str {
    if zone == "ft" {
        return "FT";
    }
    if matches!(
        zone,
        "corner_l" | "corner_r" | "three_l" | "three_c" | "three_r"
    ) {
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
        let base = if zone == "corner_l" || zone == "corner_r" {
            0.37
        } else {
            0.36
        };
        return round_n(
            clamp(
                base - 0.025 * (distance_m - THREE_RADIUS).max(0.0),
                0.22,
                0.40,
            ),
            3,
        );
    }
    round_n(
        clamp(0.58 - 0.035 * (distance_m - 1.5).max(0.0), 0.30, 0.60),
        3,
    )
}

pub fn court_uv(x: f64, z: f64) -> (f64, f64) {
    (
        round_n((x + COURT_HALF_WIDTH) / (2.0 * COURT_HALF_WIDTH), 4),
        round_n(z / COURT_LENGTH, 4),
    )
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
    let mask = warm_mask_fast(
        frame,
        ORANGE_LO[0],
        ORANGE_HI[0],
        ORANGE_LO[1],
        ORANGE_LO[2],
    );
    morph_open(&mask, frame.width, frame.height, 3)
}

fn candidates_from_mask(
    mask: &[u8],
    w: usize,
    h: usize,
    enhanced: bool,
) -> Vec<(f64, f64, f64, f64)> {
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
        HsvTracker {
            width,
            last: None,
            vx: 0.0,
            vy: 0.0,
            bg: None,
            roi: None,
            exclude: None,
            missing: 0,
            enhanced: false,
            last_strength: 0.0,
        }
    }

    pub fn with_roi(width: usize, roi: Option<[f64; 4]>) -> Self {
        HsvTracker {
            width,
            last: None,
            vx: 0.0,
            vy: 0.0,
            bg: None,
            roi,
            exclude: None,
            missing: 0,
            enhanced: roi.is_some(),
            last_strength: 0.0,
        }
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

    pub fn select(
        &mut self,
        cands: &[(f64, f64, f64, f64)],
        frame_idx: i64,
        fps: f64,
    ) -> Option<(f64, f64)> {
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
                .max_by(|a, b| {
                    (a.2 * a.3)
                        .partial_cmp(&(b.2 * b.3))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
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
            .max_by(|a, b| {
                (a.2 * a.3)
                    .partial_cmp(&(b.2 * b.3))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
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
        RefTracker {
            width,
            last: None,
            vx: 0.0,
            vy: 0.0,
        }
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

    pub fn update(
        &mut self,
        frame_idx: i64,
        cands: &[(f64, f64, f64)],
        fps: f64,
    ) -> Option<(f64, f64)> {
        if cands.is_empty() {
            return None;
        }
        if let Some((lf, lx, ly)) = self.last {
            let gap = (frame_idx - lf) as f64 / fps;
            if gap > 0.0 && gap <= 0.7 {
                let px = lx + self.vx * gap;
                let py = ly + self.vy * gap;
                let gate = (0.055 * self.width as f64).max(26.0)
                    + (self.vx * self.vx + self.vy * self.vy).sqrt() * gap * 0.75;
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

/// Orange ellipse candidates (rim rings) in a frame, as (cx, cy, width)
/// in frame pixels. The ball is orange too but roughly circular, and the
/// backboard square is a hollow outline: both are filtered by shape. This
/// gives the live rim position without trusting the long-range homography
/// chain or the D-FINE rim class (which fires on the wall hoop as well).
pub fn rim_candidates(frame: &Frame) -> Vec<(f64, f64, f64)> {
    let (w, h) = (frame.width, frame.height);
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let mut mask = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = frame.pixel(x, y);
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            if r > 150 && (55..175).contains(&g) && b < 120 && r > g + 35 {
                mask[y * w + x] = 255;
            }
        }
    }
    let min_w = (0.016 * w as f64).max(6.0);
    let max_w = 0.12 * w as f64;
    let min_h = (0.006 * h as f64).max(3.0);
    let max_h = 0.10 * h as f64;
    let mut out = Vec::new();
    for c in connected_components(&mask, w, h) {
        if c.area < 12 {
            continue;
        }
        let cw = (c.max_x - c.min_x + 1) as f64;
        let ch = (c.max_y - c.min_y + 1) as f64;
        if cw < min_w || cw > max_w || ch < min_h || ch > max_h {
            continue;
        }
        let ratio = cw / ch.max(1.0);
        if !(1.3..=7.0).contains(&ratio) {
            continue;
        }
        let fill = c.area as f64 / (cw * ch);
        if fill < 0.35 {
            continue;
        }
        out.push((c.sum_x / c.area as f64, c.sum_y / c.area as f64, cw));
    }
    out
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
        /// (model path, confidence) of the scene detector, used by
        /// `scan_chunks` to spawn parallel scene workers.
        scene_model: Option<(PathBuf, f32)>,
        /// Run the scene (D-FINE) detector only every N source frames;
        /// person tracks and rim boxes tolerate the lower cadence, and
        /// D-FINE dominates the scan cost on CPU.
        scene_every: i64,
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
            Detector::Yolo(y) => y
                .detect(frame)
                .map(|(x, y)| DetectOut::Point(x as f64, y as f64)),
            Detector::Hsv(t) => t.call(frame, idx, fps).map(|(x, y)| DetectOut::Point(x, y)),
            Detector::Ballnet {
                ball,
                scene,
                scene_model: _,
                scene_every,
            } => {
                let run_scene = scene.is_some() && idx % (*scene_every).max(1) == 0;
                let det = if run_scene {
                    let (scene_res, ball_res) = rayon::join(
                        || scene.as_mut().unwrap().detect(frame, None),
                        || ball.detect(frame, None),
                    );
                    let mut out = scene_res;
                    out.balls = ball_res.balls;
                    out
                } else {
                    ball.detect(frame, None)
                };
                Some(DetectOut::Dict(det))
            }
        }
    }
}

pub fn make_detector(
    config: &Value,
    width: usize,
    _prefer_dfine: bool,
) -> Result<(Detector, String)> {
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
    let dconf = config
        .get("dfineConf")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.25) as f32;
    let scene_every = config
        .get("stride")
        .and_then(|v| v.as_i64())
        .unwrap_or(3)
        .max(1)
        * 6;
    let load_scene = || -> (Option<DfineDetector>, Option<(PathBuf, f32)>) {
        let Some(path) = model_for("dfineModelPath", "dfine-s-ball-fp16.onnx") else {
            return (None, None);
        };
        if !path.exists() {
            return (None, None);
        }
        match DfineDetector::new(&path, dconf) {
            Ok(det) => (Some(det), Some((path, dconf))),
            Err(_) => (None, None),
        }
    };
    let load_ballnet = |path: &Path| -> Result<BallNetDetector> {
        let conf = config
            .get("ballnetConf")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.25) as f32;
        let imgsz = config
            .get("ballnetImgsz")
            .and_then(|v| v.as_u64())
            .unwrap_or(960) as usize;
        BallNetDetector::new(path, conf, imgsz)
    };

    if choice == "ballnet" || choice == "ptz" {
        let Some(path) = model_for("ballnetModelPath", "ballnet-ptz.onnx") else {
            return Err(anyhow!(
                "FileNotFoundError: modelo BallNet PTZ no encontrado"
            ));
        };
        if !path.exists() {
            return Err(anyhow!("FileNotFoundError: {}", path.display()));
        }
        let ball = load_ballnet(&path)?;
        let (scene, scene_model) = load_scene();
        return Ok((
            Detector::Ballnet {
                ball,
                scene,
                scene_model,
                scene_every,
            },
            "ballnet".to_string(),
        ));
    }
    if choice == "auto" {
        // Bundled profile: BallNet PTZ first (trained for our cameras), then
        // D-FINE, then YOLO, and finally the HSV fallback.
        if let Some(path) = model_for("ballnetModelPath", "ballnet-ptz.onnx") {
            if path.exists() {
                if let Ok(ball) = load_ballnet(&path) {
                    let (scene, scene_model) = load_scene();
                    return Ok((
                        Detector::Ballnet {
                            ball,
                            scene,
                            scene_model,
                            scene_every,
                        },
                        "ballnet".to_string(),
                    ));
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
        || config
            .get("fallback2d")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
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

/// Persistent D-FINE scene workers used by `scan_chunks`: while the calling
/// thread runs BallNet on the GPU for a batch, workers detect the batch's
/// scene frames on CPU in parallel (one ORT session per worker). Results are
/// identical to the sequential `Detector::call` path: scene detections only
/// depend on their own frame, and assembly happens in batch order.
/// `SHOTCOACH_SCENE_WORKERS=0` disables the pool.
struct ScenePool {
    job_tx: Option<mpsc::SyncSender<(usize, Frame)>>,
    res_rx: mpsc::Receiver<(usize, Detections)>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl ScenePool {
    fn spawn(model_path: &Path, conf: f32, n: usize) -> Option<ScenePool> {
        let (job_tx, job_rx) = mpsc::sync_channel::<(usize, Frame)>(64);
        let (res_tx, res_rx) = mpsc::channel::<(usize, Detections)>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let mut workers = Vec::new();
        for _ in 0..n {
            // 1 intra thread per worker: measured best scene throughput
            // with 8 workers (more threads per session just contend).
            let mut det = DfineDetector::new_with_intra(model_path, conf, 1).ok()?;
            let job_rx = Arc::clone(&job_rx);
            let res_tx = res_tx.clone();
            workers.push(std::thread::spawn(move || loop {
                let job = {
                    let guard = job_rx.lock().unwrap();
                    guard.recv()
                };
                match job {
                    Ok((pos, frame)) => {
                        let det_res = det.detect(&frame, None);
                        if res_tx.send((pos, det_res)).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }));
        }
        drop(res_tx);
        Some(ScenePool {
            job_tx: Some(job_tx),
            res_rx,
            workers,
        })
    }

    fn finish(mut self) {
        self.job_tx.take();
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}

/// Detect one decoded batch. With a scene pool, D-FINE scene frames are
/// submitted to workers first, BallNet runs on the calling thread (GPU)
/// while they work, and results are assembled in batch order — identical
/// detections to sequential `Detector::call`, just overlapped.
fn detect_batch(
    detector: &mut Detector,
    batch: &[(i64, Frame)],
    fps: f64,
    pool: Option<&ScenePool>,
) -> Vec<Option<DetectOut>> {
    if let Some(pool) = pool {
        if let Detector::Ballnet {
            ball,
            scene_model: Some(_),
            scene_every,
            ..
        } = detector
        {
            let every = (*scene_every).max(1);
            let mut expected = 0usize;
            if let Some(tx) = pool.job_tx.as_ref() {
                for (pos, (idx, frame)) in batch.iter().enumerate() {
                    if idx % every == 0 && tx.send((pos, frame.clone())).is_ok() {
                        expected += 1;
                    }
                }
            }
            let frames: Vec<&Frame> = batch.iter().map(|(_, f)| f).collect();
            let ball_results: Vec<Detections> = ball.detect_batch(&frames, None);
            let mut scene: HashMap<usize, Detections> = HashMap::new();
            for _ in 0..expected {
                match pool.res_rx.recv() {
                    Ok((pos, det)) => {
                        scene.insert(pos, det);
                    }
                    Err(_) => break,
                }
            }
            return ball_results
                .into_iter()
                .enumerate()
                .map(|(pos, ball_det)| {
                    let mut out = scene.remove(&pos).unwrap_or_default();
                    out.balls = ball_det.balls;
                    Some(DetectOut::Dict(out))
                })
                .collect();
        }
    }
    if let Detector::Ballnet {
        ball, scene: None, ..
    } = detector
    {
        let frames: Vec<&Frame> = batch.iter().map(|(_, f)| f).collect();
        return ball
            .detect_batch(&frames, None)
            .into_iter()
            .map(|d| Some(DetectOut::Dict(d)))
            .collect();
    }
    batch
        .iter()
        .map(|(idx, f)| detector.call(f, *idx, fps))
        .collect()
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
    mut live_sink: Option<&mut Vec<Point3>>,
    mut rim_sink: Option<&mut Vec<(i64, Vec<(f64, f64, f64)>)>>,
    mut on_chunk: impl FnMut(usize, Vec<Point3>, i64, bool),
) -> Result<()> {
    let mut decode_t = std::time::Duration::ZERO;
    let mut detect_t = std::time::Duration::ZERO;
    let mut post_t = std::time::Duration::ZERO;
    let mut sampled_frames: usize = 0;
    let mut sampler = VideoSampler::open(input_path, stride, scan_w, scan_h, hwaccel)?;
    let tracking = frame_map.is_some();
    let scale = work_w as f64 / scan_w as f64;
    let mut next_idx: i64 = 0;
    let mut eof = false;
    // Parallel D-FINE scene workers (BallNet stays sequential on the GPU).
    // SHOTCOACH_SCENE_WORKERS=0 disables; default 8 workers.
    let scene_pool = match detector {
        Detector::Ballnet {
            scene_model: Some((path, conf)),
            ..
        } => {
            let n: usize = std::env::var("SHOTCOACH_SCENE_WORKERS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8);
            if n == 0 {
                None
            } else {
                ScenePool::spawn(path, *conf, n)
            }
        }
        _ => None,
    };
    let batch_size = if scene_pool.is_some() { 32 } else { 16 };
    let mut rim_active_until: i64 = -1;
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
            let t_dec = std::time::Instant::now();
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
            decode_t += t_dec.elapsed();
            if batch.is_empty() {
                break;
            }
            sampled_frames += batch.len();
            let t_det = std::time::Instant::now();
            let hits: Vec<Option<DetectOut>> =
                detect_batch(detector, &batch, fps, scene_pool.as_ref());
            detect_t += t_det.elapsed();
            let t_post = std::time::Instant::now();
            for ((idx, small), hit) in batch.iter().zip(hits.into_iter()) {
                let Some(hit) = hit else { continue };
                if tracking {
                    let Some(hinv) = frame_map.and_then(|m| m.get(idx)) else {
                        continue;
                    };
                    match hit {
                        DetectOut::Dict(det) => {
                            let mut cands: Vec<(f64, f64, f64)> = Vec::new();
                            for &(bx, by, bc, _bw, _bh) in &det.balls {
                                let (rx, ry) = apply_h(hinv, bx as f64 * scale, by as f64 * scale);
                                if rx.is_finite() && ry.is_finite() {
                                    cands.push((rx, ry, bc as f64));
                                }
                            }
                            if let Some(sink) = live_sink.as_deref_mut() {
                                if let Some(b) = det.balls.iter().max_by(|a, b| {
                                    a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)
                                }) {
                                    sink.push((*idx, b.0 as f64 * scale, b.1 as f64 * scale));
                                }
                            }
                            if let Some(rsink) = rim_sink.as_deref_mut() {
                                if !det.balls.is_empty() {
                                    rim_active_until = *idx + fps as i64;
                                }
                                if *idx <= rim_active_until {
                                    let mut cands: Vec<(f64, f64, f64)> = rim_candidates(small)
                                        .into_iter()
                                        .map(|(x, y, w)| (x * scale, y * scale, w * scale))
                                        .collect();
                                    // D-FINE rim class: the colour ring merges
                                    // with the ball at the crossing moment and
                                    // only fragments standalone, so also take
                                    // the trained detector's rim boxes.
                                    for &(rx, ry, rs, rw, _rh) in &det.rims {
                                        if rs >= 0.3 && rw > 4.0 {
                                            cands.push((
                                                rx as f64 * scale,
                                                ry as f64 * scale,
                                                rw as f64 * scale,
                                            ));
                                        }
                                    }
                                    if !cands.is_empty() {
                                        rsink.push((*idx, cands));
                                    }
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
                                        hue: torso_hue(
                                            small, x1 as f64, y1 as f64, x2 as f64, y2 as f64,
                                        ),
                                        conf: pc as f64,
                                    });
                                }
                                if !persons.is_empty() {
                                    sink.push((*idx, persons));
                                }
                            }
                        }
                        DetectOut::Point(x, y) => {
                            if let Some(sink) = live_sink.as_deref_mut() {
                                sink.push((*idx, x * scale, y * scale));
                            }
                            if let Some(rsink) = rim_sink.as_deref_mut() {
                                rim_active_until = *idx + fps as i64;
                                let cands: Vec<(f64, f64, f64)> = rim_candidates(small)
                                    .iter()
                                    .map(|(cx, cy, cw)| (cx * scale, cy * scale, cw * scale))
                                    .collect();
                                if !cands.is_empty() {
                                    rsink.push((*idx, cands));
                                }
                            }
                            let (rx, ry) = apply_h(hinv, x * scale, y * scale);
                            if rx.is_finite() && ry.is_finite() {
                                chunk_points.push((*idx, rx, ry));
                            }
                        }
                    }
                } else {
                    match hit {
                        DetectOut::Dict(det) => {
                            if let Some(best) = det.balls.iter().max_by(|a, b| {
                                a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)
                            }) {
                                chunk_points.push((
                                    *idx,
                                    best.0 as f64 * scale,
                                    best.1 as f64 * scale,
                                ));
                                if let Some(sink) = live_sink.as_deref_mut() {
                                    sink.push((*idx, best.0 as f64 * scale, best.1 as f64 * scale));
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
                                    persons.push(RawPersonObs {
                                        x: fx,
                                        y: fy,
                                        hue: torso_hue(
                                            small, x1 as f64, y1 as f64, x2 as f64, y2 as f64,
                                        ),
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
                            if let Some(sink) = live_sink.as_deref_mut() {
                                sink.push((*idx, x * scale, y * scale));
                            }
                        }
                    }
                }
            }
            post_t += t_post.elapsed();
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
    if let Some(pool) = scene_pool {
        pool.finish();
    }
    crate::diag::log(format_args!(
        "[perf] scan_chunks sampled={} decode={:.1}s detect={:.1}s post={:.1}s",
        sampled_frames,
        decode_t.as_secs_f64(),
        detect_t.as_secs_f64(),
        post_t.as_secs_f64()
    ));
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

pub fn flight_windows(
    run: &[Point3],
    fps: f64,
    _width: usize,
    height: usize,
) -> Vec<(usize, usize)> {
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
    apexes.sort_by(|&a, &b| {
        ys[a]
            .partial_cmp(&ys[b])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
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
                    crate::diag::log(format_args!(
                        "win rms_fail tapex={:.2}",
                        run[apex].0 as f64 / fps
                    ));
                } else {
                    crate::diag::bump("win:apex_fit_none");
                    crate::diag::log(format_args!(
                        "win fit_none t={:.2}",
                        run[apex].0 as f64 / fps
                    ));
                }
                continue;
            }
        };
        loop {
            let mut grew = false;
            // Cap window span in time too: a 5s+ window swallows the next
            // flight (rebound/putback) and poisons dedupe downstream.
            let span_ok = (run[b].0 - run[a].0) < (2.6 * fps) as i64;
            if a > 0 && (b - a) < 45 && span_ok {
                if let Some(f2) = fit_window(run, a - 1, b, fps) {
                    if f2.rms <= rms_limit {
                        a -= 1;
                        fit = f2;
                        grew = true;
                    }
                }
            }
            if b < n - 1 && (b - a) < 45 && span_ok {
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
            crate::diag::log(format_args!(
                "win too_short t={:.2} len={}",
                run[a].0 as f64 / fps,
                b - a + 1
            ));
            continue;
        }
        let rise = fit.y0 - fit.y_apex;
        crate::diag::sample("win:rise", rise);
        if rise < (5.0f64).max(0.012 * height as f64) {
            crate::diag::bump("win:rise_too_small");
            crate::diag::log(format_args!(
                "win rise_small t={:.2} rise={:.1}",
                run[a].0 as f64 / fps,
                rise
            ));
            continue;
        }
        crate::diag::bump("win:accepted");
        crate::diag::log(format_args!(
            "win ok t={:.2}..{:.2} rise={:.1} rms={:.2}",
            run[a].0 as f64 / fps,
            run[b].0 as f64 / fps,
            rise,
            fit.rms
        ));
        windows.push((a, b));
        for u in used.iter_mut().take(b + 1).skip(a) {
            *u = true;
        }
    }
    windows
}

fn project_residuals(
    sol: &[f64; 7],
    t: &[f64],
    xs: &[f64],
    ys: &[f64],
    p: &[[f64; 4]; 3],
) -> Vec<f64> {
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
    let (xr, yr, zr, _vx, vy, _vz, dt_rel) =
        (sol[0], sol[1], sol[2], sol[3], sol[4], sol[5], sol[6]);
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

fn huber_cost(
    sol: &[f64; 7],
    t: &[f64],
    xs: &[f64],
    ys: &[f64],
    p: &[[f64; 4]; 3],
    dt_mid: f64,
    dt_max: f64,
) -> f64 {
    let r = project_residuals(sol, t, xs, ys, p);
    let mut sum = 0.0;
    for v in &r {
        let a = v.abs();
        sum += if a <= HUBER_PX {
            0.5 * v * v
        } else {
            HUBER_PX * (a - 0.5 * HUBER_PX)
        };
    }
    let pr = prior_residuals(sol, dt_mid, dt_max);
    sum + 0.5 * pr.iter().map(|v| v * v).sum::<f64>()
}

#[allow(clippy::too_many_arguments)]
fn lm_fit(
    t: &[f64],
    xs: &[f64],
    ys: &[f64],
    init: [f64; 7],
    p: &[[f64; 4]; 3],
    dt_mid: f64,
    dt_max: f64,
    iters: usize,
) -> ([f64; 7], f64) {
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
                if a <= HUBER_PX {
                    1.0
                } else {
                    HUBER_PX / a.max(1e-9)
                }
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
        if along > 0.0 {
            "long"
        } else {
            "short"
        }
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
            crate::diag::log(format_args!(
                "ev reconstruct_fail t={:.2}",
                run[a].0 as f64 / fps
            ));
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
        crate::diag::log(format_args!(
            "ev rel_height t={:.2} y0={:.2}",
            run[a].0 as f64 / fps,
            y0
        ));
        crate::diag::sample("bad_y0", y0);
        return None;
    }
    if !(2.6..=8.5).contains(&apex) {
        crate::diag::bump("ev:apex_height");
        crate::diag::log(format_args!(
            "ev apex_height t={:.2} apex={:.2} y0={:.2}",
            run[a].0 as f64 / fps,
            apex,
            y0
        ));
        crate::diag::sample("bad_apex", apex);
        return None;
    }
    if x0.abs() > 8.5 || z0 < -1.5 || z0 > 15.0 {
        crate::diag::bump("ev:release_off_court");
        crate::diag::log(format_args!(
            "ev off_court t={:.2} x0={:.2} z0={:.2}",
            run[a].0 as f64 / fps,
            x0,
            z0
        ));
        crate::diag::sample("off_x0", x0);
        crate::diag::sample("off_z0", z0);
        return None;
    }
    if !(0.4..=11.5).contains(&dist) {
        crate::diag::bump("ev:distance");
        crate::diag::log(format_args!(
            "ev distance t={:.2} dist={:.2}",
            run[a].0 as f64 / fps,
            dist
        ));
        crate::diag::sample("bad_dist", dist);
        return None;
    }
    let disc = vy * vy - 2.0 * G * (RIM_HEIGHT - y0);
    if disc < 0.0 {
        crate::diag::bump("ev:rim_unreachable");
        crate::diag::log(format_args!(
            "ev rim_unreach t={:.2} vy={:.2} y0={:.2}",
            run[a].0 as f64 / fps,
            vy,
            y0
        ));
        return None;
    }
    let t_rim = (vy + disc.sqrt()) / G;
    if !(0.25..=4.0).contains(&t_rim) {
        crate::diag::bump("ev:rim_time");
        crate::diag::log(format_args!(
            "ev rim_time t={:.2} t_rim={:.2}",
            run[a].0 as f64 / fps,
            t_rim
        ));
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
        crate::diag::log(format_args!(
            "ev rms t={:.2} rms={:.2}",
            run[a].0 as f64 / fps,
            rms
        ));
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
        crate::diag::log(format_args!(
            "ev rim_dist t={:.2} d_rim={:.2} apex={:.2}",
            run[a].0 as f64 / fps,
            d_rim,
            apex
        ));
        return None;
    };
    crate::diag::bump("ev:accepted");
    crate::diag::log(format_args!(
        "ev OK t={:.2} outcome={} d_rim={:.2} rms={:.2}",
        run[a].0 as f64 / fps,
        outcome,
        d_rim,
        rms
    ));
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
        "_releasePxRef": [run[a].1, run[a].2],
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
                crate::diag::log(format_args!("f2d not_opening tap={:.2}", t_ap));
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
                crate::diag::log(format_args!(
                    "f2d rim_time tap={:.2} trim={:.2}",
                    t_ap, t_rim
                ));
                continue;
            }
            if t_ap - last_t < 1.5 {
                crate::diag::bump("f2d:too_close");
                crate::diag::log(format_args!("f2d too_close tap={:.2}", t_ap));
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
                crate::diag::log(format_args!(
                    "f2d rim_offset tap={:.2} dxr={:.2}",
                    t_ap,
                    dx.abs() / r
                ));
                continue;
            };
            crate::diag::bump("f2d:accepted");
            crate::diag::log(format_args!(
                "f2d OK tap={:.2} outcome={} dxr={:.2}",
                t_ap,
                outcome,
                dx.abs() / r
            ));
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
                "_releasePxRef": [slice[0].1, slice[0].2],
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

/// Live-coordinate shot classification for PTZ footage.
///
/// The ball points stay in the moving camera frame, where a flight is still
/// a parabola (the pan is smooth and slow over ~1 s). The rim is projected
/// into the live frame with the smoothed homography of each scan frame
/// applied to its reference-frame pixel, so no point is ever remapped to
/// the reference frame before fitting. Made/miss comes from the crossing
/// of the fitted arc with the moving rim level plus the ball's behaviour
/// right after the crossing (through the net vs bouncing off).
#[allow(clippy::too_many_arguments)]
/// Homography at an exact frame by lerping the bracketing sampled matrices
/// (normalized by [2][2]). Nearest-key lookup can be ~0.5s stale while the
/// PTZ pans, which throws release/hoop remaps metres off.
fn interp_h_at(fkeys: &[i64], frame_map: &HashMap<i64, Mat3>, frame: i64) -> Option<Mat3> {
    if fkeys.is_empty() {
        return None;
    }
    let norm = |m: &Mat3| -> Mat3 {
        let s = if m[2][2].abs() > 1e-12 { m[2][2] } else { 1.0 };
        [
            [m[0][0] / s, m[0][1] / s, m[0][2] / s],
            [m[1][0] / s, m[1][1] / s, m[1][2] / s],
            [m[2][0] / s, m[2][1] / s, m[2][2] / s],
        ]
    };
    match fkeys.binary_search(&frame) {
        Ok(i) => frame_map.get(&fkeys[i]).copied(),
        Err(0) => frame_map.get(&fkeys[0]).copied(),
        Err(i) if i >= fkeys.len() => frame_map.get(&fkeys[fkeys.len() - 1]).copied(),
        Err(i) => {
            let (f0, f1) = (fkeys[i - 1], fkeys[i]);
            let a = norm(frame_map.get(&f0)?);
            let b = norm(frame_map.get(&f1)?);
            let w = ((frame - f0) as f64 / (f1 - f0).max(1) as f64).clamp(0.0, 1.0);
            let mut out = [[0.0f64; 3]; 3];
            for r in 0..3 {
                for c in 0..3 {
                    out[r][c] = a[r][c] + w * (b[r][c] - a[r][c]);
                }
            }
            Some(out)
        }
    }
}

fn classify_live_shots(
    live_runs: &[Vec<Point3>],
    fps: f64,
    work_w: usize,
    work_h: usize,
    frame_map: &HashMap<i64, Mat3>,
    rim_cands: &HashMap<i64, Vec<(f64, f64, f64)>>,
    rim1: &RimCfg,
    rim1_r: f64,
    rim2: Option<(&RimCfg, f64)>,
    cam1: &mut Camera,
    cam2: &mut Option<Camera>,
) -> Vec<Value> {
    let mut fkeys: Vec<i64> = frame_map.keys().copied().collect();
    fkeys.sort_unstable();
    if fkeys.is_empty() {
        return Vec::new();
    }
    // The rim itself is tracked live from orange-ellipse detections (see
    // rim_candidates): the long-range homography chain drifts too much to
    // project the calibrated rim reliably at shot time. frame_map is only
    // still used for the approximate release court point and hoop side.

    // Global rim tracks: orange candidates linked frame-to-frame by
    // continuity only -- never by the ball trajectory. Per-window seeding
    // from the extrapolated guess picked the ball blob itself whenever it
    // fused with the rim (seed_d ~1px, 2-point tracks chasing the ball),
    // which made overlapping windows of one flight disagree.
    struct RimTrack {
        pts: Vec<(i64, f64, f64, f64)>,
    }
    let rim_tracks: Vec<RimTrack> = {
        let mut frames: Vec<i64> = rim_cands.keys().copied().collect();
        frames.sort_unstable();
        let scale = (work_w as f64 / 960.0).max(0.25);
        let mut tracks: Vec<RimTrack> = Vec::new();
        let mut done: Vec<RimTrack> = Vec::new();
        for f in frames {
            // Tracks idle past the link gap can never extend again; prune
            // them so linking only scans live tracks.
            let mut i = 0;
            while i < tracks.len() {
                let last_f = tracks[i].pts.last().map(|p| p.0).unwrap_or(f);
                if f - last_f > 45 {
                    let tr = tracks.swap_remove(i);
                    if tr.pts.len() >= 5 {
                        done.push(tr);
                    }
                } else {
                    i += 1;
                }
            }
            let Some(cands) = rim_cands.get(&f) else {
                continue;
            };
            let mut used = vec![false; tracks.len()];
            for cand in cands {
                if cand.2 < 5.0 {
                    continue;
                }
                let mut best: Option<usize> = None;
                let mut best_d = f64::INFINITY;
                for (i, tr) in tracks.iter().enumerate() {
                    if i < used.len() && used[i] {
                        continue;
                    }
                    let Some(&(lf, lx, ly, lw)) = tr.pts.last() else {
                        continue;
                    };
                    let gap = f - lf;
                    if gap <= 0 || gap > 45 {
                        continue;
                    }
                    if (cand.2 / lw.max(1.0)).ln().abs() > 1.1 {
                        continue;
                    }
                    let gate = (26.0 + 3.0 * gap as f64) * scale;
                    let d = ((cand.0 - lx).powi(2) + (cand.1 - ly).powi(2)).sqrt();
                    if d <= gate && d < best_d {
                        best_d = d;
                        best = Some(i);
                    }
                }
                match best {
                    Some(i) => {
                        tracks[i].pts.push((f, cand.0, cand.1, cand.2));
                        if i < used.len() {
                            used[i] = true;
                        }
                    }
                    None => tracks.push(RimTrack {
                        pts: vec![(f, cand.0, cand.1, cand.2)],
                    }),
                }
            }
        }
        done.extend(tracks.into_iter().filter(|tr| tr.pts.len() >= 5));
        done
    };
    crate::diag::log(format_args!("live rim_tracks n={}", rim_tracks.len()));
    let mut out: Vec<Value> = Vec::new();
    let rms_limit = (12.0f64).max(0.025 * work_h as f64);
    for run in live_runs {
        if run.len() < 5 {
            continue;
        }
        for (a, b) in flight_windows(run, fps, work_w, work_h) {
            crate::diag::log(format_args!("live window t={:.3}", run[a].0 as f64 / fps));
            let Some(fit) = fit_window(run, a, b, fps) else {
                continue;
            };
            crate::diag::sample("live:fit_rms", fit.rms);
            if fit.rms > rms_limit {
                crate::diag::bump("live:fit_rms_reject");
                crate::diag::log(format_args!(
                    "live fit_rms t={:.2} rms={:.2}",
                    run[a].0 as f64 / fps,
                    fit.rms
                ));
                continue;
            }
            let rise_px = fit.y0 - fit.y_apex;
            if rise_px < (8.0f64).max(0.012 * work_h as f64) {
                crate::diag::bump("live:rise_small");
                crate::diag::log(format_args!(
                    "live rise_small t={:.2} rise={:.1}",
                    run[a].0 as f64 / fps,
                    rise_px
                ));
                continue;
            }
            let slice = &run[a..=b];
            let ts: Vec<f64> = slice.iter().map(|p| p.0 as f64 / fps).collect();
            let xs: Vec<f64> = slice.iter().map(|p| p.1).collect();
            let ys: Vec<f64> = slice.iter().map(|p| p.2).collect();
            let Some(coef) = crate::pipeline::polyfit2(&ts, &ys) else {
                continue;
            };
            let (qa, qb, qc) = (coef[0], coef[1], coef[2]);
            if qa <= 1e-4 {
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
            let x_at = |t: f64| mx + vx * (t - mt);
            let y_at = |t: f64| qa * t * t + qb * t + qc;
            let t_apex = -qb / (2.0 * qa);
            // Extended slice: flight plus a little after the window end so
            // the rim crossing and the through-net behaviour are covered.
            let ext_end_frame = run[b].0 + (0.9 * fps) as i64;
            let ext: Vec<Point3> = run[a..]
                .iter()
                .take_while(|p| p.0 <= ext_end_frame)
                .copied()
                .collect();
            if ext.len() < 5 {
                continue;
            }
            let t_start = ext[0].0 as f64 / fps;
            let t_stop = ext[ext.len() - 1].0 as f64 / fps;

            struct RimEval {
                hoop: i64,
                closest_over_r: f64,
                dx_over_r: f64,
                r_live: f64,
                t_cross: f64,
                release_t: f64,
                outcome: &'static str,
                miss_type: Option<&'static str>,
                review: Option<&'static str>,
                live_dist_m: f64,
            }
            let mut evals: Vec<RimEval> = Vec::new();
            for _rim_pass in 0..1 {
                // Live rim track: nearest global track to the guess point.
                // Tracks are built from candidate continuity alone, so this
                // cannot seed on the ball blob fused with the rim.
                let mut hoop: i64 = 1;
                let mut sm: Vec<(f64, f64, f64, f64, (f64, f64), (f64, f64))> = Vec::new();
                let t_guess = (t_apex + 0.35).min(t_stop);
                let (gx, gy) = (x_at(t_guess), y_at(t_guess));
                let mut best_track: Option<(usize, f64)> = None;
                let gf_lo = ((t_guess - 0.9) * fps).round() as i64;
                let gf_hi = ((t_guess + 0.9) * fps).round() as i64;
                for (i, tr) in rim_tracks.iter().enumerate() {
                    let lo = tr.pts.partition_point(|p| p.0 < gf_lo);
                    let hi = tr.pts.partition_point(|p| p.0 <= gf_hi);
                    for &(_, tx, ty, _) in &tr.pts[lo..hi] {
                        let d = ((tx - gx).powi(2) + (ty - gy).powi(2)).sqrt();
                        if best_track.map(|(_, bd)| d < bd).unwrap_or(true) {
                            best_track = Some((i, d));
                        }
                    }
                }
                let Some((track_i, seed_d)) =
                    best_track.filter(|&(_, d)| d <= 0.22 * work_w as f64)
                else {
                    crate::diag::log(format_args!(
                        "live no_track t={:.2}",
                        run[a].0 as f64 / fps
                    ));
                    continue;
                };
                let seed_is_real = true;
                crate::diag::log(format_args!(
                    "live seed_ok t={:.2} track={} seed_d={:.0} guess=({:.0},{:.0})",
                    run[a].0 as f64 / fps,
                    track_i,
                    seed_d,
                    gx,
                    gy
                ));
                let tr = &rim_tracks[track_i];
                // 25th-percentile radius near the guess: widths inflate
                // when the rim blob merges with ball/net at the crossing.
                let r_med = {
                    let mut radii: Vec<f64> = tr
                        .pts
                        .iter()
                        .filter(|p| ((p.0 as f64 / fps) - t_guess).abs() <= 1.5)
                        .map(|p| p.3 * 0.5)
                        .collect();
                    radii.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    if radii.is_empty() {
                        rim1_r
                    } else {
                        radii[radii.len() / 4]
                    }
                };
                for &(tf, tx, ty, _) in &tr.pts {
                    let tt = tf as f64 / fps;
                    if tt < t_start - 0.3 || tt > t_stop + 0.3 {
                        continue;
                    }
                    sm.push((
                        tt,
                        tx,
                        ty,
                        r_med,
                        (tx, ty - 2.6 * r_med),
                        (tx, ty - 0.4 * r_med),
                    ));
                }
                if sm.len() < 2 {
                    crate::diag::log(format_args!(
                        "live sm<2 t={:.2} n={}",
                        run[a].0 as f64 / fps,
                        sm.len()
                    ));
                    continue;
                }

                let interp = |t: f64| -> (f64, f64, f64, (f64, f64), (f64, f64)) {
                    if t <= sm[0].0 {
                        let s = &sm[0];
                        return (s.1, s.2, s.3, s.4, s.5);
                    }
                    if t >= sm[sm.len() - 1].0 {
                        let s = &sm[sm.len() - 1];
                        return (s.1, s.2, s.3, s.4, s.5);
                    }
                    let i = sm.partition_point(|s| s.0 <= t);
                    let (s0, s1) = (&sm[i - 1], &sm[i]);
                    let f = ((t - s0.0) / (s1.0 - s0.0).max(1e-9)).clamp(0.0, 1.0);
                    (
                        s0.1 + (s1.1 - s0.1) * f,
                        s0.2 + (s1.2 - s0.2) * f,
                        s0.3 + (s1.3 - s0.3) * f,
                        (
                            s0.4 .0 + (s1.4 .0 - s0.4 .0) * f,
                            s0.4 .1 + (s1.4 .1 - s0.4 .1) * f,
                        ),
                        (
                            s0.5 .0 + (s1.5 .0 - s0.5 .0) * f,
                            s0.5 .1 + (s1.5 .1 - s0.5 .1) * f,
                        ),
                    )
                };
                // Rim-level crossing after the apex, on a fine grid.
                let mut t_cross: Option<f64> = None;
                let mut tg = t_apex.max(t_start);
                while tg <= t_stop {
                    let (_, ry, rl, _, _) = interp(tg);
                    if y_at(tg) >= ry - 0.25 * rl {
                        t_cross = Some(tg);
                        break;
                    }
                    tg += 0.01;
                }
                let Some(t_cross) = t_cross else { continue };
                if t_cross - t_start < 0.25 {
                    crate::diag::log(format_args!(
                        "live cross_early t={:.2} dt={:.2}",
                        run[a].0 as f64 / fps,
                        t_cross - t_start
                    ));
                    continue;
                }
                let (rx, ry, rl, _, _) = interp(t_cross);
                // Hoop side from the crossing point (ball at the rim
                // plane): remap with the nearest frame_map key and compare
                // with the calibrated rim points. Seed/median/last-point
                // remaps of a ball-chasing track land mid-flight instead.
                // When this remap is the degraded one (t=105.6), dedupe
                // inherits the hoop of the same-flight earlier window.
                {
                    let fr = (t_cross * fps).round() as i64;
                    if let Some(inv) = interp_h_at(&fkeys, frame_map, fr) {
                            let (gx, gy) = apply_h(&inv, rx, ry);
                            if gx.is_finite() && gy.is_finite() {
                                let d1 = ((gx - rim1.u * work_w as f64).powi(2)
                                    + (gy - rim1.v * work_h as f64).powi(2))
                                .sqrt();
                                if let Some((r2, _)) = rim2 {
                                    let d2 = ((gx - r2.u * work_w as f64).powi(2)
                                        + (gy - r2.v * work_h as f64).powi(2))
                                    .sqrt();
                                    crate::diag::log(format_args!(
                                        "live hoop t={:.2} d1={:.0} d2={:.0} ref=({:.0},{:.0})",
                                        run[a].0 as f64 / fps,
                                        d1,
                                        d2,
                                        gx,
                                        gy
                                    ));
                                    if d2 < d1 {
                                        hoop = 2;
                                    }
                                }
                            }
                    }
                }
                let dx = x_at(t_cross) - rx;
                let dx_over_r = dx / rl.max(1.0);
                // Closest approach to the rim centre and to the board strip.
                let mut closest = f64::INFINITY;
                let mut board_d = f64::INFINITY;
                let mut tg = t_start;
                while tg <= (t_cross + 0.3).min(t_stop + 0.3) {
                    let (ix, iy, irl, ba, bb) = interp(tg);
                    let d = ((x_at(tg) - ix).powi(2) + (y_at(tg) - iy).powi(2)).sqrt();
                    closest = closest.min(d / irl.max(1.0));
                    if tg <= t_cross {
                        // distance ball -> board segment (ba..bb)
                        let (ex, ey) = (bb.0 - ba.0, bb.1 - ba.1);
                        let len2 = (ex * ex + ey * ey).max(1e-9);
                        let u = (((x_at(tg) - ba.0) * ex + (y_at(tg) - ba.1) * ey) / len2)
                            .clamp(0.0, 1.0);
                        let bd = ((x_at(tg) - (ba.0 + u * ex)).powi(2)
                            + (y_at(tg) - (ba.1 + u * ey)).powi(2))
                        .sqrt();
                        board_d = board_d.min(bd / irl.max(1.0));
                    }
                    tg += 0.01;
                }
                crate::diag::sample("live:closest_over_r", closest);
                crate::diag::sample("live:dx_over_r", dx_over_r.abs());
                // Conditional pass: a short make whose rim track is polluted
                // by the ball blob (t=105.6, cl=3.53) crosses the rim plane
                // with dx_over_r~0 even though closest-approach is inflated.
                // Let the post/drop/vy gates below judge those; junk far
                // candidates have |dxr|>>1 and stay rejected here.
                if closest > 3.2 && !((closest <= 4.0) && dx_over_r.abs() <= 1.0) {
                    crate::diag::log(format_args!("live far t={:.2} cl={:.2} dxr={:.2} sreal={} sd={:.0} smn={} r={:.1} dtc={:.2}", run[a].0 as f64 / fps, closest, dx_over_r, seed_is_real, seed_d, sm.len(), rl, t_cross - t_apex));
                    if let (Some(s0), Some(sm_), Some(s1)) =
                        (sm.first(), sm.get(sm.len() / 2), sm.last())
                    {
                        crate::diag::log(format_args!("live far sm t={:.2} s0=({:.2},{:.0},{:.0}) mid=({:.2},{:.0},{:.0}) s1=({:.2},{:.0},{:.0}) cross=({:.2},{:.0},{:.0})", run[a].0 as f64 / fps, s0.0, s0.1, s0.2, sm_.0, sm_.1, sm_.2, s1.0, s1.1, s1.2, t_cross, rx, ry));
                    }
                    continue;
                }
                // Behaviour just after the crossing: through the net the
                // ball stays inside the rim cylinder while descending.
                let mut post_n = 0usize;
                let mut post_in = 0usize;
                for p in &ext {
                    let t = p.0 as f64 / fps;
                    if t > t_cross && t <= t_cross + 0.32 {
                        let (ix, iy, irl, _, _) = interp(t);
                        post_n += 1;
                        if (p.1 - ix).abs() <= 1.25 * irl && p.2 >= iy - 0.3 * irl {
                            post_in += 1;
                        }
                    }
                }
                // Real-rim support near the crossing: projected candidates
                // fill every frame, so count only rim_cands detections
                // landing near the interpolated rim. Made also needs a
                // real rise: a shot climbs ~0.5-2 m, while the jump-ball
                // toss that fooled this classifier rose only ~14 px.
                let mut rim_support = 0usize;
                for p in &ext {
                    let t = p.0 as f64 / fps;
                    if (t - t_cross).abs() > 0.4 {
                        continue;
                    }
                    let (ix, iy, irl, _, _) = interp(t);
                    if let Some(cands) = rim_cands.get(&p.0) {
                        if cands.iter().any(|c| {
                            ((c.0 - ix).powi(2) + (c.1 - iy).powi(2)).sqrt() <= 2.0 * irl.max(1.0)
                        }) {
                            rim_support += 1;
                        }
                    }
                }
                // Through-net descent: at rim level a made shot is already
                // falling fast and stays in the rim cylinder below the rim.
                // High passes cross the rim plane near their apex, slowly
                // and drifting out sideways.
                let vy_cross_m = (2.0 * qa * t_cross + qb) * RIM_RADIUS_M / rl.max(1.0);
                let mut drop_n = 0usize;
                let mut drop_in = 0usize;
                for p in &ext {
                    let t = p.0 as f64 / fps;
                    if t > t_cross + 0.08 && t <= t_cross + 0.35 {
                        let (ix, iy, irl, _, _) = interp(t);
                        drop_n += 1;
                        if p.2 >= iy + 0.1 * irl && (p.1 - ix).abs() <= 1.25 * irl {
                            drop_in += 1;
                        }
                    }
                }
                // Post-crossing evidence: either window passing is enough,
                // and having almost no detections there (ball occluded by
                // board/net after a make, e.g. t=234) is missing data, not
                // negative evidence. Negative evidence (detections exist
                // but outside the rim cylinder) still rejects.
                let post_ok = post_n >= 2 && (post_in as f64) >= 0.6 * post_n as f64;
                let drop_ok2 = drop_n >= 2 && (drop_in as f64) >= 0.5 * drop_n as f64;
                // Missing data is neutral, but detections that exist and
                // are all outside the rim cylinder are negative evidence
                // (trim55 t=43.2 FP: post 0/1 + drop 0/1 counted neutral).
                let post_evidence_ok = post_ok
                    || drop_ok2
                    || (post_n < 2
                        && drop_n < 2
                        && !(post_in + drop_in == 0 && post_n + drop_n >= 2));
                // Close-range makes (layup/putback/short shot) cross the rim
                // plane near their apex, so vy at crossing is ~0 by
                // construction (t_cross == t_apex on the search grid).
                // Waive the vy gate only with strong through-net evidence
                // and real-rim support; lofted passes fail rsup/post here.
                // Combined post+drop counts: at stride 3 the post window
                // often only holds 2 detections (trim55 t=60.96: 2/2 + 2/2
                // is strong evidence the old post_n>=3 rule rejected).
                let close_evidence = (t_cross - t_apex) <= 0.05
                    && rim_support >= 3
                    && post_n + drop_n >= 3
                    && post_in + drop_in >= 3
                    && (post_n == 0 || (post_in as f64) >= 0.6 * post_n as f64)
                    && (drop_n == 0 || (drop_in as f64) >= 0.5 * drop_n as f64);
                let vy_ok = vy_cross_m >= 2.2 || close_evidence;
                let vx_m = vx * RIM_RADIUS_M / rl.max(1.0);
                crate::diag::log(format_args!("live gates t={:.2} sreal={} sd={:.0} smn={} rim=({:.0},{:.0},r={:.1}) dxr={:.2} cl={:.2}",
                    run[a].0 as f64 / fps, seed_is_real, seed_d, sm.len(), rx, ry, rl, dx_over_r, closest));
                crate::diag::log(format_args!("live gates2 t={:.2} vy={:.2} vx={:.2} rise={:.0} rsup={} post={}/{} drop={}/{} dtc={:.2}",
                    run[a].0 as f64 / fps, vy_cross_m, vx_m, rise_px, rim_support, post_in, post_n, drop_in, drop_n, t_cross - t_apex));
                // Rim-track speed: a real rim only moves with the camera;
                // a ball-chasing track moves at ball speed.
                let rim_vmed = {
                    let mut speeds: Vec<f64> = Vec::new();
                    for win in sm.windows(2) {
                        let dt = (win[1].0 - win[0].0).max(1e-3);
                        speeds.push((((win[1].1 - win[0].1).powi(2)
                            + (win[1].2 - win[0].2).powi(2))
                            .sqrt())
                            / dt);
                    }
                    speeds
                        .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    if speeds.is_empty() {
                        f64::INFINITY
                    } else {
                        crate::diag::log(format_args!(
                            "live rimtrack t={:.2} vmax={:.0} vmed={:.0} n={}",
                            run[a].0 as f64 / fps,
                            speeds[speeds.len() - 1],
                            speeds[speeds.len() / 2],
                            speeds.len()
                        ));
                        speeds[speeds.len() / 2]
                    }
                };
                // Post-crossing deflection: median deviation (in rim radii)
                // of real ball points from the fitted parabola in the 0.4s
                // after the rim-plane crossing. Bench segB v9: most TP
                // windows <=0.35, FP passes mostly >=1.15 (the fit was made
                // on a short slice and the ball is caught/deflected).
                let devmed = {
                    let mut devs: Vec<f64> = Vec::new();
                    for p in &ext {
                        let t = p.0 as f64 / fps;
                        if t > t_cross && t <= t_cross + 0.4 {
                            let d = ((p.1 - x_at(t)).powi(2) + (p.2 - y_at(t)).powi(2))
                                .sqrt()
                                / rl.max(1.0);
                            devs.push(d);
                        }
                    }
                    if devs.is_empty() {
                        0.0
                    } else {
                        devs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                        crate::diag::log(format_args!(
                            "live defl t={:.2} devmed={:.2} devmax={:.2} n={}",
                            run[a].0 as f64 / fps,
                            devs[devs.len() / 2],
                            devs[devs.len() - 1],
                            devs.len()
                        ));
                        devs[devs.len() / 2]
                    }
                };
                // A credible rim track needs several sightings, must not
                // chase the ball (real rims move only with the PTZ pan),
                // and the flight must stay predictable after crossing.
                let rim_credible = sm.len() >= 4
                    && rim_vmed <= 220.0 * (work_w as f64 / 960.0).max(0.25)
                    && devmed <= 1.2;
                // PTZ follows the ball up, so a close-range make can show
                // ~11px rise in the moving frame (t=105.6). Waive rise only
                // with the same strong through-net evidence as vy above.
                let rise_ok = rise_px >= (0.045 * work_h as f64).max(20.0) || close_evidence;
                // Strict made: real through-net evidence (or a strong
                // descent for board makes like pclip t=234) and the ball
                // actually near the rim centre. Loose-only makes are kept
                // as flagged misses for manual review instead of scoring.
                let evidence_ok = post_n + drop_n >= 3
                    && post_in + drop_in >= 3
                    && (post_n == 0 || post_in as f64 >= 0.6 * post_n as f64)
                    && (drop_n == 0 || drop_in as f64 >= 0.5 * drop_n as f64);
                let descent_ok = vy_cross_m >= 3.0
                    && (t_cross - t_apex) >= 0.12
                    && rim_support >= 3
                    && post_in + drop_in >= 2;
                let made_loose = seed_is_real
                    && rim_credible
                    && rise_ok
                    && rim_support >= 2
                    && dx_over_r.abs() <= 1.0
                    && vy_ok
                    && post_evidence_ok;
                let made = seed_is_real
                    && rim_credible
                    && rise_ok
                    && rim_support >= 2
                    && dx_over_r.abs() <= 1.0
                    && closest <= 2.0
                    && ((evidence_ok
                        && (((t_cross - t_apex) <= 0.05 && rim_support >= 3)
                            || vy_cross_m >= 2.2))
                        || descent_ok);
                let weak_made = made_loose && !made;
                let miss_type: Option<&'static str> = if made {
                    None
                } else if board_d <= 0.9 && closest <= 3.0 {
                    Some("board")
                } else if closest <= 2.4 {
                    Some("rim")
                } else if closest > 3.2 {
                    Some("airball")
                } else if vx.abs() > 20.0 {
                    Some(if dx * vx.signum() > 0.0 {
                        "long"
                    } else {
                        "short"
                    })
                } else {
                    Some("rim")
                };
                // Credibility gate for misses: merely passing near the rim
                // is what passes do. A real miss either descends through
                // the rim area (vy/dtc), hits the board, or is a close-range
                // shot with strong through-cylinder evidence after crossing.
                // Rim tracks with median radius >30px are ball-polluted
                // blobs unless that close-range evidence is strong.
                if !made && !weak_made {
                    let dtc = t_cross - t_apex;
                    let strong_close = dtc <= 0.05
                        && rim_support >= 2
                        && post_n + drop_n >= 3
                        && post_in + drop_in >= 4
                        && (post_n == 0 || post_in as f64 >= 0.6 * post_n as f64)
                        && (drop_n == 0 || drop_in as f64 >= 0.5 * drop_n as f64);
                    let descending = vy_cross_m >= 1.5 && dtc >= 0.08 && dx_over_r.abs() <= 3.2;
                    // Board hits must actually descend (or be close-range
                    // with strong evidence) and cross near the rim axis:
                    // flat passes grazing the board strip have vy~0 and/or
                    // |dxr|>>1 against a polluted rim track.
                    let board_ok = board_d <= 0.9
                        && closest <= 3.2
                        && dx_over_r.abs() <= 2.0
                        && (vy_cross_m >= 1.0 || strong_close);
                    // Close-range evidence only counts as a miss when the
                    // ball really came near the rim centre, and a miss with
                    // no real rim detection near the crossing is geometry
                    // against an interpolated track (fantasy rim).
                    // Negative evidence: detections exist after the crossing
                    // but none inside the rim cylinder -> pass, not a shot.
                    // A real shot rises; flat arcs (passes, rebound
                    // tosses) crossing the rim plane barely rise in the
                    // window. Close-range PTZ shots are exempt via
                    // strong_close (camera follows the ball up).
                    let rise_ok_miss = rise_px >= (0.03 * work_h as f64).max(14.0) || strong_close;
                    let miss_ok = closest <= 3.2
                        && rim_support >= 1
                        && rise_ok_miss
                        && !(post_n + drop_n >= 2 && post_in + drop_in == 0)
                        && (descending || board_ok || (strong_close && closest <= 1.6));
                    let rim_track_ok = (rl <= 45.0 || strong_close) && rim_credible;
                    if !(miss_ok && rim_track_ok) {
                        crate::diag::bump("live:miss_rejected");
                        crate::diag::log(format_args!("live miss_reject t={:.2} cl={:.2} board={:.2} vy={:.2} dtc={:.2} dxr={:.2} r={:.0} rsup={} post={}/{} drop={}/{}",
                            run[a].0 as f64 / fps, closest, board_d, vy_cross_m, dtc, dx_over_r, rl, rim_support, post_in, post_n, drop_in, drop_n));
                        continue;
                    }
                }
                // Release distance in the live frame, in rim radii: usable
                // for 2P/3P when the court remap falls back.
                let (lix, liy, lirl, _, _) = interp(t_start);
                let live_dist_m = (((slice[0].1 - lix).powi(2) + (slice[0].2 - liy).powi(2))
                    .sqrt()
                    / lirl.max(1.0)
                    * 0.2286)
                    .clamp(0.3, 15.0);
                // Release time: refit the parabola on pure-flight points
                // only (apex-0.4s .. crossing+0.15s; the window slice may
                // include raise/hold points that bias the full fit), then
                // walk back to where it crosses release height (~2.1m =
                // 0.95m below the rim level at that same instant, rim
                // interp included because the PTZ tilts with the ball).
                let release_t = {
                    let (pts_t, pts_y): (Vec<f64>, Vec<f64>) = slice
                        .iter()
                        .filter(|p| {
                            let t = p.0 as f64 / fps;
                            (t_apex - 0.4..=t_cross + 0.15).contains(&t)
                        })
                        .map(|p| (p.0 as f64 / fps, p.2))
                        .unzip();
                    let (pa, pb, pc) = if pts_t.len() >= 4 {
                        crate::pipeline::polyfit2(&pts_t, &pts_y)
                            .map(|c| (c[0], c[1], c[2]))
                            .unwrap_or((qa, qb, qc))
                    } else {
                        (qa, qb, qc)
                    };
                    let y_p = |t: f64| pa * t * t + pb * t + pc;
                    let mut rel = (t_cross - 1.2).max(t_start);
                    let mut tg = (t_cross - 2.2).max(0.0);
                    while tg <= t_apex {
                        let (_, ry_t, rl_t, _, _) = interp(tg);
                        if y_p(tg) >= ry_t + 4.16 * rl_t {
                            rel = tg;
                        }
                        tg += 0.01;
                    }
                    rel.clamp((t_cross - 2.0).max(0.0), (t_cross - 0.15).max(t_start))
                };
                crate::diag::sample("live:rel_minus_start", release_t - t_start);
                evals.push(RimEval {
                    hoop,
                    closest_over_r: closest,
                    dx_over_r,
                    r_live: rl,
                    t_cross,
                    release_t,
                    live_dist_m,
                    outcome: if made { "made" } else { "miss" },
                    miss_type,
                    review: if weak_made {
                        Some("weak_evidence")
                    } else {
                        None
                    },
                });
            }
            let Some(ev) = evals.into_iter().min_by(|a, b| {
                a.closest_over_r
                    .partial_cmp(&b.closest_over_r)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) else {
                crate::diag::bump("live:no_rim_eval");
                crate::diag::log(format_args!("live no_eval t={:.2}", run[a].0 as f64 / fps));
                continue;
            };
            crate::diag::bump("live:accepted");
            crate::diag::log(format_args!(
                "live OK t={:.2} outcome={} dxr={:.2} closest={:.2} hoop={}",
                run[a].0 as f64 / fps,
                ev.outcome,
                ev.dx_over_r,
                ev.closest_over_r,
                ev.hoop
            ));
            if ev.outcome == "made" {
                crate::diag::bump("live:made");
            }
            // Release point: window start in live px, mapped to reference px
            // for the (approximate) court position and player attribution.
            let (lx, ly) = (slice[0].1, slice[0].2);
            let ref_px = match interp_h_at(&fkeys, &frame_map, slice[0].0) {
                Some(inv) => {
                    let (x, y) = apply_h(&inv, lx, ly);
                    if x.is_finite() && y.is_finite() {
                        (x, y)
                    } else {
                        (lx, ly)
                    }
                }
                None => (lx, ly),
            };
            let cam = if ev.hoop == 2 {
                match cam2.as_mut() {
                    Some(c) => c,
                    None => &mut *cam1,
                }
            } else {
                &mut *cam1
            };
            let (ux, uz) = cam.court_at(ref_px.0, ref_px.1, 2.0);
            if crate::diag::enabled() {
                let frame = (ev.release_t * fps).round() as i64;
                if let Some(&(f, x, y)) = run.iter().min_by_key(|p| (p.0 - frame).abs()) {
                    if let Some(h) = interp_h_at(&fkeys, &frame_map, f) {
                        let (x, y) = apply_h(&h, x, y);
                        let (cx, cz) = cam.court_at(x, y, 2.1);
                        crate::diag::log(format_args!(
                            "live release t={:.2} lag={} start=({:.2},{:.2}) release=({:.2},{:.2}) live_m={:.2} radius={:.1}",
                            ev.release_t, f - frame, ux, uz, cx, cz, ev.live_dist_m, ev.r_live
                        ));
                    }
                }
            }
            let court_ok = ux.is_finite()
                && uz.is_finite()
                && ux.abs() < 12.0
                && (-3.0..20.0).contains(&uz);
            if !court_ok {
                crate::diag::log(format_args!(
                    "live court_fallback t={:.2} ux={:.1} uz={:.1}",
                    run[a].0 as f64 / fps,
                    ux,
                    uz
                ));
            }
            let (ux, uz) = if court_ok { (ux, uz) } else { (0.0, 4.0) };
            let dist = ((ux - HOOP_X).powi(2) + (uz - HOOP_Z).powi(2)).sqrt();
            let scale = cam.vertical_scale(ux, uz, 2.0).max(1.0);
            let rise_m = (rise_px / scale).clamp(0.2, 5.0);
            let end_frame = (ev.t_cross * fps).round() as i64;
            let start_frame = (ev.release_t * fps).round() as i64;
            out.push(json!({
                "outcome": ev.outcome,
                "missType": ev.miss_type,
                "release": [ux, 2.1, uz],
                "velocity": [0.0, 4.5, 0.0],
                "dtRel": 0.0,
                "apexHeight": (2.1 + rise_m).clamp(2.4, 6.5),
                "apexDistance": rise_m * 0.8,
                "tRim": (ev.t_cross - start_frame as f64 / fps).max(0.2),
                "entryAngle": 48.0,
                "releaseAngle": 48.0,
                "target": [HOOP_X, HOOP_Z],
                "distance": dist,
                "rms": fit.rms,
                "startFrame": start_frame,
                "endFrame": end_frame,
                "_order": out.len() as i64,
                "_live": true,
                "_hoop": ev.hoop,
                "_releasePxRef": [ref_px.0, ref_px.1],
                "_dxOverR": ev.dx_over_r,
                "_closestOverR": ev.closest_over_r,
                "_courtFallback": !court_ok,
                "_needsReview": ev.review.is_some(),
                "_reviewReason": ev.review,
                "_liveDistM": ev.live_dist_m,
            }));
        }
    }
    out
}

// ── Teams / roster ──────────────────────────────────────────────────────────

fn build_teams(config: &Value) -> Value {
    let mut teams = Map::new();
    for side in ["home", "away"] {
        let t = config
            .get("teams")
            .and_then(|v| v.get(side))
            .cloned()
            .unwrap_or(Value::Null);
        let roster_cfg = config
            .get("players")
            .and_then(|v| v.get(side))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut roster: Vec<Value> = Vec::new();
        for (i, p) in roster_cfg.iter().enumerate() {
            let name = p
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let number = p
                .get("number")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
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
        let name = t
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_name);
        let short = t
            .get("short")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_short);
        let color = t
            .get("color")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_color);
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
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("match.json")
    ));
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
    // Putbacks/rebound shots can follow a miss by ~1s, so a 2s gap eats real
    // shots; same-flight duplicates start within ~0.5s of each other.
    let min_gap = (0.9 * fps) as i64;
    for mut cand in ordered {
        let sf = cand["startFrame"].as_i64().unwrap_or(0);
        if let Some(prev) = kept.last() {
            let psf = prev["startFrame"].as_i64().unwrap_or(0);
            let pend = prev["endFrame"].as_i64().unwrap_or(psf);
            // Post-made duplicate: the ball falling through the net and
            // bouncing can fit a second "flight" just after the makes
            // t_cross. No new shot at that hoop is possible that soon.
            let same_hoop = match (
                prev.get("_hoop").and_then(|v| v.as_i64()),
                cand.get("_hoop").and_then(|v| v.as_i64()),
            ) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            };
            // Net-fall duplicates start at the rim. For 3D candidates the
            // release distance discriminates (back-to-back fixture shots
            // release far from the hoop); for live PTZ candidates the
            // court mapping is too drifted to trust distance (a net-fall
            // window mapped to 8.5m), so live duplicates rely on time:
            // no legit shot at the same hoop follows a make within 2.8s.
            let closer_release = match (
                prev.get("distance").and_then(|v| v.as_f64()),
                cand.get("distance").and_then(|v| v.as_f64()),
            ) {
                (Some(pd), Some(cd)) => cd < 0.5 * pd,
                _ => true,
            };
            let dup_like = cand.get("_live").is_some() || closer_release;
            let post_made_window = if cand.get("_live").is_some() {
                3.6
            } else {
                2.8
            };
            if prev["outcome"].as_str() == Some("made")
                && same_hoop
                && dup_like
                && sf >= psf
                && sf <= pend + (post_made_window * fps) as i64
            {
                crate::diag::log(format_args!(
                    "dedupe post_made drop t={:.2} (made t={:.2})",
                    sf as f64 / fps,
                    psf as f64 / fps
                ));
                continue;
            }
            // Same-flight duplicate where the later window classified made
            // and the earlier one miss (e.g. FT + its first bounce): the
            // made verdict replaces the miss instead of coexisting.
            // Same-flight duplicates overlap; a later made starting well
            // after the miss ended is a new shot, not a reclassification
            // (synthetic gt1->gt2 at 640px was eaten by the 1.6s window).
            if cand["outcome"].as_str() == Some("made")
                && prev["outcome"].as_str() != Some("made")
                && same_hoop
                && sf >= psf
                && sf <= pend + (0.4 * fps) as i64
            {
                crate::diag::log(format_args!(
                    "dedupe made_replaces t={:.2} (was t={:.2})",
                    sf as f64 / fps,
                    psf as f64 / fps
                ));
                *kept.last_mut().unwrap() = cand;
                continue;
            }
            if sf - psf < min_gap || sf < pend {
                let clen = cand["endFrame"].as_i64().unwrap_or(0) - sf;
                let plen = prev["endFrame"].as_i64().unwrap_or(0) - psf;
                // Live candidates carry closest-approach: for duplicates of
                // the same flight prefer the better rim fit, not the longer
                // window (a long window swallowing the next flight won before).
                // Same-flight duplicate: a made verdict (post/drop evidence)
                // beats a miss even with worse closest-approach, and
                // inherits the earlier window's hoop when they disagree
                // (the later window's hoop remap can be the degraded one).
                let made_wins = cand["outcome"].as_str() == Some("made")
                    && prev["outcome"].as_str() != Some("made");
                // Symmetric: a confirmed make (through-net evidence) is
                // never replaced by a miss re-fit of the same flight,
                // however long the miss window or good its parabola RMS.
                let prev_made_wins = prev["outcome"].as_str() == Some("made")
                    && cand["outcome"].as_str() != Some("made");
                let better = if made_wins || prev_made_wins {
                    made_wins
                } else {
                    match (
                        prev.get("_closestOverR").and_then(|v| v.as_f64()),
                        cand.get("_closestOverR").and_then(|v| v.as_f64()),
                    ) {
                        (Some(pc), Some(cc)) => cc < pc,
                        _ => clen > plen,
                    }
                };
                if better {
                    if made_wins {
                        if let Some(h) = prev.get("_hoop") {
                            let h = h.clone();
                            cand["_hoop"] = h;
                        }
                    }
                    // Keep the manual-review flag when a flagged miss window
                    // is replaced by another miss window of the same flight.
                    if !made_wins
                        && cand.get("_needsReview").and_then(|v| v.as_bool()) != Some(true)
                        && prev.get("_needsReview").and_then(|v| v.as_bool()) == Some(true)
                    {
                        cand["_needsReview"] = prev
                            .get("_needsReview")
                            .cloned()
                            .unwrap_or(json!(true));
                        if let Some(r) = prev.get("_reviewReason") {
                            cand["_reviewReason"] = r.clone();
                        }
                    }
                    crate::diag::log(format_args!(
                        "dedupe drop t={:.2} (kept t={:.2}) better={} clen={} plen={}",
                        sf as f64 / fps,
                        psf as f64 / fps,
                        better,
                        clen,
                        plen
                    ));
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
        let mut rx = cand["release"][0].as_f64().unwrap_or(0.0);
        let y0 = cand["release"][1].as_f64().unwrap_or(0.0);
        let mut rz = cand["release"][2].as_f64().unwrap_or(0.0);
        let mut dist = cand["distance"].as_f64().unwrap_or(0.0);
        // Off-court release points (drifted remaps) would otherwise label
        // shots at 200m as 3P. Clamp into the court and flag for review.
        let court_bad = if !rx.is_finite() || !rz.is_finite() {
            rx = 0.0;
            rz = 4.0;
            true
        } else if rx.abs() > COURT_HALF_WIDTH || !(0.0..=COURT_LENGTH).contains(&rz) {
            rx = rx.clamp(-COURT_HALF_WIDTH, COURT_HALF_WIDTH);
            rz = rz.clamp(0.0, COURT_LENGTH);
            true
        } else {
            false
        };
        if court_bad {
            dist = ((rx - HOOP_X).powi(2) + (rz - HOOP_Z).powi(2)).sqrt();
        }
        let zone = zone_for(rx, rz, "2P");
        let mut shot_type = shot_type_for(zone);
        let mut points_val = points_for(shot_type);
        if cand.get("_courtFallback").and_then(|v| v.as_bool()) == Some(true) {
            if let Some(ld) = cand.get("_liveDistM").and_then(|v| v.as_f64()) {
                if ld.is_finite() {
                    shot_type = if ld >= THREE_RADIUS { "3P" } else { "2P" };
                    points_val = points_for(shot_type);
                    dist = ld;
                }
            }
        }
        let start_frame = cand["startFrame"].as_i64().unwrap_or(0);
        let end_frame = cand["endFrame"].as_i64().unwrap_or(0);
        let t = round_n((start_frame as f64 / fps).max(0.0), 2);
        let t_end = round_n((end_frame as f64 / fps).max(t), 2);
        let (q, clock) = match q_bounds {
            Some(b) if !b.is_empty() => quarter_at(t, b, quarters),
            _ => quarter_clock(t, q_seconds, quarters),
        };
        let mut team = if switch_half && t >= duration / 2.0 {
            if attacking == "home" {
                "away"
            } else {
                "home"
            }
        } else {
            attacking
        };
        if cand.get("_hoop").and_then(|v| v.as_i64()) == Some(2) {
            team = if team == "home" { "away" } else { "home" };
        }
        let (player, player_label) = match cand.get("_shooterTrack").and_then(|v| v.as_i64()) {
            Some(tid) => (format!("{team}-t{tid}"), format!("{team} t{tid}")),
            None => (format!("{team}-unassigned"), "Sin asignar".to_string()),
        };
        let tgt = (
            cand["target"][0].as_f64().unwrap_or(0.0),
            cand["target"][1].as_f64().unwrap_or(0.0),
        );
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
            "playerLabel": player_label,
            "shooterTrack": cand.get("_shooterTrack").cloned().unwrap_or(Value::Null),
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
        if court_bad
            || cand.get("_courtFallback").and_then(|v| v.as_bool()) == Some(true)
        {
            if cand.get("_courtFallback").and_then(|v| v.as_bool()) == Some(true) {
                ev["courtFallback"] = json!(true);
            }
            ev["needsReview"] = json!(true);
            if ev.get("reviewReason").is_none() {
                ev["reviewReason"] = json!("court_fallback");
            }
        }
        if cand.get("_needsReview").and_then(|v| v.as_bool()) == Some(true) {
            ev["needsReview"] = json!(true);
            if let Some(r) = cand.get("_reviewReason").and_then(|v| v.as_str()) {
                ev["reviewReason"] = json!(r);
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
                a["id"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["id"].as_str().unwrap_or(""))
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
            let team_idx = if ev["team"].as_str() == Some("away") {
                1
            } else {
                0
            };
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
        .map(|r| {
            r.iter()
                .filter_map(|p| p["id"].as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let starters_away: Vec<String> = teams["away"]["roster"]
        .as_array()
        .map(|r| {
            r.iter()
                .filter_map(|p| p["id"].as_str().map(|s| s.to_string()))
                .collect()
        })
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
    let shot_events: Vec<&Value> = events
        .iter()
        .filter(|e| e["type"].as_str() == Some("shot"))
        .collect();
    let made = shot_events
        .iter()
        .filter(|e| e["outcome"].as_str() == Some("made"))
        .count();
    let action_events: Vec<Value> = match actions {
        Some(a) => a.to_vec(),
        None => events
            .iter()
            .filter(|e| e["type"].as_str() == Some("action"))
            .cloned()
            .collect(),
    };
    let mut by_kind: Map<String, Value> = Map::new();
    for a in &action_events {
        let k = a
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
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

// ── Player tracking (reference-frame pixels) ────────────────────────────────
//
// Persons are remapped to the reference frame during the scan (or are
// already in it for a fixed camera). Linking them there — where the camera
// no longer moves — gives persistent tracks: the shooter of a shot is the
// track closest to the ball at release, and track fragments that start or
// end at the court edge are substitutions entering/leaving the court.

#[derive(Clone, Debug)]
pub struct PxTrack {
    pub id: i64,
    pub frames: Vec<i64>,
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub hues: Vec<f64>,
    pub hue_med: Option<f64>,
    pub cluster: Option<i32>,
    pub team: Option<String>,
    pub is_shooter: bool,
}

impl PxTrack {
    fn pos_at(&self, frame: i64, tol: i64) -> Option<(f64, f64)> {
        if self.frames.is_empty() {
            return None;
        }
        let i = self.frames.partition_point(|f| *f <= frame);
        let mut best: Option<usize> = None;
        for cand in [i.checked_sub(1), Some(i).filter(|j| *j < self.frames.len())] {
            if let Some(j) = cand {
                if best
                    .map(|b| (self.frames[j] - frame).abs() < (self.frames[b] - frame).abs())
                    .unwrap_or(true)
                {
                    best = Some(j);
                }
            }
        }
        let j = best?;
        if (self.frames[j] - frame).abs() > tol {
            return None;
        }
        Some((self.xs[j], self.ys[j]))
    }

    fn predict(&self, frame: i64) -> (f64, f64) {
        let n = self.frames.len();
        if n == 0 {
            return (0.0, 0.0);
        }
        if n == 1 {
            return (self.xs[0], self.ys[0]);
        }
        let dt = (frame - self.frames[n - 1]).max(0) as f64;
        let span = (self.frames[n - 1] - self.frames[n - 2]).max(1) as f64;
        let vx = (self.xs[n - 1] - self.xs[n - 2]) / span;
        let vy = (self.ys[n - 1] - self.ys[n - 2]) / span;
        // Clamp wild velocities (occlusion jitter) to a sprint in ref px.
        let sp = (vx * vx + vy * vy).sqrt();
        let cap = 4.0f64;
        let (vx, vy) = if sp > cap {
            (vx * cap / sp, vy * cap / sp)
        } else {
            (vx, vy)
        };
        (self.xs[n - 1] + vx * dt, self.ys[n - 1] + vy * dt)
    }
}

fn hue_median(hues: &[f64]) -> Option<f64> {
    if hues.len() < 3 {
        return None;
    }
    // Circular median on the doubled hue circle (hue wraps at 180).
    let mut best: Option<(f64, f64)> = None;
    for &cand in hues {
        let mut sx = 0.0;
        let mut sy = 0.0;
        for &hh in hues {
            let d = (hh - cand).abs() % 180.0;
            let d = if d > 90.0 { 180.0 - d } else { d };
            sx += d;
            sy += 1.0;
        }
        if best.map(|(b, _)| sx < b).unwrap_or(true) {
            best = Some((sx, cand * sy / hues.len() as f64));
        }
    }
    best.map(|(_, v)| v)
}

fn track_persons_px(raw: &[(i64, Vec<RawPersonObs>)], fps: f64, work_w: f64) -> Vec<PxTrack> {
    let gate = (0.09 * work_w).max(24.0);
    let max_gap = (1.2 * fps).round() as i64;
    let mut tracks: Vec<PxTrack> = Vec::new();
    let mut next_id = 1i64;
    for (fi, obs) in raw {
        let mut used: Vec<i64> = Vec::new();
        // Greedy global assignment by ascending distance this sample.
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (oi, ob) in obs.iter().enumerate() {
            for (ti, t) in tracks.iter().enumerate() {
                let gap = fi - t.frames[t.frames.len() - 1];
                if gap < 0 || gap > max_gap {
                    continue;
                }
                let (px, py) = t.predict(*fi);
                let d = ((ob.x - px).powi(2) + (ob.y - py).powi(2)).sqrt();
                let g = gate * (1.0 + gap as f64 / fps);
                if d < g {
                    pairs.push((d, oi, ti));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut obs_used: Vec<usize> = Vec::new();
        for (_, oi, ti) in pairs {
            if obs_used.contains(&oi) || used.contains(&tracks[ti].id) {
                continue;
            }
            let ob = &obs[oi];
            tracks[ti].frames.push(*fi);
            tracks[ti].xs.push(ob.x);
            tracks[ti].ys.push(ob.y);
            if let Some(h) = ob.hue {
                tracks[ti].hues.push(h);
            }
            used.push(tracks[ti].id);
            obs_used.push(oi);
        }
        for (oi, ob) in obs.iter().enumerate() {
            if obs_used.contains(&oi) {
                continue;
            }
            tracks.push(PxTrack {
                id: next_id,
                frames: vec![*fi],
                xs: vec![ob.x],
                ys: vec![ob.y],
                hues: ob.hue.into_iter().collect(),
                hue_med: None,
                cluster: None,
                team: None,
                is_shooter: false,
            });
            next_id += 1;
        }
    }
    // Merge fragments: a track that ends and another that starts nearby
    // within ~1.2 s with a compatible hue is the same player (occlusion).
    // Repeatedly merge the single best pair, then rescan.
    let merge_gap = (1.2 * fps).round() as i64;
    let merge_gate = (0.06 * work_w).max(18.0);
    loop {
        let mut best: Option<(f64, usize, usize)> = None;
        for bi in 0..tracks.len() {
            let b_start = tracks[bi].frames[0];
            for ai in 0..tracks.len() {
                if ai == bi {
                    continue;
                }
                let a_end = *tracks[ai].frames.last().unwrap();
                if b_start <= a_end || b_start - a_end > merge_gap {
                    continue;
                }
                let (px, py) = tracks[ai].predict(b_start);
                let d = ((tracks[bi].xs[0] - px).powi(2) + (tracks[bi].ys[0] - py).powi(2)).sqrt();
                if d > merge_gate {
                    continue;
                }
                let (ha, hb) = (hue_median(&tracks[ai].hues), hue_median(&tracks[bi].hues));
                if let (Some(ha), Some(hb)) = (ha, hb) {
                    let dd = (ha - hb).abs() % 180.0;
                    let dd = if dd > 90.0 { 180.0 - dd } else { dd };
                    if dd > 45.0 {
                        continue;
                    }
                }
                if best.map(|(bd, _, _)| d < bd).unwrap_or(true) {
                    best = Some((d, ai, bi));
                }
            }
        }
        let Some((_, ai, bi)) = best else { break };
        let b = tracks[bi].clone();
        tracks[ai].frames.extend(b.frames.iter().copied());
        tracks[ai].xs.extend(b.xs.iter().copied());
        tracks[ai].ys.extend(b.ys.iter().copied());
        tracks[ai].hues.extend(b.hues.iter().copied());
        tracks[ai].is_shooter |= b.is_shooter;
        tracks.remove(bi);
    }
    for t in tracks.iter_mut() {
        t.hue_med = hue_median(&t.hues);
    }
    tracks
}

/// Two-cluster hue assignment (kit colours), circular k-means on the
/// doubled hue angle, mirroring the approach in `actions::cluster_hues`.
fn cluster_px_tracks(tracks: &mut [PxTrack]) {
    let idxs: Vec<usize> = (0..tracks.len())
        .filter(|&i| tracks[i].frames.len() >= 4 && tracks[i].hue_med.is_some())
        .collect();
    if idxs.len() < 2 {
        return;
    }
    let ang: Vec<f64> = idxs
        .iter()
        .map(|&i| tracks[i].hue_med.unwrap() * std::f64::consts::PI / 90.0)
        .collect();
    let diff = |x: f64, y: f64| -> f64 {
        let mut d = (x - y) % (2.0 * std::f64::consts::PI);
        if d > std::f64::consts::PI {
            d -= 2.0 * std::f64::consts::PI;
        }
        if d < -std::f64::consts::PI {
            d += 2.0 * std::f64::consts::PI;
        }
        d.abs()
    };
    let (mut c0, mut c1) = (ang[0], ang[ang.len() / 2]);
    for _ in 0..12 {
        let (mut sx0, mut sy0, mut sx1, mut sy1) = (0.0, 0.0, 0.0, 0.0);
        for &a in &ang {
            if diff(a, c0) <= diff(a, c1) {
                sx0 += a.cos();
                sy0 += a.sin();
            } else {
                sx1 += a.cos();
                sy1 += a.sin();
            }
        }
        if sx0 != 0.0 || sy0 != 0.0 {
            c0 = sy0.atan2(sx0);
        }
        if sx1 != 0.0 || sy1 != 0.0 {
            c1 = sy1.atan2(sx1);
        }
    }
    for (k, &ti) in idxs.iter().enumerate() {
        tracks[ti].cluster = Some(if diff(ang[k], c0) <= diff(ang[k], c1) {
            0
        } else {
            1
        });
    }
}

fn other_team(side: &str) -> &'static str {
    if side == "home" {
        "away"
    } else {
        "home"
    }
}

/// Team of a shot candidate, mirroring `build_events`.
fn cand_team(cand: &Value, attacking: &str, switch_half: bool, duration: f64, fps: f64) -> String {
    let sf = cand["startFrame"].as_i64().unwrap_or(0);
    let t = (sf as f64 / fps).max(0.0);
    let mut team = if switch_half && duration > 0.0 && t >= duration / 2.0 {
        other_team(attacking)
    } else {
        attacking
    };
    if cand.get("_hoop").and_then(|v| v.as_i64()) == Some(2) {
        team = other_team(team);
    }
    team.to_string()
}

/// Attribute each shot to the player track nearest the ball release point
/// (reference pixels) and stamp that track's team from the shot's hoop side.
fn assign_shooters(
    kept: &mut [Value],
    tracks: &mut [PxTrack],
    fps: f64,
    work_w: f64,
    attacking: &str,
    switch_half: bool,
    duration: f64,
    cam: &mut Camera,
    cam2: &mut Option<Camera>,
) {
    let tol = (0.45 * fps).round().max(2.0) as i64;
    let gate = (0.14 * work_w).max(30.0);
    for cand in kept.iter_mut() {
        let Some(px) = cand.get("_releasePxRef").and_then(|v| v.as_array()) else {
            continue;
        };
        let (rx, ry) = (
            px.first().and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
            px.get(1).and_then(|v| v.as_f64()).unwrap_or(f64::NAN),
        );
        if !(rx.is_finite() && ry.is_finite()) {
            continue;
        }
        let sf = cand["startFrame"].as_i64().unwrap_or(0);
        let mut best: Option<usize> = None;
        let mut best_d = gate;
        let mut best_pos: Option<(f64, f64)> = None;
        for (ti, t) in tracks.iter().enumerate() {
            if let Some((x, y)) = t.pos_at(sf, tol) {
                let d = ((x - rx).powi(2) + (y - ry).powi(2)).sqrt();
                if d < best_d {
                    best_d = d;
                    best = Some(ti);
                    best_pos = Some((x, y));
                }
            }
        }
        if let Some(ti) = best {
            cand["_shooterTrack"] = json!(tracks[ti].id);
            tracks[ti].is_shooter = true;
            let team = cand_team(cand, attacking, switch_half, duration, fps);
            if tracks[ti].team.is_none() {
                tracks[ti].team = Some(team);
            }
            // The ball-release court point often lands outside the court
            // (height-plane extrapolation). The shooter's tracked position
            // through the calibrated ground homography is saner; use it
            // when the current release is fallback or off-court.
            let rel_bad = cand
                .get("_courtFallback")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
                || match cand.get("release").and_then(|v| v.as_array()) {
                    Some(a) => {
                        let x = a.first().and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
                        let z = a.get(2).and_then(|v| v.as_f64()).unwrap_or(f64::NAN);
                        !(x.abs() <= COURT_HALF_WIDTH && (0.0..=COURT_LENGTH).contains(&z))
                    }
                    None => true,
                };
            if rel_bad || crate::diag::enabled() {
                if let Some((sx, sy)) = best_pos {
                    let hoop2 = cand.get("_hoop").and_then(|v| v.as_i64()) == Some(2);
                    let cam_ref: &Camera = if hoop2 {
                        match cam2.as_ref() {
                            Some(c) => c,
                            None => &*cam,
                        }
                    } else {
                        &*cam
                    };
                    let (cx, cz) = apply_h(&cam_ref.h, sx, sy);
                    crate::diag::log(format_args!(
                        "shooter feet t={:.2} gap_px={:.1} court=({:.2},{:.2})",
                        sf as f64 / fps, best_d, cx, cz
                    ));
                    if !rel_bad {
                        continue;
                    }
                    if cx.is_finite()
                        && cz.is_finite()
                        && cx.abs() <= COURT_HALF_WIDTH + 0.5
                        && (-0.5..COURT_LENGTH + 0.5).contains(&cz)
                    {
                        let cx = cx.clamp(-COURT_HALF_WIDTH, COURT_HALF_WIDTH);
                        let cz = cz.clamp(0.0, COURT_LENGTH);
                        let dist = ((cx - HOOP_X).powi(2) + (cz - HOOP_Z).powi(2)).sqrt();
                        cand["release"] = json!([cx, 2.1, cz]);
                        cand["distance"] = json!(dist);
                        cand["_courtFallback"] = json!(false);
                        cand["_courtFromShooter"] = json!(true);
                    } else {
                        crate::diag::log(format_args!(
                            "shooter court reject t={:.2} cx={:.1} cz={:.1}",
                            sf as f64 / fps,
                            cx,
                            cz
                        ));
                    }
                }
            }
        }
    }
    // Cluster -> team votes from shooter tracks, applied to the rest.
    let mut votes: HashMap<(i32, String), i32> = HashMap::new();
    for t in tracks.iter() {
        if t.is_shooter {
            if let (Some(c), Some(tm)) = (t.cluster, &t.team) {
                *votes.entry((c, tm.clone())).or_insert(0) += 1;
            }
        }
    }
    let mut cluster_team: HashMap<i32, String> = HashMap::new();
    for c in 0..2 {
        let vh = votes.get(&(c, "home".to_string())).copied().unwrap_or(0);
        let va = votes.get(&(c, "away".to_string())).copied().unwrap_or(0);
        if vh > 0 || va > 0 {
            cluster_team.insert(c, if vh >= va { "home" } else { "away" }.to_string());
        }
    }
    if cluster_team.len() == 1 {
        let (c, tm) = cluster_team.iter().next().unwrap();
        cluster_team.insert(1 - c, other_team(tm).to_string());
    }
    for t in tracks.iter_mut() {
        if t.team.is_none() {
            if let Some(c) = t.cluster {
                t.team = cluster_team.get(&c).cloned();
            }
        }
    }
}

fn point_in_quad(x: f64, y: f64, quad: &[(f64, f64); 4]) -> bool {
    let mut sign: Option<f64> = None;
    for i in 0..4 {
        let (x1, y1) = quad[i];
        let (x2, y2) = quad[(i + 1) % 4];
        let cross = (x2 - x1) * (y - y1) - (y2 - y1) * (x - x1);
        match sign {
            None => sign = Some(cross.signum()),
            Some(s) if s * cross < 0.0 => return false,
            _ => {}
        }
    }
    true
}

fn scaled_quad(quad: &[(f64, f64); 4], k: f64) -> [(f64, f64); 4] {
    let (cx, cy) = (
        quad.iter().map(|p| p.0).sum::<f64>() / 4.0,
        quad.iter().map(|p| p.1).sum::<f64>() / 4.0,
    );
    let mut out = [(0.0f64, 0.0f64); 4];
    for i in 0..4 {
        out[i] = (cx + (quad[i].0 - cx) * k, cy + (quad[i].1 - cy) * k);
    }
    out
}

/// Substitution events: long tracks whose first/last observed point lies in
/// the court border band (just inside the boundary, where a player coming
/// from the bench first becomes visible on court).
#[allow(clippy::too_many_arguments)]
fn player_entry_events(
    tracks: &[PxTrack],
    cam: &mut Camera,
    fps: f64,
    q_seconds: f64,
    quarters: i64,
    attacking: &str,
    switch_half: bool,
    duration: f64,
    q_bounds: Option<&[(f64, f64)]>,
) -> Vec<Value> {
    let Some(h_inv) = mat3_inv(&cam.h) else {
        return Vec::new();
    };
    let court = map_points(
        &h_inv,
        &[
            (-COURT_HALF_WIDTH, 0.0),
            (COURT_HALF_WIDTH, 0.0),
            (COURT_HALF_WIDTH, COURT_LENGTH),
            (-COURT_HALF_WIDTH, COURT_LENGTH),
        ],
    );
    let quad: [(f64, f64); 4] = [court[0], court[1], court[2], court[3]];
    let expanded = scaled_quad(&quad, 1.18);
    let shrunk = scaled_quad(&quad, 0.9);
    let team_at = |t: f64| -> String {
        if switch_half && duration > 0.0 && t >= duration / 2.0 {
            other_team(attacking).to_string()
        } else {
            attacking.to_string()
        }
    };
    let mut events = Vec::new();
    let mut mk = |kind: &str, track: &PxTrack, frame: i64, x: f64, y: f64, detail: &str| {
        let t = round_n((frame as f64 / fps).max(0.0), 2);
        let t_end = round_n(t + 1.0, 2);
        let (q, clock) = match q_bounds {
            Some(b) if !b.is_empty() => quarter_at(t, b, quarters),
            _ => quarter_clock(t, q_seconds, quarters),
        };
        let team = track.team.clone().unwrap_or_else(|| team_at(t));
        let (cx, cz) = cam.court_at(x, y, 0.0);
        events.push(json!({
            "id": "",
            "type": "action",
            "kind": kind,
            "t": t,
            "tEnd": t_end,
            "q": q,
            "clock": round_n(clock, 1),
            "team": team,
            "player": format!("{team}-t{}", track.id),
            "playerLabel": format!("{team} t{}", track.id),
            "shooterTrack": track.id,
            "detail": detail,
            "confidence": 0.45,
            "scoreAfter": {"home": 0, "away": 0},
            "courtX": round_n(cx, 2),
            "courtZ": round_n(cz, 2),
        }));
    };
    for track in tracks {
        if track.frames.len() < 8 {
            continue;
        }
        let t0 = track.frames[0] as f64 / fps;
        let t1 = *track.frames.last().unwrap() as f64 / fps;
        if t1 - t0 < 2.0 {
            continue;
        }
        let (fx, fy) = (track.xs[0], track.ys[0]);
        if t0 > 1.5 && point_in_quad(fx, fy, &expanded) && !point_in_quad(fx, fy, &shrunk) {
            mk(
                "cambio_entrada",
                track,
                track.frames[0],
                fx,
                fy,
                "Entra en pista",
            );
        }
        let (lx, ly) = (*track.xs.last().unwrap(), *track.ys.last().unwrap());
        if t1 < duration - 1.5
            && point_in_quad(lx, ly, &expanded)
            && !point_in_quad(lx, ly, &shrunk)
        {
            mk(
                "cambio_salida",
                track,
                *track.frames.last().unwrap(),
                lx,
                ly,
                "Sale de pista",
            );
        }
    }
    events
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
    if config.get("pipeline").and_then(|v| v.as_str()) == Some("fusion") {
        return crate::match_fusion::process_match_fusion(
            input_path,
            out_dir,
            config,
            progress,
            on_partial,
        );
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
        _ => {
            return Err(anyhow!(
                "Falta la calibración: marca el aro y las 4 esquinas de la pintura"
            ))
        }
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
    let duration0 = if orig_frames > 0 {
        orig_frames as f64 / fps
    } else {
        0.0
    };

    let max_scan_width = config
        .get("maxScanWidth")
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(1280)
        .max(2) as usize;

    let reporter = Reporter {
        cell: std::cell::RefCell::new(progress.take()),
    };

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
        let t_start = std::time::Instant::now();
        let stride = config
            .get("stride")
            .and_then(|v| v.as_i64())
            .unwrap_or(3)
            .max(1);
        let scan_width = config
            .get("scanWidth")
            .and_then(|v| v.as_i64())
            .unwrap_or(960)
            .max(1) as usize;
        let mut rim_r = if let Some(ru) = rim_cfg.radius_u {
            ru * work_w as f64
        } else if let Some(rp) = rim_cfg.radius_px {
            rp * (work_w as f64 / orig_w as f64)
        } else {
            config
                .get("rimRadiusFrac")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.045)
                * work_w as f64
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
        // shortcut: SHOTCOACH_NO_TRANSCODE=1 skips the full re-encode;
        // track/scan samplers scale on decode from the original. Upgrade:
        // drop the gate once clip validation shows identical output.
        if tracking && downscaled && std::env::var_os("SHOTCOACH_NO_TRANSCODE").is_none() {
            reporter.call("scan", 0.0, "Creando copia de trabajo");
            transcode_scale(input_path, &work_file, work_w, work_h, hwaccel)?;
            work_path = work_file.clone();
        }
        crate::diag::log(format_args!(
            "[perf] cumulative after transcode: {:.1}s",
            t_start.elapsed().as_secs_f64()
        ));
        let scan_w = work_w.min(scan_width);
        let scan_h = if scan_w == work_w {
            work_h
        } else {
            ((work_h as f64 * scan_w as f64 / work_w as f64).round() as usize).max(1)
        };

        let mut teams = build_teams(config);
        let mut attacking = config
            .get("attackingTeam")
            .and_then(|v| v.as_str())
            .unwrap_or("home")
            .to_lowercase();
        if attacking != "home" && attacking != "away" {
            attacking = "home".to_string();
        }
        let switch_half = config
            .get("switchAtHalf")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let quarters = config
            .get("quarters")
            .and_then(|v| v.as_i64())
            .unwrap_or(4)
            .max(1);
        let q_seconds_cfg = config
            .get("quarterSeconds")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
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
        let competition = config
            .get("competition")
            .and_then(|v| v.as_str())
            .unwrap_or("Partido")
            .to_string();
        let venue = config
            .get("venue")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut chunk_seconds = config
            .get("chunkSeconds")
            .and_then(|v| v.as_f64())
            .unwrap_or(45.0);
        if chunk_seconds <= 0.0 {
            chunk_seconds = 45.0;
        }
        let total_duration = if duration0 > 0.0 {
            duration0
        } else {
            1.0 / fps
        };
        chunk_seconds = chunk_seconds.max(total_duration / 2000.0);
        let num_chunks = ((total_duration / chunk_seconds).ceil() as usize).max(1);
        let chunk_frames = (chunk_seconds * fps).max(1.0);

        let scan_base = if tracking && downscaled { 0.1 } else { 0.0 };
        let scan_span = 1.0 - scan_base;
        reporter.call("scan", scan_base, "Detectando el balón");

        let mut frame_map: Option<HashMap<i64, Mat3>> = None;
        let mut ref_tracker: Option<RefTracker> = None;
        let mut raw_details: Vec<(i64, Vec<RawPersonObs>)> = Vec::new();
        let mut live_points: Vec<Point3> = Vec::new();
        let mut rim_points: Vec<(i64, Vec<(f64, f64, f64)>)> = Vec::new();
        let mut camera_meta = json!({"mode": "fixed"});
        if tracking {
            let ref_frame_cfg = config.get("refFrame").and_then(|v| v.as_i64());
            let ref_frame = if let Some(rf) = ref_frame_cfg {
                rf
            } else {
                let ref_time = config
                    .get("refTime")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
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
            // PTZ motion is continuous: sample the homography densely enough
            // that neighbouring samples differ by a small pan/zoom, otherwise
            // the f2f chain breaks and any interpolation between distant
            // samples deforms the ball track. Cap at 8 scan strides
            // (measured: homography coverage and shot accuracy hold on the
            // PTZ clips while tracking cost drops ~3x).
            let track_stride = config
                .get("trackStride")
                .and_then(|v| v.as_i64())
                .unwrap_or(stride)
                .clamp(stride, stride * 8);
            let track_width = config
                .get("trackWidth")
                .and_then(|v| v.as_i64())
                // 420 is the measured value on the PTZ clips (640 wastes
                // ~40% of tracking time; 320 loses shots and assignments).
                .unwrap_or(420)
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
                    reporter.call(
                        "scan",
                        scan_base + 0.22 * scan_span * f,
                        "Siguiendo la cámara",
                    );
                }),
            )?;
            // Forward homographies (reference -> current, work coords),
            // already median-smoothed in track_camera. Between samples we
            // interpolate corner positions, never matrix entries: entrywise
            // lerp of homographies with different scales shears the image
            // and was destroying shot parabolas.
            let mut tracked_fwd: Vec<(i64, Mat3)> = track
                .homographies
                .iter()
                .map(|(fi, hm)| (*fi, *hm))
                .collect();
            tracked_fwd.sort_by_key(|(fi, _)| *fi);
            let mut tracked_inv: Vec<(i64, Mat3)> = tracked_fwd
                .iter()
                .filter_map(|(fi, hm)| invert_h(hm).map(|inv| (*fi, inv)))
                .collect();
            tracked_inv.sort_by_key(|(fi, _)| *fi);
            let mut fmap: HashMap<i64, Mat3> = HashMap::new();
            let ref_corners: [(f64, f64); 4] = [
                (0.0, 0.0),
                (work_w as f64, 0.0),
                (work_w as f64, work_h as f64),
                (0.0, work_h as f64),
            ];
            let corners_of = |hm: &Mat3| -> [(f64, f64); 4] {
                let pts = map_points(hm, &ref_corners);
                [pts[0], pts[1], pts[2], pts[3]]
            };
            // Fill the whole sampling grid. Frames inside a tracked span are
            // interpolated in corner space; short gaps are bridged by holding
            // the nearest valid homography so the scan does not drop the ball
            // while the camera briefly loses the floor. Holes longer than
            // `max_hold_frames` are still dropped: extrapolating a pan is
            // worse than losing frames.
            let max_hold = config
                .get("trackMaxHold")
                .and_then(|v| v.as_i64())
                .unwrap_or(4)
                .max(0)
                * track_stride;
            if !tracked_fwd.is_empty() {
                let fwd_inv: HashMap<i64, Mat3> = tracked_inv.iter().cloned().collect();
                let total_f = orig_frames.max(1);
                let mut cursor = 0usize;
                let mut idx = 0i64;
                while idx < total_f {
                    while cursor + 1 < tracked_fwd.len() && tracked_fwd[cursor + 1].0 <= idx {
                        cursor += 1;
                    }
                    let (i0, h0) = &tracked_fwd[cursor];
                    if *i0 == idx {
                        if let Some(inv) = fwd_inv.get(&idx) {
                            fmap.insert(idx, *inv);
                        }
                    } else if cursor + 1 < tracked_fwd.len() && *i0 < idx {
                        let (i1, h1) = &tracked_fwd[cursor + 1];
                        let span = (*i1 - *i0).max(1) as f64;
                        let fr = (idx - *i0) as f64 / span;
                        let c0 = corners_of(h0);
                        let c1 = corners_of(h1);
                        let mut dst = [(0.0f64, 0.0f64); 4];
                        for c in 0..4 {
                            dst[c] = (
                                c0[c].0 + (c1[c].0 - c0[c].0) * fr,
                                c0[c].1 + (c1[c].1 - c0[c].1) * fr,
                            );
                        }
                        if let Some(hf) = perspective_transform(&ref_corners, &dst) {
                            if let Some(inv) = invert_h(&hf) {
                                fmap.insert(idx, inv);
                            }
                        }
                    } else if idx > *i0 && idx - *i0 <= max_hold {
                        if let Some(inv) = fwd_inv.get(i0) {
                            fmap.insert(idx, *inv);
                        }
                    } else if idx < *i0 && *i0 - idx <= max_hold {
                        if let Some(inv) = fwd_inv.get(i0) {
                            fmap.insert(idx, *inv);
                        }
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
                &format!(
                    "Cámara seguida en el {}% de los fotogramas",
                    (track.coverage * 100.0).round()
                ),
            );
        }

        crate::diag::log(format_args!(
            "[perf] cumulative after track_camera: {:.1}s",
            t_start.elapsed().as_secs_f64()
        ));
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
            let mut on_chunk = |k: usize,
                                chunk_points: Vec<Point3>,
                                last_frame: i64,
                                chunk_eof: bool| {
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
                    let run_ended =
                        !is_last || eof || (last_scanned - run[run.len() - 1].0 > max_gap);
                    let wins =
                        if windows_by_run[ri].is_none() || windows_len_by_run[ri] != run.len() {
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
                        let cand = evaluate_window(run, a, b, fps, &mut cam, dt_mid, dt_max)
                            .or_else(|| {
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
                let chunk_frac = if eof {
                    1.0
                } else {
                    (k + 1) as f64 / num_chunks as f64
                };
                let scan_frac = scan_base + scan_span * chunk_frac;
                let mut kept = dedupe_candidates(&cached_candidates, fps);
                if kept.is_empty()
                    && config
                        .get("fallback2d")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                {
                    kept = detect_shots_2d(
                        &runs_list, fps, &mut cam, &rim_cfg, rim_r, work_w, work_h, 1,
                    );
                    if let (Some(c2), Some(r2)) = (cam2.as_mut(), rim2_cfg.as_ref()) {
                        kept.extend(detect_shots_2d(
                            &runs_list, fps, c2, r2, rim2_r, work_w, work_h, 2,
                        ));
                        kept = dedupe_candidates(&kept, fps);
                    }
                }
                let mut events = build_events(
                    &kept,
                    fps,
                    q_seconds,
                    quarters,
                    &attacking,
                    switch_half,
                    duration0,
                    work_h,
                    q_bounds.as_deref(),
                );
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
                reporter.call(
                    "scan",
                    scan_frac,
                    &format!("Tramo {}/{} · {} tiros", k + 1, num_chunks, shots),
                );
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
                Some(&mut live_points),
                Some(&mut rim_points),
                &mut on_chunk,
            )?;
        }

        crate::diag::log(format_args!(
            "[perf] cumulative after scan_chunks: {:.1}s",
            t_start.elapsed().as_secs_f64()
        ));
        let mut player_tracks = track_persons_px(&raw_details, fps, work_w as f64);
        cluster_px_tracks(&mut player_tracks);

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
                out.push(PersonObs {
                    x: cx_,
                    z: cz_,
                    hue: p.hue,
                    conf: p.conf,
                });
            }
            if !out.is_empty() {
                details_sink.push((fi, out));
            }
        }

        if orig_frames <= 0 {
            orig_frames = (last_scanned + 1).max(0);
            let duration = if fps > 0.0 {
                orig_frames as f64 / fps
            } else {
                0.0
            };
            if q_seconds_cfg <= 0.0 {
                q_seconds = ((duration.max(1.0)) / quarters as f64).ceil().max(1.0);
            }
        }
        let duration = if orig_frames > 0 {
            orig_frames as f64 / fps
        } else {
            duration0
        };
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
                reporter.call(
                    "flights",
                    (i + 1) as f64 / final_windows.len() as f64,
                    "Evaluando vuelos",
                );
                c
            };
            if let Some(mut c) = cand {
                c["_order"] = json!(order_i);
                final_candidates.push(c);
            }
        }
        reporter.call(
            "flights",
            1.0,
            &format!("{} vuelos hacia el aro", final_candidates.len()),
        );
        reporter.call("shots", 0.0, "Clasificando tiros");
        let mut kept = dedupe_candidates(&final_candidates, fps);
        if config
            .get("fallback2d")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            // Merge 2D fallback candidates even when 3D accepted some: the
            // 3D path rejects real shots the 2D opening test still catches.
            let n_3d = kept.len();
            let mut merged = kept;
            merged.extend(detect_shots_2d(
                &runs_list, fps, &mut cam, &rim_cfg, rim_r, work_w, work_h, 1,
            ));
            if let (Some(c2), Some(r2)) = (cam2.as_mut(), rim2_cfg.as_ref()) {
                merged.extend(detect_shots_2d(
                    &runs_list, fps, c2, r2, rim2_r, work_w, work_h, 2,
                ));
            }
            kept = dedupe_candidates(&merged, fps);
            crate::diag::bump_n("f2d:merged_extra", kept.len().saturating_sub(n_3d));
        }
        // PTZ live classification: flights in the moving frame against the
        // rim tracked live. Merged with the 3D/2D candidates (deduped)
        // when it finds any; the older paths remain as extra sources.
        let live_on = tracking
            && config
                .get("liveClassify")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
        if live_on {
            if let Some(fm) = frame_map.as_ref() {
                let live_runs = runs(&live_points, max_gap);
                if crate::diag::enabled() {
                    for &(frame, x, y) in &live_points {
                        crate::diag::log(format_args!(
                            "live ball t={:.3} x={:.1} y={:.1}", frame as f64 / fps, x, y
                        ));
                    }
                }
                let rim_cands: HashMap<i64, Vec<(f64, f64, f64)>> =
                    rim_points.iter().cloned().collect();
                let live_cands = classify_live_shots(
                    &live_runs,
                    fps,
                    work_w,
                    work_h,
                    fm,
                    &rim_cands,
                    &rim_cfg,
                    rim_r,
                    rim2_cfg.as_ref().map(|r| (r, rim2_r)),
                    &mut cam,
                    &mut cam2,
                );
                if live_cands.is_empty() {
                    crate::diag::bump("live:empty_keep_old");
                } else {
                    // Merge, don't replace: the 3D/2D paths have physical
                    // gates the live path lacks, and live wins duplicates
                    // only via dedupe's closest-approach preference.
                    crate::diag::bump("live:merged");
                    let n_old = kept.len();
                    kept.extend(live_cands);
                    kept = dedupe_candidates(&kept, fps);
                    crate::diag::bump_n("live:merged_extra", kept.len().saturating_sub(n_old));
                }
            }
        }
        assign_shooters(
            &mut kept,
            &mut player_tracks,
            fps,
            work_w as f64,
            &attacking,
            switch_half,
            duration,
            &mut cam,
            &mut cam2,
        );
        let mut events = build_events(
            &kept,
            fps,
            q_seconds,
            quarters,
            &attacking,
            switch_half,
            duration,
            work_h,
            q_bounds.as_deref(),
        );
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
            reporter.call(
                "metrics",
                0.5,
                &format!("{} acciones detectadas", actions.len()),
            );
        }
        events.extend(player_entry_events(
            &player_tracks,
            &mut cam,
            fps,
            q_seconds,
            quarters,
            &attacking,
            switch_half,
            duration,
            q_bounds.as_deref(),
        ));
        reporter.call("metrics", 0.0, "Calculando marcador y cuartos");
        let (score, qs) = score_events(&mut events, q_seconds, quarters);
        reporter.call("metrics", 1.0, "Métricas listas");
        crate::diag::log(format_args!(
            "[perf] cumulative after classify+metrics: {:.1}s",
            t_start.elapsed().as_secs_f64()
        ));
        reporter.call("write", 0.0, "Escribiendo match.json");
        // Discovered on-court players enter the roster under their track id
        // so the UI can name them; jersey numbers stay unknown (honest 0).
        for side in ["home", "away"] {
            let mut new_players: Vec<Value> = Vec::new();
            for t in &player_tracks {
                if t.team.as_deref() == Some(side) && (t.is_shooter || t.frames.len() >= 25) {
                    new_players.push(json!({
                        "id": format!("{side}-t{}", t.id),
                        "number": 0,
                        "name": format!("Pista t{}", t.id),
                        "position": "",
                        "starter": false,
                        "heightM": 1.9,
                    }));
                }
            }
            if let Some(roster) = teams
                .get_mut(side)
                .and_then(|t| t.get_mut("roster"))
                .and_then(|r| r.as_array_mut())
            {
                for p in new_players {
                    let pid = p["id"].as_str().unwrap_or("").to_string();
                    if !roster
                        .iter()
                        .any(|e| e["id"].as_str() == Some(pid.as_str()))
                    {
                        roster.push(p);
                    }
                }
            }
        }
        let mut final_ds = build_dataset(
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
        final_ds["playerTracks"] = json!(player_tracks
            .iter()
            .map(|t| json!({
                "id": t.id,
                "team": t.team,
                "cluster": t.cluster,
                "shooter": t.is_shooter,
                "startFrame": t.frames.first().copied(),
                "endFrame": t.frames.last().copied(),
                "samples": t.frames.len(),
            }))
            .collect::<Vec<Value>>());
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
