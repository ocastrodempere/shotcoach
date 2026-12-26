use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::guidance::RimEllipse;
use super::session::{ShotEvent, ShotOutcome};

pub const MITJA_BASELINE_V: f64 = 0.14;
pub const MITJA_HALFCOURT_V: f64 = 0.912;
pub const MITJA_SIDELINE_LEFT: f64 = 0.061;
pub const MITJA_SIDELINE_RIGHT: f64 = 0.933;
pub const MITJA_HOOP_U: f64 = (MITJA_SIDELINE_LEFT + MITJA_SIDELINE_RIGHT) / 2.0;
pub const MITJA_HOOP_V: f64 = 0.258;
pub const MITJA_IMAGE_ASPECT: f64 = 1448.0 / 1086.0;

const KEY_LEFT: f64 = 0.374;
const KEY_RIGHT: f64 = 0.622;
const KEY_BOTTOM: f64 = 0.552;
const WING_DIAGONAL_SLOPE: f64 = 0.95;
const THREE_POINT_CORNER_LEFT: f64 = 0.126;
const THREE_POINT_CORNER_RIGHT: f64 = 0.87;
const THREE_POINT_ARC_RX: f64 = 0.378;
const THREE_POINT_ARC_RY: f64 = 0.525;

pub const COURT_WIDTH_M: f64 = 15.0;
pub const HALF_COURT_FROM_RIM_M: f64 = 12.425;
pub const RIM_RADIUS_M: f64 = 0.225;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShootingZoneId {
    CornerL,
    WingLTop,
    PaintCenter,
    WingRTop,
    CornerR,
    WingLMid,
    MidCenter,
    WingRMid,
    ThreeL,
    ThreeC,
    ThreeR,
}

impl ShootingZoneId {
    pub fn as_str(&self) -> &'static str {
        match self {
            ShootingZoneId::CornerL => "corner_l",
            ShootingZoneId::WingLTop => "wing_l_top",
            ShootingZoneId::PaintCenter => "paint_center",
            ShootingZoneId::WingRTop => "wing_r_top",
            ShootingZoneId::CornerR => "corner_r",
            ShootingZoneId::WingLMid => "wing_l_mid",
            ShootingZoneId::MidCenter => "mid_center",
            ShootingZoneId::WingRMid => "wing_r_mid",
            ShootingZoneId::ThreeL => "three_l",
            ShootingZoneId::ThreeC => "three_c",
            ShootingZoneId::ThreeR => "three_r",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "corner_l" => ShootingZoneId::CornerL,
            "wing_l_top" => ShootingZoneId::WingLTop,
            "paint_center" => ShootingZoneId::PaintCenter,
            "wing_r_top" => ShootingZoneId::WingRTop,
            "corner_r" => ShootingZoneId::CornerR,
            "wing_l_mid" => ShootingZoneId::WingLMid,
            "mid_center" => ShootingZoneId::MidCenter,
            "wing_r_mid" => ShootingZoneId::WingRMid,
            "three_l" => ShootingZoneId::ThreeL,
            "three_c" => ShootingZoneId::ThreeC,
            "three_r" => ShootingZoneId::ThreeR,
            _ => return None,
        })
    }

    pub fn label(&self) -> &'static str {
        match self {
            ShootingZoneId::CornerL => "Triple cantonada esquerra",
            ShootingZoneId::WingLTop => "T2 cantonada esquerra",
            ShootingZoneId::PaintCenter => "Zona",
            ShootingZoneId::WingRTop => "T2 cantonada dreta",
            ShootingZoneId::CornerR => "Triple cantonada dreta",
            ShootingZoneId::WingLMid => "T2 45° esquerra",
            ShootingZoneId::MidCenter => "T2 central",
            ShootingZoneId::WingRMid => "T2 45° dreta",
            ShootingZoneId::ThreeL => "Triple 45° esquerra",
            ShootingZoneId::ThreeC => "Triple central",
            ShootingZoneId::ThreeR => "Triple 45° dreta",
        }
    }
}

impl std::fmt::Display for ShootingZoneId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub const ALL_ZONES: [ShootingZoneId; 11] = [
    ShootingZoneId::CornerL,
    ShootingZoneId::WingLTop,
    ShootingZoneId::PaintCenter,
    ShootingZoneId::WingRTop,
    ShootingZoneId::CornerR,
    ShootingZoneId::WingLMid,
    ShootingZoneId::MidCenter,
    ShootingZoneId::WingRMid,
    ShootingZoneId::ThreeL,
    ShootingZoneId::ThreeC,
    ShootingZoneId::ThreeR,
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CourtDisplayPoint {
    pub u: f64,
    pub v: f64,
}

pub fn clamp_to_court_display(u: f64, v: f64) -> CourtDisplayPoint {
    CourtDisplayPoint {
        u: u.clamp(MITJA_SIDELINE_LEFT, MITJA_SIDELINE_RIGHT),
        v: v.clamp(MITJA_BASELINE_V, MITJA_HALFCOURT_V),
    }
}

fn traced_arc_v(u: f64) -> f64 {
    let normalized = 1.0 - ((u - 0.5) / THREE_POINT_ARC_RX).powi(2);
    0.258 + THREE_POINT_ARC_RY * normalized.max(0.0).sqrt()
}

pub fn zone_id_at_court_display(u: f64, v: f64) -> ShootingZoneId {
    let corner_junction_v = traced_arc_v(THREE_POINT_CORNER_LEFT);
    if u < THREE_POINT_CORNER_LEFT {
        return if v <= corner_junction_v {
            ShootingZoneId::CornerL
        } else {
            ShootingZoneId::ThreeL
        };
    }
    if u > THREE_POINT_CORNER_RIGHT {
        return if v <= corner_junction_v {
            ShootingZoneId::CornerR
        } else {
            ShootingZoneId::ThreeR
        };
    }
    if v >= traced_arc_v(u) {
        return if u < KEY_LEFT {
            ShootingZoneId::ThreeL
        } else if u > KEY_RIGHT {
            ShootingZoneId::ThreeR
        } else {
            ShootingZoneId::ThreeC
        };
    }
    if (KEY_LEFT..=KEY_RIGHT).contains(&u) {
        return if v <= KEY_BOTTOM {
            ShootingZoneId::PaintCenter
        } else {
            ShootingZoneId::MidCenter
        };
    }
    let diagonal_v = MITJA_HOOP_V + WING_DIAGONAL_SLOPE * (u - MITJA_HOOP_U).abs();
    if v <= diagonal_v {
        if u < KEY_LEFT {
            ShootingZoneId::WingLTop
        } else {
            ShootingZoneId::WingRTop
        }
    } else if u < KEY_LEFT {
        ShootingZoneId::WingLMid
    } else {
        ShootingZoneId::WingRMid
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShootingZone {
    pub id: ShootingZoneId,
    pub label: &'static str,
    pub label_pos: CourtDisplayPoint,
}

fn compute_zone_label_positions() -> HashMap<ShootingZoneId, CourtDisplayPoint> {
    let mut samples: HashMap<ShootingZoneId, Vec<CourtDisplayPoint>> = HashMap::new();
    for id in ALL_ZONES {
        samples.insert(id, Vec::new());
    }
    let cols = 220;
    let rows = 160;
    for row in 0..rows {
        let v = MITJA_BASELINE_V
            + ((row as f64 + 0.5) / rows as f64) * (MITJA_HALFCOURT_V - MITJA_BASELINE_V);
        for col in 0..cols {
            let u = MITJA_SIDELINE_LEFT
                + ((col as f64 + 0.5) / cols as f64) * (MITJA_SIDELINE_RIGHT - MITJA_SIDELINE_LEFT);
            samples
                .get_mut(&zone_id_at_court_display(u, v))
                .unwrap()
                .push(CourtDisplayPoint { u, v });
        }
    }
    let mut out = HashMap::new();
    for id in ALL_ZONES {
        let points = &samples[&id];
        let mut cu = 0.0;
        let mut cv = 0.0;
        for p in points {
            cu += p.u;
            cv += p.v;
        }
        cu /= points.len() as f64;
        cv /= points.len() as f64;
        let mut best = points[0];
        let mut best_d = f64::INFINITY;
        for p in points {
            let d = (p.u - cu).powi(2) + (p.v - cv).powi(2);
            if d < best_d {
                best_d = d;
                best = *p;
            }
        }
        out.insert(id, best);
    }
    out
}

pub fn shooting_zones() -> &'static [ShootingZone] {
    static ZONES: OnceLock<Vec<ShootingZone>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let positions = compute_zone_label_positions();
        ALL_ZONES
            .iter()
            .map(|id| ShootingZone {
                id: *id,
                label: id.label(),
                label_pos: positions[id],
            })
            .collect()
    })
}

pub fn zone_fill_color(pct: Option<f64>) -> &'static str {
    match pct {
        None => "#64748b",
        Some(p) if p < 50.0 => "#ab261d",
        Some(p) if p <= 70.0 => "#f2bf56",
        Some(_) => "#56973b",
    }
}

pub fn zone_text_color(pct: Option<f64>) -> &'static str {
    match pct {
        Some(p) if (50.0..=70.0).contains(&p) => "#1f2937",
        _ => "#ffffff",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneStats {
    pub made: usize,
    pub attempted: usize,
    pub pct: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistancePresetId {
    Ft,
    Three,
    Half,
    Custom,
}

impl DistancePresetId {
    pub fn as_str(&self) -> &'static str {
        match self {
            DistancePresetId::Ft => "ft",
            DistancePresetId::Three => "three",
            DistancePresetId::Half => "half",
            DistancePresetId::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DistancePreset {
    pub id: DistancePresetId,
    pub label: &'static str,
    pub distance_m: f64,
}

pub const DISTANCE_PRESETS: [DistancePreset; 4] = [
    DistancePreset {
        id: DistancePresetId::Ft,
        label: "Tir lliure",
        distance_m: 4.6,
    },
    DistancePreset {
        id: DistancePresetId::Three,
        label: "Línia de 3",
        distance_m: 6.75,
    },
    DistancePreset {
        id: DistancePresetId::Half,
        label: "Mig camp",
        distance_m: 12.4,
    },
    DistancePreset {
        id: DistancePresetId::Custom,
        label: "Altra distància",
        distance_m: 0.0,
    },
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotMapCalibration {
    pub reference_shot_id: Option<String>,
    pub reference_distance_m: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReleasePoint {
    pub x: f64,
    pub y: f64,
}

pub fn release_point_from_event(event: &ShotEvent) -> Option<ReleasePoint> {
    let x = event.release_x?;
    let y = event.release_y?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some(ReleasePoint { x, y })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedShot {
    pub u: f64,
    pub v: f64,
    pub distance_m: f64,
    pub lateral_m: f64,
    pub calibrated: bool,
}

const THREE_POINT_DISTANCE_M: f64 = 6.75;
const HALF_COURT_DISTANCE_M: f64 = 12.4;

fn is_three_region(u: f64, v: f64) -> bool {
    if u < THREE_POINT_CORNER_LEFT || u > THREE_POINT_CORNER_RIGHT {
        return true;
    }
    v >= traced_arc_v(u)
}

fn polar_to_court_display(distance_m: f64, lateral_m: f64) -> CourtDisplayPoint {
    let radius = (distance_m * distance_m + lateral_m * lateral_m).sqrt();
    if radius < 1e-4 {
        return CourtDisplayPoint {
            u: MITJA_HOOP_U,
            v: MITJA_HOOP_V,
        };
    }
    let theta = lateral_m.atan2(distance_m);
    let dir_u = theta.sin();
    let dir_v = theta.cos();
    let rim_u = MITJA_HOOP_U;
    let rim_v = MITJA_HOOP_V;

    let max_t = 2.0;
    let step = 0.004;
    let mut prev_t = 0.0;
    let mut boundary_t = -1.0;
    let mut t = step;
    while t <= max_t {
        let u = rim_u + dir_u * t;
        let v = rim_v + dir_v * t;
        if u < MITJA_SIDELINE_LEFT
            || u > MITJA_SIDELINE_RIGHT
            || v < MITJA_BASELINE_V
            || v > MITJA_HALFCOURT_V
        {
            boundary_t = prev_t;
            break;
        }
        if is_three_region(u, v) {
            let mut lo = prev_t;
            let mut hi = t;
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                if is_three_region(rim_u + dir_u * mid, rim_v + dir_v * mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            boundary_t = hi;
            break;
        }
        prev_t = t;
        t += step;
    }
    if boundary_t < 0.0 {
        boundary_t = prev_t;
    }
    let boundary_u = rim_u + dir_u * boundary_t;
    let boundary_v = rim_v + dir_v * boundary_t;

    let mut edge_candidates: Vec<f64> = Vec::new();
    if dir_u.abs() > 1e-9 {
        for u_edge in [MITJA_SIDELINE_LEFT, MITJA_SIDELINE_RIGHT] {
            let tt = (u_edge - rim_u) / dir_u;
            if tt > 0.0 {
                let v = rim_v + dir_v * tt;
                if (MITJA_BASELINE_V..=MITJA_HALFCOURT_V).contains(&v) {
                    edge_candidates.push(tt);
                }
            }
        }
    }
    if dir_v.abs() > 1e-9 {
        for v_edge in [MITJA_BASELINE_V, MITJA_HALFCOURT_V] {
            let tt = (v_edge - rim_v) / dir_v;
            if tt > 0.0 {
                let u = rim_u + dir_u * tt;
                if (MITJA_SIDELINE_LEFT..=MITJA_SIDELINE_RIGHT).contains(&u) {
                    edge_candidates.push(tt);
                }
            }
        }
    }
    let outer_t = edge_candidates
        .iter()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let outer_t = if outer_t.is_finite() { outer_t } else { max_t };
    let outer_u = rim_u + dir_u * outer_t;
    let outer_v = rim_v + dir_v * outer_t;

    let (u, v) = if radius <= THREE_POINT_DISTANCE_M {
        let k = radius / THREE_POINT_DISTANCE_M;
        (
            rim_u + (boundary_u - rim_u) * k,
            rim_v + (boundary_v - rim_v) * k,
        )
    } else {
        let span = (HALF_COURT_DISTANCE_M - THREE_POINT_DISTANCE_M).max(0.1);
        let tau = ((radius - THREE_POINT_DISTANCE_M) / span).min(1.0);
        (
            boundary_u + (outer_u - boundary_u) * tau,
            boundary_v + (outer_v - boundary_v) * tau,
        )
    };
    clamp_to_court_display(u, v)
}

pub fn project_to_court(
    release: ReleasePoint,
    rim: &RimEllipse,
    frame_aspect: f64,
    reference: Option<ReleasePoint>,
    reference_distance_m: f64,
) -> ProjectedShot {
    let aspect = if frame_aspect > 0.0 {
        frame_aspect
    } else {
        16.0 / 9.0
    };
    let dx = release.x - rim.cx;
    let dy_w = (release.y - rim.cy) / aspect;

    let mut distance_m;
    let mut lateral_m = 0.0;
    let mut calibrated = false;

    if let Some(reference) = reference {
        if reference_distance_m > 0.0 {
            let rdx = reference.x - rim.cx;
            let rdy_w = (reference.y - rim.cy) / aspect;
            let ref_len = (rdx * rdx + rdy_w * rdy_w).sqrt();
            if ref_len > 1e-5 {
                let ux = rdx / ref_len;
                let uy = rdy_w / ref_len;
                let scale = reference_distance_m / ref_len;
                distance_m = (dx * ux + dy_w * uy) * scale;
                lateral_m = (dx * uy - dy_w * ux) * scale;
                calibrated = true;
            } else {
                distance_m = (dx * dx + dy_w * dy_w).sqrt() * (RIM_RADIUS_M / rim.rx.max(1e-5));
            }
        } else {
            let scale = RIM_RADIUS_M / rim.rx.max(1e-5);
            distance_m = (dx * dx + dy_w * dy_w).sqrt() * scale;
        }
    } else {
        let scale = RIM_RADIUS_M / rim.rx.max(1e-5);
        distance_m = (dx * dx + dy_w * dy_w).sqrt() * scale;
    }
    distance_m = distance_m.max(0.0);
    let placed = polar_to_court_display(distance_m, lateral_m);
    ProjectedShot {
        u: placed.u,
        v: placed.v,
        distance_m,
        lateral_m,
        calibrated,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MappedShot {
    pub event: ShotEvent,
    pub outcome: ShotOutcome,
    pub u: f64,
    pub v: f64,
    pub zone_id: ShootingZoneId,
    pub distance_m: f64,
    pub lateral_m: f64,
    pub calibrated: bool,
    pub manual_placement: bool,
}

pub fn build_shot_map(
    events: &[ShotEvent],
    rim: Option<&RimEllipse>,
    frame_aspect: f64,
    calibration: &ShotMapCalibration,
    overrides: &HashMap<String, CourtDisplayPoint>,
) -> Vec<MappedShot> {
    let Some(rim) = rim else {
        return Vec::new();
    };
    if rim.rx <= 0.0 || rim.ry <= 0.0 {
        return Vec::new();
    }
    let reference_event = calibration
        .reference_shot_id
        .as_ref()
        .and_then(|id| events.iter().find(|e| &e.id == id));
    let reference = reference_event.and_then(release_point_from_event);
    let mut mapped = Vec::new();
    for event in events {
        let Some(release) = release_point_from_event(event) else {
            continue;
        };
        let position = if let Some(override_pt) = overrides.get(&event.id) {
            let clamped = clamp_to_court_display(override_pt.u, override_pt.v);
            ProjectedShot {
                u: clamped.u,
                v: clamped.v,
                distance_m: (((clamped.v - MITJA_HOOP_V) / (MITJA_HALFCOURT_V - MITJA_HOOP_V))
                    * HALF_COURT_FROM_RIM_M)
                    .max(0.0),
                lateral_m: ((clamped.u - MITJA_HOOP_U) / (MITJA_SIDELINE_RIGHT - MITJA_SIDELINE_LEFT))
                    * COURT_WIDTH_M,
                calibrated: reference.is_some() && calibration.reference_distance_m > 0.0,
            }
        } else {
            let ref_for_projection = if calibration.reference_distance_m > 0.0 {
                reference
            } else {
                None
            };
            project_to_court(
                release,
                rim,
                frame_aspect,
                ref_for_projection,
                calibration.reference_distance_m,
            )
        };
        mapped.push(MappedShot {
            event: event.clone(),
            outcome: event.outcome,
            u: position.u,
            v: position.v,
            zone_id: zone_id_at_court_display(position.u, position.v),
            distance_m: position.distance_m,
            lateral_m: position.lateral_m,
            calibrated: position.calibrated,
            manual_placement: overrides.contains_key(&event.id),
        });
    }
    mapped
}

pub fn compute_zone_stats(shots: &[MappedShot]) -> HashMap<ShootingZoneId, ZoneStats> {
    let mut stats: HashMap<ShootingZoneId, ZoneStats> = ALL_ZONES
        .iter()
        .map(|id| {
            (
                *id,
                ZoneStats {
                    made: 0,
                    attempted: 0,
                    pct: None,
                },
            )
        })
        .collect();
    for shot in shots {
        let zone = stats.get_mut(&shot.zone_id).unwrap();
        zone.attempted += 1;
        if shot.outcome == ShotOutcome::Made {
            zone.made += 1;
        }
    }
    for zone in stats.values_mut() {
        zone.pct = if zone.attempted == 0 {
            None
        } else {
            Some((zone.made as f64 / zone.attempted as f64) * 100.0)
        };
    }
    stats
}

fn format_ca_number(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let s = format!("{:.2}", rounded);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

pub fn calibration_label(calibration: &ShotMapCalibration, events: &[ShotEvent]) -> String {
    let reference_event = calibration
        .reference_shot_id
        .as_ref()
        .and_then(|id| events.iter().find(|e| &e.id == id));
    if let Some(reference_event) = reference_event {
        if calibration.reference_distance_m > 0.0 {
            let index = events
                .iter()
                .position(|e| e.id == reference_event.id)
                .map(|i| i + 1)
                .unwrap_or(0);
            return format!(
                "Calibrat amb el tir {} a {} m",
                index,
                format_ca_number(calibration.reference_distance_m)
            );
        }
    }
    "Calibratge orientatiu (mida del cèrcol)".to_string()
}
