//! 3D court geometry: camera, perspective projection, shot positions and
//! parabola arcs. Pure math so it can be tested natively.

use super::analytics::{MatchEvent, Side};
use super::court::{team_hoop_z, CORNER_X, FULL_COURT_LENGTH, HOOP_Z, OPPOSITE_HOOP_Z, THREE_RADIUS};

pub const HOOP_Y: f64 = 3.05;
pub const RIM_R: f64 = 0.225;
pub const HALF_W: f64 = 7.5;
pub const LEN: f64 = FULL_COURT_LENGTH;
pub const HALF_LEN: f64 = LEN / 2.0;
pub const FT_R: f64 = 1.8;
pub const THREE_R: f64 = THREE_RADIUS;
pub const HOOP_U: f64 = 0.497;
pub const HOME_HOOP_Z: f64 = HOOP_Z;
pub const AWAY_HOOP_Z: f64 = OPPOSITE_HOOP_Z;

pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.min(b).max(a)
}

pub fn rad(d: f64) -> f64 {
    d * std::f64::consts::PI / 180.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Vec3 { x, y, z }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CamState {
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub tx: f64,
    pub ty: f64,
    pub tz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CamPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proj {
    pub x: f64,
    pub y: f64,
    pub s: f64,
}

pub struct View3D {
    pub pos: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub fwd: Vec3,
    pub f: f64,
    pub w: f64,
    pub h: f64,
}

impl View3D {
    pub fn to_cam(&self, p: Vec3) -> CamPoint {
        let dx = p.x - self.pos.x;
        let dy = p.y - self.pos.y;
        let dz = p.z - self.pos.z;
        CamPoint {
            x: dx * self.right.x + dy * self.right.y + dz * self.right.z,
            y: dx * self.up.x + dy * self.up.y + dz * self.up.z,
            z: dx * self.fwd.x + dy * self.fwd.y + dz * self.fwd.z,
        }
    }

    pub fn proj_cam(&self, c: CamPoint) -> Proj {
        Proj {
            x: self.w / 2.0 + (c.x / c.z) * self.f,
            y: self.h / 2.0 - (c.y / c.z) * self.f,
            s: self.f / c.z,
        }
    }

    pub fn project(&self, p: Vec3) -> Option<Proj> {
        let c = self.to_cam(p);
        if c.z > 0.1 {
            Some(self.proj_cam(c))
        } else {
            None
        }
    }
}

pub fn build_view(cam: &CamState, w: f64, h: f64, fov_deg: f64) -> View3D {
    let cp = cam.pitch.cos();
    let sp = cam.pitch.sin();
    let cy = cam.yaw.cos();
    let sy = cam.yaw.sin();
    let pos = Vec3::new(
        cam.tx + cam.dist * cp * sy,
        cam.ty + cam.dist * sp,
        cam.tz + cam.dist * cp * cy,
    );
    let fl = ((cam.tx - pos.x).powi(2) + (cam.ty - pos.y).powi(2) + (cam.tz - pos.z).powi(2)).sqrt();
    let fl = if fl == 0.0 { 1.0 } else { fl };
    let fwd = Vec3::new(
        (cam.tx - pos.x) / fl,
        (cam.ty - pos.y) / fl,
        (cam.tz - pos.z) / fl,
    );
    let rl = ((-fwd.z).powi(2) + fwd.x.powi(2)).sqrt();
    let rl = if rl == 0.0 { 1.0 } else { rl };
    let right = Vec3::new(-fwd.z / rl, 0.0, fwd.x / rl);
    let up = Vec3::new(
        right.y * fwd.z - right.z * fwd.y,
        right.z * fwd.x - right.x * fwd.z,
        right.x * fwd.y - right.y * fwd.x,
    );
    let f = h / 2.0 / (fov_deg * std::f64::consts::PI / 360.0).tan();
    View3D {
        pos,
        right,
        up,
        fwd,
        f,
        w,
        h,
    }
}

fn raw_shot_court_3d(shot: &MatchEvent) -> (f64, f64) {
    if let (Some(x), Some(z)) = (shot.court_x, shot.court_z) {
        return (x, z);
    }
    let d = shot.distance_m();
    let u = shot.u.unwrap_or(HOOP_U);
    let theta;
    match shot.zone() {
        "ft" => return (0.0, HOOP_Z + 4.6),
        "corner_l" => {
            return (
                -CORNER_X,
                HOOP_Z + (d * d - CORNER_X * CORNER_X).max(0.3).sqrt(),
            )
        }
        "corner_r" => {
            return (
                CORNER_X,
                HOOP_Z + (d * d - CORNER_X * CORNER_X).max(0.3).sqrt(),
            )
        }
        "paint_center" => theta = clamp((u - HOOP_U) / 0.124, -1.0, 1.0) * rad(62.0),
        "mid_center" => theta = clamp((u - HOOP_U) / 0.124, -1.0, 1.0) * rad(16.0),
        "wing_l_top" => theta = -rad(46.0 + clamp((0.374 - u) / 0.25, 0.0, 1.0) * 22.0),
        "wing_r_top" => theta = rad(46.0 + clamp((u - 0.622) / 0.25, 0.0, 1.0) * 22.0),
        "wing_l_mid" => theta = -rad(26.0 + clamp((0.374 - u) / 0.25, 0.0, 1.0) * 24.0),
        "wing_r_mid" => theta = rad(26.0 + clamp((u - 0.622) / 0.25, 0.0, 1.0) * 24.0),
        "three_l" => theta = -rad(26.0 + clamp((HOOP_U - u) / 0.32, 0.0, 1.0) * 28.0),
        "three_r" => theta = rad(26.0 + clamp((u - HOOP_U) / 0.32, 0.0, 1.0) * 28.0),
        _ => theta = clamp((u - HOOP_U) / 0.2, -1.0, 1.0) * rad(17.0),
    }
    (theta.sin() * d, HOOP_Z + theta.cos() * d)
}

/// Display position on the full court (metres): home shots stay on the
/// calibrated hoop; away shots are mirrored to the opposite hoop.
pub fn shot_court_3d(shot: &MatchEvent) -> (f64, f64) {
    let raw = raw_shot_court_3d(shot);
    if shot.team == Some(Side::Away) {
        (-raw.0, LEN - raw.1)
    } else {
        raw
    }
}

pub fn hoop_for_shot(shot: &MatchEvent) -> (f64, f64) {
    (0.0, team_hoop_z(shot.team.unwrap_or(Side::Home)))
}

fn raw_shot_target_3d(shot: &MatchEvent, raw_rel: (f64, f64)) -> (f64, f64) {
    if shot.is_made() {
        return (0.0, HOME_HOOP_Z);
    }
    if let (Some(x), Some(z)) = (shot.target_court_x, shot.target_court_z) {
        return (x, z);
    }
    let dx = raw_rel.0;
    let dz = raw_rel.1 - HOME_HOOP_Z;
    let len = (dx * dx + dz * dz).sqrt();
    let len = if len == 0.0 { 1.0 } else { len };
    let ux = dx / len;
    let uz = dz / len;
    let px = -uz;
    let pz = ux;
    let off = match shot.miss_type.as_deref() {
        Some("short") => 0.26,
        Some("long") => -0.26,
        Some("airball") => 0.62,
        Some("blocked") => 0.44,
        _ => 0.0,
    };
    let mut tx = ux * off;
    let mut tz = HOME_HOOP_Z + uz * off;
    match shot.miss_type.as_deref() {
        Some("left") => {
            tx += px * 0.24;
            tz += pz * 0.24;
        }
        Some("right") => {
            tx -= px * 0.24;
            tz -= pz * 0.24;
        }
        _ => {}
    }
    (tx, tz)
}

pub fn shot_target_3d(shot: &MatchEvent, display_rel: (f64, f64)) -> (f64, f64) {
    let raw_rel = if shot.team == Some(Side::Away) {
        (-display_rel.0, LEN - display_rel.1)
    } else {
        display_rel
    };
    let raw_tgt = raw_shot_target_3d(shot, raw_rel);
    if shot.team == Some(Side::Away) {
        (-raw_tgt.0, LEN - raw_tgt.1)
    } else {
        raw_tgt
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShotArc {
    pub p0: Vec3,
    pub p1: Vec3,
    pub a: f64,
    pub b: f64,
    pub d: f64,
}

impl ShotArc {
    pub fn at(&self, s: f64) -> Vec3 {
        let sd = s * self.d;
        Vec3::new(
            self.p0.x + (self.p1.x - self.p0.x) * s,
            self.p0.y + self.b * sd + self.a * sd * sd,
            self.p0.z + (self.p1.z - self.p0.z) * s,
        )
    }

    pub fn apex_s(&self) -> f64 {
        if self.a.abs() < 1e-12 {
            return 0.0;
        }
        clamp(-self.b / (2.0 * self.a) / self.d, 0.0, 1.0)
    }
}

pub fn shot_arc(shot: &MatchEvent, rel: (f64, f64), tgt: (f64, f64)) -> ShotArc {
    let para = shot.parabola();
    let h0 = para.release_height_m;
    let p0 = Vec3::new(rel.0, h0, rel.1);
    let p1 = Vec3::new(tgt.0, HOOP_Y, tgt.1);
    let d = ((p1.x - p0.x).powi(2) + (p1.z - p0.z).powi(2))
        .sqrt()
        .max(0.5);
    let tan = rad(para.entry_angle_deg).tan();
    let a = (h0 - HOOP_Y - d * tan) / (d * d);
    let b = -tan - 2.0 * a * d;
    ShotArc { p0, p1, a, b, d }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailMode {
    Lateral,
    Aro,
    Tv,
}

impl DetailMode {
    pub fn id(&self) -> &'static str {
        match self {
            DetailMode::Lateral => "lateral",
            DetailMode::Aro => "aro",
            DetailMode::Tv => "tv",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            DetailMode::Lateral => "Lateral",
            DetailMode::Aro => "Aro",
            DetailMode::Tv => "TV",
        }
    }

    pub fn from_id(s: &str) -> DetailMode {
        match s {
            "aro" => DetailMode::Aro,
            "tv" => DetailMode::Tv,
            _ => DetailMode::Lateral,
        }
    }
}

pub fn detail_cam(shot: &MatchEvent, mode: DetailMode) -> CamState {
    let rel = shot_court_3d(shot);
    let hoop = hoop_for_shot(shot);
    let phi = (rel.0 - hoop.0).atan2(rel.1 - hoop.1);
    let mx = (rel.0 + hoop.0) / 2.0;
    let mz = (rel.1 + hoop.1) / 2.0;
    let dist = 7.2 + shot.distance_m() * 0.62;
    let dir = if shot.team == Some(Side::Away) { -1.0 } else { 1.0 };
    match mode {
        DetailMode::Aro => CamState {
            yaw: phi,
            pitch: 0.24,
            dist: 8.6,
            tx: hoop.0,
            ty: 2.5,
            tz: hoop.1 + dir * 0.6,
        },
        DetailMode::Tv => CamState {
            yaw: phi + 0.55,
            pitch: 0.46,
            dist: dist * 0.95,
            tx: mx,
            ty: 2.4,
            tz: mz,
        },
        DetailMode::Lateral => CamState {
            yaw: phi + std::f64::consts::FRAC_PI_2,
            pitch: 0.16,
            dist,
            tx: mx,
            ty: 2.7,
            tz: mz,
        },
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CamPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub cam: CamState,
}

pub const FULL_COURT_PRESETS: [CamPreset; 4] = [
    CamPreset {
        id: "tv",
        label: "TV",
        cam: CamState { yaw: 0.32, pitch: 0.62, dist: 38.0, tx: -0.4, ty: 0.0, tz: 14.0 },
    },
    CamPreset {
        id: "aro",
        label: "Aro",
        cam: CamState { yaw: 0.18, pitch: 0.26, dist: 9.0, tx: 0.0, ty: 2.3, tz: 2.8 },
    },
    CamPreset {
        id: "lateral",
        label: "Lateral",
        cam: CamState { yaw: 1.5, pitch: 0.24, dist: 34.0, tx: 0.0, ty: 0.8, tz: 14.0 },
    },
    CamPreset {
        id: "cenital",
        label: "Cenital",
        cam: CamState { yaw: 0.0, pitch: 1.45, dist: 36.0, tx: 0.0, ty: 0.0, tz: 14.0 },
    },
];

pub const HALF_COURT_PRESETS: [CamPreset; 4] = [
    CamPreset {
        id: "tv",
        label: "TV",
        cam: CamState { yaw: 0.32, pitch: 0.68, dist: 26.0, tx: -0.4, ty: 0.0, tz: 7.0 },
    },
    CamPreset {
        id: "aro",
        label: "Aro",
        cam: CamState { yaw: 0.18, pitch: 0.26, dist: 9.0, tx: 0.0, ty: 2.3, tz: 2.8 },
    },
    CamPreset {
        id: "lateral",
        label: "Lateral",
        cam: CamState { yaw: 1.5, pitch: 0.22, dist: 21.5, tx: 0.0, ty: 0.8, tz: 5.6 },
    },
    CamPreset {
        id: "cenital",
        label: "Cenital",
        cam: CamState { yaw: 0.0, pitch: 1.45, dist: 26.0, tx: 0.0, ty: 0.0, tz: 6.4 },
    },
];

pub fn mirror_cam(cam: &CamState) -> CamState {
    CamState {
        yaw: std::f64::consts::PI - cam.yaw,
        tz: LEN - cam.tz,
        ..*cam
    }
}

pub fn presets_for(focus: &str) -> Vec<CamPreset> {
    match focus {
        "all" => FULL_COURT_PRESETS.to_vec(),
        "home" => HALF_COURT_PRESETS.to_vec(),
        _ => HALF_COURT_PRESETS
            .iter()
            .map(|p| CamPreset {
                id: p.id,
                label: p.label,
                cam: mirror_cam(&p.cam),
            })
            .collect(),
    }
}

pub fn shade_hex(hex: &str, amt: f64) -> String {
    let v = hex.trim_start_matches('#');
    let full = if v.len() == 3 {
        v.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        v.to_string()
    };
    if full.len() != 6 {
        return hex.to_string();
    }
    let Ok(num) = u32::from_str_radix(&full, 16) else {
        return hex.to_string();
    };
    let r = ((num >> 16) & 255) as f64;
    let g = ((num >> 8) & 255) as f64;
    let b = (num & 255) as f64;
    let mix = |c: f64| -> u8 {
        let target = if amt >= 0.0 { 255.0 } else { 0.0 };
        let k = amt.abs();
        (c + (target - c) * k).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(r), mix(g), mix(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::analytics::Parabola;
    use crate::logic::court::{corner_z, PAINT_HALF, PAINT_LEN};

    fn shot(team: Side, x: f64, z: f64) -> MatchEvent {
        MatchEvent {
            id: "s-001".to_string(),
            event_type: "shot".to_string(),
            team: Some(team),
            outcome: Some("made".to_string()),
            points: Some(2),
            court_x: Some(x),
            court_z: Some(z),
            distance_m: Some(((x * x) + (z - HOOP_Z).powi(2)).sqrt()),
            parabola: Some(Parabola {
                release_height_m: 2.0,
                entry_angle_deg: 45.0,
                target_distance_m: 5.0,
                apex_height_m: 3.5,
                flight_time_s: 1.0,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn build_view_projects_center_and_right() {
        let cam = CamState { yaw: 0.0, pitch: 0.0, dist: 10.0, tx: 0.0, ty: 0.0, tz: 0.0 };
        let view = build_view(&cam, 800.0, 600.0, 42.0);
        let center = view.project(Vec3::new(0.0, 0.0, 0.0)).unwrap();
        assert!((center.x - 400.0).abs() < 1e-6);
        assert!((center.y - 300.0).abs() < 1e-6);
        assert!((center.s - view.f / 10.0).abs() < 1e-9);
        let right = view.project(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        assert!(right.x > center.x);
        let up = view.project(Vec3::new(0.0, 1.0, 0.0)).unwrap();
        assert!(up.y < center.y);
        assert!(view.project(Vec3::new(0.0, 0.0, 20.0)).is_none());
    }

    #[test]
    fn away_shots_mirror_to_opposite_hoop() {
        let home = shot(Side::Home, 1.0, 3.0);
        assert_eq!(shot_court_3d(&home), (1.0, 3.0));
        let away = shot(Side::Away, 1.0, 3.0);
        assert_eq!(shot_court_3d(&away), (-1.0, LEN - 3.0));
        assert_eq!(hoop_for_shot(&home), (0.0, HOME_HOOP_Z));
        assert_eq!(hoop_for_shot(&away), (0.0, AWAY_HOOP_Z));
    }

    #[test]
    fn shot_arc_hits_release_and_rim() {
        let s = shot(Side::Home, 0.0, HOOP_Z + 5.0);
        let rel = shot_court_3d(&s);
        let tgt = shot_target_3d(&s, rel);
        assert_eq!(tgt, (0.0, HOME_HOOP_Z));
        let arc = shot_arc(&s, rel, tgt);
        let start = arc.at(0.0);
        assert!((start.x - rel.0).abs() < 1e-9);
        assert!((start.y - 2.0).abs() < 1e-9);
        assert!((start.z - rel.1).abs() < 1e-9);
        let end = arc.at(1.0);
        assert!((end.x - tgt.0).abs() < 1e-9);
        assert!((end.y - HOOP_Y).abs() < 1e-9);
        assert!((end.z - tgt.1).abs() < 1e-9);
        let apex = arc.at(arc.apex_s());
        assert!(apex.y > 2.0 && apex.y > HOOP_Y);
        assert!((apex.y - 4.0834).abs() < 0.01);
    }

    #[test]
    fn detail_cam_modes() {
        let s = shot(Side::Home, 0.0, HOOP_Z + 5.0);
        let lateral = detail_cam(&s, DetailMode::Lateral);
        assert!((lateral.yaw - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!((lateral.dist - (7.2 + 5.0 * 0.62)).abs() < 1e-9);
        assert!((lateral.tx - 0.0).abs() < 1e-9);
        assert!((lateral.tz - (HOOP_Z + 2.5)).abs() < 1e-9);
        assert!((lateral.ty - 2.7).abs() < 1e-9);
        let aro = detail_cam(&s, DetailMode::Aro);
        assert!((aro.yaw - 0.0).abs() < 1e-9);
        assert!((aro.dist - 8.6).abs() < 1e-9);
        assert!((aro.tz - (HOOP_Z + 0.6)).abs() < 1e-9);
        let tv = detail_cam(&s, DetailMode::Tv);
        assert!((tv.yaw - 0.55).abs() < 1e-9);
        assert!((tv.pitch - 0.46).abs() < 1e-9);
        assert!((tv.dist - (7.2 + 5.0 * 0.62) * 0.95).abs() < 1e-9);
    }

    #[test]
    fn presets_for_focus() {
        let all = presets_for("all");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].id, "tv");
        assert!((all[0].cam.tz - 14.0).abs() < 1e-9);
        let home = presets_for("home");
        assert!((home[0].cam.tz - 7.0).abs() < 1e-9);
        let away = presets_for("away");
        assert!((away[0].cam.yaw - (std::f64::consts::PI - 0.32)).abs() < 1e-9);
        assert!((away[0].cam.tz - (LEN - 7.0)).abs() < 1e-9);
    }

    #[test]
    fn shade_hex_lightens_and_darkens() {
        assert_eq!(shade_hex("#0054a6", 0.3), "#4d87c1");
        assert_eq!(shade_hex("#0054a6", -0.25), "#003f7d");
        assert_eq!(shade_hex("#abc", 0.0), "#aabbcc");
        assert_eq!(shade_hex("nope", 0.2), "nope");
    }

    #[test]
    fn corner_z_matches_three_point_junction() {
        let expected = HOOP_Z + (THREE_R * THREE_R - CORNER_X * CORNER_X).sqrt();
        assert!((corner_z() - expected).abs() < 1e-12);
        assert!((PAINT_HALF - 2.45).abs() < 1e-12);
        assert!((PAINT_LEN - 5.8).abs() < 1e-12);
    }
}
