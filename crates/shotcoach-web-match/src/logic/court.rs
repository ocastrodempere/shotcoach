use super::analytics::{Match, MatchEvent, Score, Side};

pub const HOOP_X: f64 = 0.0;
pub const HOOP_Z: f64 = 1.575;
pub const RIM_RADIUS_M: f64 = 0.225;
pub const RIM_HEIGHT: f64 = 3.05;
pub const COURT_HALF_WIDTH: f64 = 7.5;
pub const COURT_LENGTH: f64 = 14.0;
pub const FULL_COURT_LENGTH: f64 = 28.0;
pub const OPPOSITE_HOOP_Z: f64 = FULL_COURT_LENGTH - HOOP_Z;
pub const PAINT_HALF: f64 = 2.45;
pub const PAINT_LEN: f64 = 5.8;
pub const THREE_RADIUS: f64 = 6.75;
pub const CORNER_X: f64 = 6.6;

pub fn corner_z() -> f64 {
    HOOP_Z + (THREE_RADIUS * THREE_RADIUS - CORNER_X * CORNER_X).sqrt()
}

pub fn zone_id_at_court(x: f64, z: f64) -> &'static str {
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

pub fn team_hoop_z(side: Side) -> f64 {
    match side {
        Side::Home => HOOP_Z,
        Side::Away => OPPOSITE_HOOP_Z,
    }
}

pub fn display_court_point(x: f64, z: f64, side: Side) -> (f64, f64) {
    match side {
        Side::Away => (-x, FULL_COURT_LENGTH - z),
        Side::Home => (x, z),
    }
}

pub fn zone_id_at_full_court(x: f64, z: f64) -> &'static str {
    if z > COURT_LENGTH {
        zone_id_at_court(-x, FULL_COURT_LENGTH - z)
    } else {
        zone_id_at_court(x, z)
    }
}

pub fn shot_type_at_court(x: f64, z: f64) -> &'static str {
    match zone_id_at_court(x, z) {
        "corner_l" | "corner_r" | "three_l" | "three_c" | "three_r" => "3P",
        _ => "2P",
    }
}

pub fn xfg_for(shot_type: &str, zone: &str, distance_m: f64) -> f64 {
    if shot_type == "FT" {
        return 0.76;
    }
    if shot_type == "3P" {
        let base = if zone == "corner_l" || zone == "corner_r" { 0.37 } else { 0.36 };
        let v = base - 0.025 * (distance_m - THREE_RADIUS).max(0.0);
        return (v.clamp(0.22, 0.4) * 1000.0).round() / 1000.0;
    }
    let v = 0.58 - 0.035 * (distance_m - 1.5).max(0.0);
    (v.clamp(0.3, 0.6) * 1000.0).round() / 1000.0
}

fn is_three_zone(zone: &str) -> bool {
    matches!(zone, "corner_l" | "corner_r" | "three_l" | "three_c" | "three_r")
}

pub fn zone_for_type(shot_type: &str, x: f64, z: f64) -> &'static str {
    if shot_type == "FT" {
        return "ft";
    }
    let natural = zone_id_at_court(x, z);
    if shot_type == "3P" {
        if is_three_zone(natural) {
            return natural;
        }
        if x.abs() >= CORNER_X {
            return if x < 0.0 { "corner_l" } else { "corner_r" };
        }
        if x.abs() <= PAINT_HALF {
            return "three_c";
        }
        return if x < 0.0 { "three_l" } else { "three_r" };
    }
    if !is_three_zone(natural) {
        return natural;
    }
    if x.abs() <= PAINT_HALF {
        return if z <= PAINT_LEN { "paint_center" } else { "mid_center" };
    }
    if z - HOOP_Z <= x.abs() {
        return if x < 0.0 { "wing_l_top" } else { "wing_r_top" };
    }
    if x < 0.0 { "wing_l_mid" } else { "wing_r_mid" }
}

pub fn points_for_type(shot_type: &str) -> i64 {
    match shot_type {
        "FT" => 1,
        "3P" => 3,
        _ => 2,
    }
}

pub fn recompute_match(events: &[MatchEvent], m: &Match) -> (Match, Vec<MatchEvent>) {
    let mut sorted = events.to_vec();
    sorted.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let mut score = Score::default();
    let quarters = m.quarters.max(1);
    let mut quarter_scores: Vec<(i64, i64, i64)> = (1..=quarters).map(|q| (q, 0, 0)).collect();
    let mut shot_no = 0usize;
    let mut out: Vec<MatchEvent> = Vec::with_capacity(sorted.len());
    for mut ev in sorted {
        if !ev.is_shot() {
            ev.score_after = Some(score);
            out.push(ev);
            continue;
        }
        shot_no += 1;
        let before = score;
        let x = ev.court_x.unwrap_or(0.0);
        let z = ev.court_z.unwrap_or(0.0);
        let shot_type = ev.shot_type().to_string();
        let zone = zone_for_type(&shot_type, x, z);
        let points = points_for_type(&shot_type);
        ev.id = format!("s-{:03}", shot_no);
        ev.points = Some(points);
        ev.zone = Some(zone.to_string());
        let mut para = ev.parabola();
        para.xfg = xfg_for(&shot_type, zone, ev.distance_m());
        ev.parabola = Some(para);
        let mut flags = ev.flags();
        let side = ev.side().unwrap_or(Side::Home);
        if ev.is_made() {
            score.add(side, points);
            if let Some(qs) = quarter_scores.get_mut((ev.q - 1).max(0) as usize) {
                match side {
                    Side::Home => qs.1 += points,
                    Side::Away => qs.2 += points,
                }
            }
            ev.miss_type = None;
        }
        ev.score_after = Some(score);
        flags.clutch = m.quarter_seconds >= 300.0
            && ev.q == m.quarters
            && ev.clock <= 300.0
            && (before.home - before.away).abs() <= 5;
        ev.flags = Some(flags);
        out.push(ev);
    }
    let mut next_match = m.clone();
    next_match.final_score = score;
    next_match.quarter_scores = quarter_scores
        .into_iter()
        .map(|(q, home, away)| super::analytics::QuarterScore { q, home, away })
        .collect();
    (next_match, out)
}

// ── MITJA display zones (CB Prat Lab template) ──────────────────────────────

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

fn traced_arc_v(u: f64) -> f64 {
    let normalized = 1.0 - ((u - 0.5) / THREE_POINT_ARC_RX).powi(2);
    0.258 + THREE_POINT_ARC_RY * normalized.max(0.0).sqrt()
}

pub fn zone_id_at_court_display(u: f64, v: f64) -> &'static str {
    let corner_junction_v = traced_arc_v(THREE_POINT_CORNER_LEFT);
    if u < THREE_POINT_CORNER_LEFT {
        return if v <= corner_junction_v { "corner_l" } else { "three_l" };
    }
    if u > THREE_POINT_CORNER_RIGHT {
        return if v <= corner_junction_v { "corner_r" } else { "three_r" };
    }
    if v >= traced_arc_v(u) {
        return if u < KEY_LEFT {
            "three_l"
        } else if u > KEY_RIGHT {
            "three_r"
        } else {
            "three_c"
        };
    }
    if u >= KEY_LEFT && u <= KEY_RIGHT {
        return if v <= KEY_BOTTOM { "paint_center" } else { "mid_center" };
    }
    let diagonal_v = MITJA_HOOP_V + WING_DIAGONAL_SLOPE * (u - MITJA_HOOP_U).abs();
    if v <= diagonal_v {
        if u < KEY_LEFT { "wing_l_top" } else { "wing_r_top" }
    } else if u < KEY_LEFT {
        "wing_l_mid"
    } else {
        "wing_r_mid"
    }
}

pub const SHOOTING_ZONES: [(&str, &str); 11] = [
    ("corner_l", "Triple esquina izq."),
    ("wing_l_top", "T2 esquina izq."),
    ("paint_center", "Zona"),
    ("wing_r_top", "T2 esquina der."),
    ("corner_r", "Triple esquina der."),
    ("wing_l_mid", "T2 45° izq."),
    ("mid_center", "T2 central"),
    ("wing_r_mid", "T2 45° der."),
    ("three_l", "Triple 45° izq."),
    ("three_c", "Triple central"),
    ("three_r", "Triple 45° der."),
];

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
