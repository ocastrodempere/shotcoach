use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Home,
    Away,
}

impl Side {
    pub fn as_str(&self) -> &'static str {
        match self {
            Side::Home => "home",
            Side::Away => "away",
        }
    }
    pub fn other(&self) -> Side {
        match self {
            Side::Home => Side::Away,
            Side::Away => Side::Home,
        }
    }
    pub fn from_str(s: &str) -> Option<Side> {
        match s {
            "home" => Some(Side::Home),
            "away" => Some(Side::Away),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Score {
    #[serde(default)]
    pub home: i64,
    #[serde(default)]
    pub away: i64,
}

impl Score {
    pub fn get(&self, side: Side) -> i64 {
        match side {
            Side::Home => self.home,
            Side::Away => self.away,
        }
    }
    pub fn add(&mut self, side: Side, points: i64) {
        match side {
            Side::Home => self.home += points,
            Side::Away => self.away += points,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Player {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub number: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub position: String,
    #[serde(default)]
    pub starter: bool,
    #[serde(rename = "heightM", default)]
    pub height_m: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub short: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub coach: String,
    #[serde(default)]
    pub roster: Vec<Player>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Teams {
    #[serde(default)]
    pub home: Team,
    #[serde(default)]
    pub away: Team,
}

impl Teams {
    pub fn get(&self, side: Side) -> &Team {
        match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Starters {
    #[serde(default)]
    pub home: Vec<String>,
    #[serde(default)]
    pub away: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuarterScore {
    #[serde(default)]
    pub q: i64,
    #[serde(default)]
    pub home: i64,
    #[serde(default)]
    pub away: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Match {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub competition: String,
    #[serde(default)]
    pub venue: String,
    #[serde(rename = "quarterSeconds", default)]
    pub quarter_seconds: f64,
    #[serde(default)]
    pub quarters: i64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub teams: Teams,
    #[serde(default)]
    pub starters: Starters,
    #[serde(rename = "finalScore", default)]
    pub final_score: Score,
    #[serde(rename = "quarterScores", default)]
    pub quarter_scores: Vec<QuarterScore>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parabola {
    #[serde(rename = "releaseHeightM", default)]
    pub release_height_m: f64,
    #[serde(rename = "apexHeightM", default)]
    pub apex_height_m: f64,
    #[serde(rename = "apexDistanceM", default)]
    pub apex_distance_m: f64,
    #[serde(rename = "entryAngleDeg", default)]
    pub entry_angle_deg: f64,
    #[serde(rename = "releaseAngleDeg", default)]
    pub release_angle_deg: f64,
    #[serde(rename = "flightTimeS", default)]
    pub flight_time_s: f64,
    #[serde(rename = "arcType", default)]
    pub arc_type: String,
    #[serde(rename = "targetDistanceM", default)]
    pub target_distance_m: f64,
    #[serde(default)]
    pub xfg: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShotFlags {
    #[serde(rename = "fastBreak", default)]
    pub fast_break: bool,
    #[serde(rename = "secondChance", default)]
    pub second_chance: bool,
    #[serde(rename = "offTurnover", default)]
    pub off_turnover: bool,
    #[serde(default)]
    pub clutch: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchEvent {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub event_type: String,
    #[serde(default)]
    pub t: f64,
    #[serde(default)]
    pub q: i64,
    #[serde(default)]
    pub clock: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<Side>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<i64>,
    #[serde(rename = "shotType", default, skip_serializing_if = "Option::is_none")]
    pub shot_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<f64>,
    #[serde(rename = "courtX", default, skip_serializing_if = "Option::is_none")]
    pub court_x: Option<f64>,
    #[serde(rename = "courtZ", default, skip_serializing_if = "Option::is_none")]
    pub court_z: Option<f64>,
    #[serde(rename = "distanceM", default, skip_serializing_if = "Option::is_none")]
    pub distance_m: Option<f64>,
    #[serde(rename = "playType", default, skip_serializing_if = "Option::is_none")]
    pub play_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parabola: Option<Parabola>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<ShotFlags>,
    #[serde(rename = "shotClock", default, skip_serializing_if = "Option::is_none")]
    pub shot_clock: Option<f64>,
    #[serde(rename = "scoreAfter", default, skip_serializing_if = "Option::is_none")]
    pub score_after: Option<Score>,
    #[serde(rename = "assistedBy", default, skip_serializing_if = "Option::is_none")]
    pub assisted_by: Option<String>,
    #[serde(rename = "blockedBy", default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<String>,
    #[serde(rename = "missType", default, skip_serializing_if = "Option::is_none")]
    pub miss_type: Option<String>,
    #[serde(rename = "targetU", default, skip_serializing_if = "Option::is_none")]
    pub target_u: Option<f64>,
    #[serde(rename = "targetV", default, skip_serializing_if = "Option::is_none")]
    pub target_v: Option<f64>,
    #[serde(rename = "tEnd", default, skip_serializing_if = "Option::is_none")]
    pub t_end: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(rename = "offDef", default, skip_serializing_if = "Option::is_none")]
    pub off_def: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(rename = "playerOut", default, skip_serializing_if = "Option::is_none")]
    pub player_out: Option<String>,
    #[serde(rename = "playerIn", default, skip_serializing_if = "Option::is_none")]
    pub player_in: Option<String>,
    #[serde(rename = "stolenBy", default, skip_serializing_if = "Option::is_none")]
    pub stolen_by: Option<String>,
    #[serde(rename = "onPlayer", default, skip_serializing_if = "Option::is_none")]
    pub on_player: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(rename = "releaseFrame", default, skip_serializing_if = "Option::is_none")]
    pub release_frame: Option<i64>,
    #[serde(rename = "endFrame", default, skip_serializing_if = "Option::is_none")]
    pub end_frame: Option<i64>,
    #[serde(rename = "targetCourtX", default, skip_serializing_if = "Option::is_none")]
    pub target_court_x: Option<f64>,
    #[serde(rename = "targetCourtZ", default, skip_serializing_if = "Option::is_none")]
    pub target_court_z: Option<f64>,
    #[serde(rename = "andOne", default, skip_serializing_if = "Option::is_none")]
    pub and_one: Option<bool>,
    #[serde(rename = "fouledBy", default, skip_serializing_if = "Option::is_none")]
    pub fouled_by: Option<String>,
    #[serde(rename = "needsReview", default, skip_serializing_if = "Option::is_none")]
    pub needs_review: Option<bool>,
    #[serde(rename = "reviewReason", default, skip_serializing_if = "Option::is_none")]
    pub review_reason: Option<String>,
}

impl MatchEvent {
    pub fn is_shot(&self) -> bool {
        self.event_type == "shot"
    }
    pub fn is_made(&self) -> bool {
        self.outcome.as_deref() == Some("made")
    }
    pub fn needs_review(&self) -> bool {
        self.needs_review == Some(true)
    }
    pub fn side(&self) -> Option<Side> {
        self.team
    }
    pub fn score(&self) -> Score {
        self.score_after.unwrap_or_default()
    }
    pub fn points(&self) -> i64 {
        self.points.unwrap_or(0)
    }
    pub fn shot_type(&self) -> &str {
        self.shot_type.as_deref().unwrap_or("2P")
    }
    pub fn zone(&self) -> &str {
        self.zone.as_deref().unwrap_or("")
    }
    pub fn player_id(&self) -> &str {
        self.player.as_deref().unwrap_or("")
    }
    pub fn parabola(&self) -> Parabola {
        self.parabola.clone().unwrap_or_default()
    }
    pub fn flags(&self) -> ShotFlags {
        self.flags.clone().unwrap_or_default()
    }
    pub fn detail(&self) -> &str {
        self.detail.as_deref().unwrap_or("")
    }
    pub fn kind(&self) -> &str {
        self.kind.as_deref().unwrap_or("")
    }
    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or("")
    }
    pub fn play_type(&self) -> &str {
        self.play_type.as_deref().unwrap_or("Sin clasificar")
    }
    pub fn distance_m(&self) -> f64 {
        self.distance_m.unwrap_or(0.0)
    }
    pub fn court_x(&self) -> f64 {
        self.court_x.unwrap_or(0.0)
    }
    pub fn court_z(&self) -> f64 {
        self.court_z.unwrap_or(0.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchDataset {
    #[serde(default)]
    pub schema: String,
    #[serde(rename = "generatedAt", default)]
    pub generated_at: String,
    #[serde(rename = "match")]
    pub match_data: Match,
    #[serde(default)]
    pub events: Vec<MatchEvent>,
    #[serde(default)]
    pub meta: serde_json::Value,
}

pub const ZONE_ORDER: [&str; 12] = [
    "paint_center",
    "wing_l_top",
    "wing_r_top",
    "wing_l_mid",
    "wing_r_mid",
    "mid_center",
    "corner_l",
    "corner_r",
    "three_l",
    "three_c",
    "three_r",
    "ft",
];

pub fn zone_label(zone: &str) -> &str {
    match zone {
        "paint_center" => "Zona (pintura)",
        "wing_l_top" => "T2 esquina izq.",
        "wing_r_top" => "T2 esquina der.",
        "wing_l_mid" => "T2 45° izq.",
        "wing_r_mid" => "T2 45° der.",
        "mid_center" => "T2 central",
        "corner_l" => "Triple esquina izq.",
        "corner_r" => "Triple esquina der.",
        "three_l" => "Triple 45° izq.",
        "three_c" => "Triple central",
        "three_r" => "Triple 45° der.",
        "ft" => "Tiro libre",
        other => other,
    }
}

pub fn miss_label(kind: &str) -> &str {
    match kind {
        "short" => "Corto (aro delantero)",
        "long" => "Largo (aro trasero)",
        "left" => "Desviado izquierda",
        "right" => "Desviado derecha",
        "airball" => "Aire",
        "blocked" => "Tapón",
        other => other,
    }
}

pub const PLAY_TYPE_ORDER: [&str; 9] = [
    "Transición",
    "Pick & roll",
    "Spot up",
    "Poste",
    "1×1",
    "Corte",
    "Bloqueo indirecto",
    "Segunda oportunidad",
    "Tiro libre",
];

pub const ACTION_KIND_ORDER: [&str; 9] = [
    "ataque",
    "bloqueo_directo",
    "bloqueo_indirecto",
    "banda",
    "fondo",
    "corte",
    "pase",
    "rebote",
    "perdida",
];

pub fn action_kind_label(kind: &str) -> &str {
    match kind {
        "ataque" => "Ataque",
        "banda" => "Saque de banda",
        "fondo" => "Saque de fondo",
        "bloqueo_directo" => "Bloqueo directo",
        "bloqueo_indirecto" => "Bloqueo indirecto",
        "defensa" => "Defensa",
        "corte" => "Corte",
        "pase" => "Pase",
        "rebote" => "Rebote",
        "perdida" => "Pérdida",
        other => other,
    }
}

pub fn turnover_label(kind: &str) -> &str {
    match kind {
        "bad_pass" => "Pase perdido",
        "lost_ball" => "Balón perdido",
        "travel" => "Pasos",
        "off_foul" => "Falta ofensiva",
        "shot_clock" => "Reloj de posesión",
        other => other,
    }
}

pub fn foul_label(kind: &str) -> &str {
    match kind {
        "personal" => "Falta personal",
        "shooting" => "Falta en tiro",
        "offensive" => "Falta ofensiva",
        "technical" => "Falta técnica",
        other => other,
    }
}

pub fn format_clock(clock_sec: f64) -> String {
    let s = clock_sec.max(0.0).floor() as i64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub fn format_match_time(t: f64, quarter_seconds: f64) -> String {
    let qs = if quarter_seconds > 0.0 { quarter_seconds } else { 600.0 };
    let q = ((t / qs).floor() as i64 + 1).min(4).max(1);
    let clock = qs - (t - (q - 1) as f64 * qs);
    format!("Q{} {}", q, format_clock(clock))
}

pub fn format_minutes(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn pct(made: usize, attempted: usize) -> Option<f64> {
    if attempted == 0 {
        None
    } else {
        Some(made as f64 / attempted as f64 * 100.0)
    }
}

pub fn fmt_pct(value: Option<f64>, decimals: usize) -> String {
    match value {
        None => "—".to_string(),
        Some(v) => format!("{:.*}%", decimals, v),
    }
}

pub fn player_index(m: &Match) -> HashMap<String, (Player, Side)> {
    let mut map = HashMap::new();
    for side in [Side::Home, Side::Away] {
        for p in &m.teams.get(side).roster {
            map.insert(p.id.clone(), (p.clone(), side));
        }
    }
    map
}

pub fn player_name(idx: &HashMap<String, (Player, Side)>, id: &str) -> String {
    idx.get(id).map(|(p, _)| p.name.clone()).unwrap_or_else(|| id.to_string())
}

pub fn team_name(m: &Match, side: Side) -> String {
    m.teams.get(side).name.clone()
}

pub fn team_short(m: &Match, side: Side) -> String {
    m.teams.get(side).short.clone()
}

fn review_suffix(ev: &MatchEvent) -> &'static str {
    if !ev.needs_review() {
        ""
    } else if ev.review_reason.as_deref() == Some("court_fallback") {
        " · revisar (pista)"
    } else {
        " · revisar"
    }
}

pub fn short_event(ev: &MatchEvent, m: &Match, idx: &HashMap<String, (Player, Side)>) -> String {
    match ev.event_type.as_str() {
        "shot" => {
            let p = player_name(idx, ev.player_id());
            let made = ev.is_made();
            let base = if ev.shot_type() == "FT" {
                format!("{} {} tiro libre", p, if made { "anota" } else { "falla" })
            } else {
                let kind = if ev.shot_type() == "3P" { "triple" } else { "T2" };
                format!("{} {} {}", p, if made { "anota" } else { "falla" }, kind)
            };
            format!("{base}{}", review_suffix(ev))
        }
        "rebound" => format!(
            "Rebote {} de {}",
            if ev.off_def.as_deref() == Some("off") { "of." } else { "def." },
            player_name(idx, ev.player_id())
        ),
        "turnover" => format!("Pérdida de {}", player_name(idx, ev.player_id())),
        "foul" => format!("Falta de {}", player_name(idx, ev.player_id())),
        "timeout" => format!("Tiempo muerto {}", team_short(m, ev.side().unwrap_or(Side::Home))),
        "sub" => format!("Cambio {}", team_short(m, ev.side().unwrap_or(Side::Home))),
        "action" => {
            if !ev.detail().is_empty() {
                ev.detail().to_string()
            } else {
                action_kind_label(ev.kind()).to_string()
            }
        }
        _ => ev.label().to_string(),
    }
}

pub fn banner_text(ev: &MatchEvent, m: &Match, idx: &HashMap<String, (Player, Side)>) -> String {
    if ev.event_type == "shot" {
        let kind = match ev.shot_type() {
            "FT" => "tiro libre",
            "3P" => "triple",
            _ => "canasta de 2",
        };
        let base = format!(
            "{}, {} {}",
            player_name(idx, ev.player_id()),
            kind,
            if ev.is_made() {
                format!("anotado (+{})", ev.points())
            } else {
                "fallado".to_string()
            }
        );
        return format!("{base}{}", review_suffix(ev));
    }
    short_event(ev, m, idx)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShootingLine {
    pub m: usize,
    pub a: usize,
    pub pct: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rebounds {
    pub off: usize,
    pub def: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamStats {
    pub side: String,
    pub points: i64,
    pub fg: ShootingLine,
    pub two: ShootingLine,
    pub three: ShootingLine,
    pub ft: ShootingLine,
    #[serde(rename = "efgPct")]
    pub efg_pct: Option<f64>,
    #[serde(rename = "tsPct")]
    pub ts_pct: Option<f64>,
    pub possessions: f64,
    pub pace: f64,
    pub ortg: f64,
    pub drtg: Option<f64>,
    pub ppp: f64,
    pub rebounds: Rebounds,
    pub assists: usize,
    pub steals: usize,
    pub blocks: usize,
    pub turnovers: usize,
    pub fouls: usize,
    #[serde(rename = "pointsPaint")]
    pub points_paint: i64,
    #[serde(rename = "pointsFastBreak")]
    pub points_fast_break: i64,
    #[serde(rename = "pointsSecondChance")]
    pub points_second_chance: i64,
    #[serde(rename = "pointsOffTurnover")]
    pub points_off_turnover: i64,
    #[serde(rename = "pointsFromFt")]
    pub points_from_ft: i64,
    pub xfg: Option<f64>,
    #[serde(rename = "expectedPoints")]
    pub expected_points: f64,
    #[serde(rename = "pointsAboveExpected")]
    pub points_above_expected: f64,
    #[serde(rename = "shotCount")]
    pub shot_count: usize,
    #[serde(rename = "clutchPoints")]
    pub clutch_points: i64,
}

pub fn compute_team_stats(events: &[MatchEvent], side: Side) -> TeamStats {
    let mut fg = (0usize, 0usize);
    let mut two = (0usize, 0usize);
    let mut three = (0usize, 0usize);
    let mut ft = (0usize, 0usize);
    let mut points = 0i64;
    let mut rebounds_off = 0usize;
    let mut rebounds_def = 0usize;
    let mut assists = 0usize;
    let mut steals = 0usize;
    let mut blocks = 0usize;
    let mut turnovers = 0usize;
    let mut fouls = 0usize;
    let mut points_paint = 0i64;
    let mut points_fast_break = 0i64;
    let mut points_second_chance = 0i64;
    let mut points_off_turnover = 0i64;
    let mut points_from_ft = 0i64;
    let mut xfg_sum = 0.0f64;
    let mut expected_points = 0.0f64;
    let mut shot_count = 0usize;
    let mut clutch_points = 0i64;

    for ev in events {
        if ev.is_shot() {
            if ev.side() == Some(side) {
                let para = ev.parabola();
                let flags = ev.flags();
                shot_count += 1;
                xfg_sum += para.xfg;
                expected_points += para.xfg * ev.points() as f64;
                if ev.shot_type() == "FT" {
                    ft.1 += 1;
                    if ev.is_made() {
                        ft.0 += 1;
                        points += 1;
                        points_from_ft += 1;
                    }
                } else {
                    fg.1 += 1;
                    if ev.shot_type() == "3P" {
                        three.1 += 1;
                        if ev.is_made() {
                            three.0 += 1;
                        }
                    } else {
                        two.1 += 1;
                        if ev.is_made() {
                            two.0 += 1;
                        }
                    }
                    if ev.is_made() {
                        fg.0 += 1;
                        points += ev.points();
                        if ev.zone() == "paint_center" {
                            points_paint += ev.points();
                        }
                        if flags.fast_break {
                            points_fast_break += ev.points();
                        }
                        if flags.second_chance {
                            points_second_chance += ev.points();
                        }
                        if flags.off_turnover {
                            points_off_turnover += ev.points();
                        }
                    }
                }
                if ev.is_made() && flags.clutch {
                    clutch_points += ev.points();
                }
                if ev.assisted_by.is_some() {
                    assists += 1;
                }
            } else if ev.blocked_by.is_some() {
                blocks += 1;
            }
        } else if ev.event_type == "rebound" && ev.side() == Some(side) {
            if ev.off_def.as_deref() == Some("off") {
                rebounds_off += 1;
            } else {
                rebounds_def += 1;
            }
        } else if ev.event_type == "turnover" {
            if ev.side() == Some(side) {
                turnovers += 1;
            } else if ev.stolen_by.is_some() {
                steals += 1;
            }
        } else if ev.event_type == "foul" && ev.side() == Some(side) {
            fouls += 1;
        }
    }
    let fga = fg.1;
    let fta = ft.1;
    let possessions = (fga as f64 + 0.44 * fta as f64 + turnovers as f64 - rebounds_off as f64).max(1.0);
    let efg_pct = if fga > 0 {
        Some((fg.0 as f64 + 0.5 * three.0 as f64) / fga as f64 * 100.0)
    } else {
        None
    };
    let ts_den = fga as f64 + 0.44 * fta as f64;
    let ts_pct = if ts_den > 0.0 {
        Some(points as f64 / (2.0 * ts_den) * 100.0)
    } else {
        None
    };
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    TeamStats {
        side: side.as_str().to_string(),
        points,
        fg: ShootingLine { m: fg.0, a: fg.1, pct: pct(fg.0, fg.1) },
        two: ShootingLine { m: two.0, a: two.1, pct: pct(two.0, two.1) },
        three: ShootingLine { m: three.0, a: three.1, pct: pct(three.0, three.1) },
        ft: ShootingLine { m: ft.0, a: ft.1, pct: pct(ft.0, ft.1) },
        efg_pct,
        ts_pct,
        possessions: round1(possessions),
        pace: round1(possessions),
        ortg: points as f64 / possessions * 100.0,
        drtg: None,
        ppp: points as f64 / possessions,
        rebounds: Rebounds { off: rebounds_off, def: rebounds_def, total: rebounds_off + rebounds_def },
        assists,
        steals,
        blocks,
        turnovers,
        fouls,
        points_paint,
        points_fast_break,
        points_second_chance,
        points_off_turnover,
        points_from_ft,
        xfg: if fga > 0 { Some(xfg_sum / shot_count as f64 * 100.0) } else { None },
        expected_points,
        points_above_expected: points as f64 - expected_points,
        shot_count,
        clutch_points,
    }
}

pub fn compute_both_team_stats(events: &[MatchEvent]) -> (TeamStats, TeamStats) {
    let mut home = compute_team_stats(events, Side::Home);
    let mut away = compute_team_stats(events, Side::Away);
    home.drtg = Some(away.ortg);
    away.drtg = Some(home.ortg);
    (home, away)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scorer {
    #[serde(rename = "playerId")]
    pub player_id: String,
    pub points: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub team: Side,
    pub points: i64,
    #[serde(rename = "startT")]
    pub start_t: f64,
    #[serde(rename = "endT")]
    pub end_t: f64,
    pub q: i64,
    #[serde(rename = "startClock")]
    pub start_clock: f64,
    #[serde(rename = "endClock")]
    pub end_clock: f64,
    #[serde(rename = "startScore")]
    pub start_score: Score,
    #[serde(rename = "endScore")]
    pub end_score: Score,
    #[serde(skip)]
    pub shot_ids: Vec<String>,
    pub scorers: Vec<Scorer>,
}

pub fn compute_runs(events: &[MatchEvent]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for ev in events {
        if !ev.is_shot() || !ev.is_made() {
            continue;
        }
        let team = ev.side().unwrap_or(Side::Home);
        let need_new = runs.last().map(|r| r.team != team).unwrap_or(true);
        if need_new {
            let mut before = ev.score();
            match team {
                Side::Home => before.home -= ev.points(),
                Side::Away => before.away -= ev.points(),
            }
            runs.push(Run {
                id: format!("run-{}", runs.len() + 1),
                team,
                points: 0,
                start_t: ev.t,
                end_t: ev.t,
                q: ev.q,
                start_clock: ev.clock,
                end_clock: ev.clock,
                start_score: before,
                end_score: ev.score(),
                shot_ids: Vec::new(),
                scorers: Vec::new(),
            });
        }
        let run = runs.last_mut().unwrap();
        run.points += ev.points();
        run.end_t = ev.t;
        run.end_clock = ev.clock;
        run.end_score = ev.score();
        run.shot_ids.push(ev.id.clone());
        if let Some(sc) = run.scorers.iter_mut().find(|s| s.player_id == ev.player_id()) {
            sc.points += ev.points();
        } else {
            run.scorers.push(Scorer { player_id: ev.player_id().to_string(), points: ev.points() });
        }
    }
    runs
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamMakeStreak {
    pub count: usize,
    #[serde(rename = "startT")]
    pub start_t: f64,
    #[serde(rename = "endT")]
    pub end_t: f64,
    pub q: i64,
    pub players: Vec<String>,
    #[serde(skip)]
    pub shot_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerMakeStreak {
    #[serde(rename = "playerId")]
    pub player_id: String,
    pub team: Side,
    pub count: usize,
    #[serde(rename = "startT")]
    pub start_t: f64,
    #[serde(rename = "endT")]
    pub end_t: f64,
    pub q: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drought {
    pub team: Side,
    #[serde(rename = "startT")]
    pub start_t: f64,
    #[serde(rename = "endT")]
    pub end_t: f64,
    #[serde(rename = "durationS")]
    pub duration_s: i64,
    pub q: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LeadChange {
    pub t: f64,
    pub q: i64,
    pub clock: f64,
    pub to: Side,
    pub score: Score,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClutchStats {
    pub fga: usize,
    pub fgm: usize,
    #[serde(rename = "threePa")]
    pub three_pa: usize,
    #[serde(rename = "threePm")]
    pub three_pm: usize,
    pub fta: usize,
    pub ftm: usize,
    pub points: i64,
    pub pct: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BiggestLead {
    pub lead: i64,
    pub t: f64,
    pub q: i64,
    pub score: Score,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StreakSummary {
    pub runs: Vec<Run>,
    #[serde(rename = "bigRuns")]
    pub big_runs: Vec<Run>,
    #[serde(rename = "maxRun")]
    pub max_run: Option<Run>,
    #[serde(rename = "teamMakeStreaks")]
    pub team_make_streaks: HashMap<String, Option<TeamMakeStreak>>,
    #[serde(rename = "playerMakeStreaks")]
    pub player_make_streaks: Vec<PlayerMakeStreak>,
    pub droughts: Vec<Drought>,
    #[serde(rename = "leadChanges")]
    pub lead_changes: Vec<LeadChange>,
    pub ties: usize,
    #[serde(rename = "biggestLead")]
    pub biggest_lead: HashMap<String, BiggestLead>,
    pub clutch: HashMap<String, ClutchStats>,
    #[serde(rename = "currentTeamStreak")]
    pub current_team_streak: HashMap<String, (usize, i64)>,
}

pub fn compute_streaks(events: &[MatchEvent], m: &Match) -> StreakSummary {
    let runs = compute_runs(events);
    let mut big_runs: Vec<Run> = runs.iter().filter(|r| r.points >= 6).cloned().collect();
    big_runs.sort_by(|a, b| b.points.cmp(&a.points).then(a.start_t.partial_cmp(&b.start_t).unwrap_or(std::cmp::Ordering::Equal)));
    let max_run = runs.iter().cloned().fold(None::<Run>, |best, r| match &best {
        Some(b) if b.points >= r.points => best,
        _ => Some(r),
    });

    let mut team_best: HashMap<String, Option<TeamMakeStreak>> = HashMap::new();
    team_best.insert("home".into(), None);
    team_best.insert("away".into(), None);
    let mut cur_team: HashMap<String, Option<TeamMakeStreak>> = HashMap::new();
    cur_team.insert("home".into(), None);
    cur_team.insert("away".into(), None);
    let mut player_best: HashMap<String, PlayerMakeStreak> = HashMap::new();
    let mut player_cur: HashMap<String, PlayerMakeStreak> = HashMap::new();

    for ev in events {
        if !ev.is_shot() {
            continue;
        }
        let key = ev.side().unwrap_or(Side::Home).as_str().to_string();
        if ev.is_made() {
            let entry = cur_team.get_mut(&key).unwrap();
            match entry {
                Some(ct) => {
                    ct.count += 1;
                    ct.end_t = ev.t;
                    ct.shot_ids.push(ev.id.clone());
                    if !ct.players.contains(&ev.player_id().to_string()) {
                        ct.players.push(ev.player_id().to_string());
                    }
                }
                None => {
                    *entry = Some(TeamMakeStreak {
                        count: 1,
                        start_t: ev.t,
                        end_t: ev.t,
                        q: ev.q,
                        players: vec![ev.player_id().to_string()],
                        shot_ids: vec![ev.id.clone()],
                    });
                }
            }
            let cur_count = entry.as_ref().unwrap().count;
            let best_count = team_best.get(&key).and_then(|b| b.as_ref()).map(|b| b.count).unwrap_or(0);
            if cur_count > best_count {
                team_best.insert(key.clone(), entry.clone());
            }
            let pid = ev.player_id().to_string();
            let pc = player_cur.entry(pid.clone()).or_insert_with(|| PlayerMakeStreak {
                player_id: pid.clone(),
                team: ev.side().unwrap_or(Side::Home),
                count: 0,
                start_t: ev.t,
                end_t: ev.t,
                q: ev.q,
            });
            pc.count += 1;
            pc.end_t = ev.t;
            let now = pc.clone();
            let better = player_best.get(&pid).map(|b| now.count > b.count).unwrap_or(true);
            if better {
                player_best.insert(pid, now);
            }
        } else {
            cur_team.insert(key, None);
            player_cur.remove(ev.player_id());
        }
    }
    let mut player_make_streaks: Vec<PlayerMakeStreak> = player_best.into_values().collect();
    player_make_streaks.sort_by(|a, b| b.count.cmp(&a.count).then(a.start_t.partial_cmp(&b.start_t).unwrap_or(std::cmp::Ordering::Equal)));

    let mut droughts: Vec<Drought> = Vec::new();
    let mut last_score_t = [0.0f64; 2];
    let mut has_scored = [false; 2];
    let total_t = m.quarters as f64 * m.quarter_seconds;
    for ev in events {
        if !ev.is_shot() || !ev.is_made() {
            continue;
        }
        let idx = if ev.side() == Some(Side::Away) { 1 } else { 0 };
        if has_scored[idx] {
            let dur = ev.t - last_score_t[idx];
            if dur >= 180.0 {
                droughts.push(Drought {
                    team: ev.side().unwrap_or(Side::Home),
                    start_t: last_score_t[idx],
                    end_t: ev.t,
                    duration_s: dur.round() as i64,
                    q: ev.q,
                });
            }
        }
        last_score_t[idx] = ev.t;
        has_scored[idx] = true;
    }
    for (idx, side) in [Side::Home, Side::Away].iter().enumerate() {
        if has_scored[idx] {
            let dur = total_t - last_score_t[idx];
            if dur >= 180.0 {
                droughts.push(Drought {
                    team: *side,
                    start_t: last_score_t[idx],
                    end_t: total_t,
                    duration_s: dur.round() as i64,
                    q: m.quarters,
                });
            }
        }
    }
    droughts.sort_by(|a, b| b.duration_s.cmp(&a.duration_s));

    let mut lead_changes: Vec<LeadChange> = Vec::new();
    let mut ties = 0usize;
    let mut prev_leader = 0i64;
    let mut prev_diff = 0i64;
    let mut biggest_home = BiggestLead::default();
    let mut biggest_away = BiggestLead::default();
    for ev in events {
        if !ev.is_shot() || !ev.is_made() {
            continue;
        }
        let sc = ev.score();
        let diff = sc.home - sc.away;
        let leader = diff.signum();
        if diff == 0 && prev_diff != 0 {
            ties += 1;
        }
        if leader != 0 && prev_leader != 0 && leader != prev_leader {
            lead_changes.push(LeadChange {
                t: ev.t,
                q: ev.q,
                clock: ev.clock,
                to: if leader > 0 { Side::Home } else { Side::Away },
                score: sc,
            });
        }
        if leader != 0 {
            prev_leader = leader;
        }
        prev_diff = diff;
        if diff > biggest_home.lead {
            biggest_home = BiggestLead { lead: diff, t: ev.t, q: ev.q, score: sc };
        }
        if -diff > biggest_away.lead {
            biggest_away = BiggestLead { lead: -diff, t: ev.t, q: ev.q, score: sc };
        }
    }

    let mut clutch: HashMap<String, ClutchStats> = HashMap::new();
    clutch.insert("home".into(), ClutchStats::default());
    clutch.insert("away".into(), ClutchStats::default());
    for ev in events {
        if !ev.is_shot() || !ev.flags().clutch {
            continue;
        }
        let key = ev.side().unwrap_or(Side::Home).as_str().to_string();
        let c = clutch.get_mut(&key).unwrap();
        if ev.shot_type() == "FT" {
            c.fta += 1;
            if ev.is_made() {
                c.ftm += 1;
                c.points += 1;
            }
        } else {
            c.fga += 1;
            if ev.shot_type() == "3P" {
                c.three_pa += 1;
            }
            if ev.is_made() {
                c.fgm += 1;
                c.points += ev.points();
                if ev.shot_type() == "3P" {
                    c.three_pm += 1;
                }
            }
        }
    }
    for c in clutch.values_mut() {
        c.pct = pct(c.fgm, c.fga);
    }

    let mut current_team_streak: HashMap<String, (usize, i64)> = HashMap::new();
    current_team_streak.insert("home".into(), (0, 0));
    current_team_streak.insert("away".into(), (0, 0));
    if let Some(last) = runs.last() {
        current_team_streak.insert(last.team.as_str().to_string(), (last.shot_ids.len(), last.points));
    }

    let mut biggest_lead: HashMap<String, BiggestLead> = HashMap::new();
    biggest_lead.insert("home".into(), biggest_home);
    biggest_lead.insert("away".into(), biggest_away);

    StreakSummary {
        runs,
        big_runs,
        max_run,
        team_make_streaks: team_best,
        player_make_streaks,
        droughts,
        lead_changes,
        ties,
        biggest_lead,
        clutch,
        current_team_streak,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneStat {
    pub zone: String,
    pub label: String,
    pub made: usize,
    pub attempted: usize,
    pub pct: Option<f64>,
    pub points: i64,
    pub xfg: Option<f64>,
    #[serde(rename = "expectedPoints")]
    pub expected_points: f64,
    #[serde(rename = "aboveExpected")]
    pub above_expected: f64,
}

pub fn compute_zone_stats(shots: &[&MatchEvent]) -> Vec<ZoneStat> {
    let mut out: Vec<ZoneStat> = ZONE_ORDER
        .iter()
        .map(|z| ZoneStat {
            zone: z.to_string(),
            label: zone_label(z).to_string(),
            ..Default::default()
        })
        .collect();
    let mut xfg_sum: HashMap<&str, f64> = HashMap::new();
    for s in shots {
        let Some(z) = out.iter_mut().find(|z| z.zone == s.zone()) else {
            continue;
        };
        let para = s.parabola();
        z.attempted += 1;
        z.expected_points += para.xfg * s.points() as f64;
        *xfg_sum.entry(s.zone()).or_insert(0.0) += para.xfg;
        if s.is_made() {
            z.made += 1;
            z.points += s.points();
        }
    }
    for z in out.iter_mut() {
        z.pct = pct(z.made, z.attempted);
        z.xfg = if z.attempted > 0 {
            Some(xfg_sum.get(z.zone.as_str()).copied().unwrap_or(0.0) / z.attempted as f64 * 100.0)
        } else {
            None
        };
        z.above_expected = z.points as f64 - z.expected_points;
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuarterTeamStats {
    pub points: i64,
    pub fg: ShootingLine,
    pub three: ShootingLine,
    pub ft: ShootingLine,
    pub rebounds: usize,
    pub assists: usize,
    pub turnovers: usize,
    pub fouls: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuarterStats {
    pub q: i64,
    pub home: QuarterTeamStats,
    pub away: QuarterTeamStats,
}

pub fn compute_quarter_stats(events: &[MatchEvent], quarters: i64) -> Vec<QuarterStats> {
    let mut out = Vec::new();
    for q in 1..=quarters {
        let mut row = QuarterStats { q, home: QuarterTeamStats::default(), away: QuarterTeamStats::default() };
        for ev in events {
            if ev.q != q {
                continue;
            }
            let side = ev.side().unwrap_or(Side::Home);
            let t = match side {
                Side::Home => &mut row.home,
                Side::Away => &mut row.away,
            };
            if ev.is_shot() {
                if ev.shot_type() == "FT" {
                    t.ft.a += 1;
                    if ev.is_made() {
                        t.ft.m += 1;
                        t.points += 1;
                    }
                } else {
                    t.fg.a += 1;
                    if ev.shot_type() == "3P" {
                        t.three.a += 1;
                        if ev.is_made() {
                            t.three.m += 1;
                        }
                    }
                    if ev.is_made() {
                        t.fg.m += 1;
                        t.points += ev.points();
                    }
                    if ev.assisted_by.is_some() {
                        t.assists += 1;
                    }
                }
            } else if ev.event_type == "rebound" {
                t.rebounds += 1;
            } else if ev.event_type == "turnover" {
                t.turnovers += 1;
            } else if ev.event_type == "foul" {
                t.fouls += 1;
            }
        }
        for t in [&mut row.home, &mut row.away] {
            t.fg.pct = pct(t.fg.m, t.fg.a);
            t.three.pct = pct(t.three.m, t.three.a);
            t.ft.pct = pct(t.ft.m, t.ft.a);
        }
        out.push(row);
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayTypeStat {
    #[serde(rename = "playType")]
    pub play_type: String,
    pub attempts: usize,
    pub made: usize,
    pub pct: Option<f64>,
    pub points: i64,
    pub ppp: Option<f64>,
    pub frequency: f64,
}

pub fn compute_play_type_stats(shots: &[&MatchEvent]) -> Vec<PlayTypeStat> {
    let fga: Vec<&&MatchEvent> = shots.iter().filter(|s| s.shot_type() != "FT").collect();
    let mut map: HashMap<String, PlayTypeStat> = HashMap::new();
    for pt in PLAY_TYPE_ORDER {
        map.insert(
            pt.to_string(),
            PlayTypeStat { play_type: pt.to_string(), ..Default::default() },
        );
    }
    for s in &fga {
        let row = map.entry(s.play_type().to_string()).or_insert_with(|| PlayTypeStat {
            play_type: s.play_type().to_string(),
            ..Default::default()
        });
        row.attempts += 1;
        if s.is_made() {
            row.made += 1;
            row.points += s.points();
        }
    }
    let total = fga.len().max(1) as f64;
    let mut out: Vec<PlayTypeStat> = map
        .into_values()
        .filter(|r| r.attempts > 0)
        .map(|mut r| {
            r.pct = pct(r.made, r.attempts);
            r.ppp = if r.attempts > 0 { Some(r.points as f64 / r.attempts as f64) } else { None };
            r.frequency = r.attempts as f64 / total * 100.0;
            r
        })
        .collect();
    out.sort_by(|a, b| b.attempts.cmp(&a.attempts));
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileRow {
    pub id: String,
    pub label: String,
    pub attempts: usize,
    pub made: usize,
    pub pct: Option<f64>,
    pub points: i64,
    pub xfg: Option<f64>,
    #[serde(rename = "aboveExpected")]
    pub above_expected: f64,
}

pub fn compute_shot_profile(shots: &[&MatchEvent]) -> Vec<ProfileRow> {
    let buckets: [(&str, &str, fn(&MatchEvent) -> bool); 5] = [
        ("paint", "Pintura", |s| s.shot_type() == "2P" && s.zone() == "paint_center"),
        ("mid", "T2 exterior", |s| s.shot_type() == "2P" && s.zone() != "paint_center"),
        ("corner3", "Triple esquina", |s| s.shot_type() == "3P" && (s.zone() == "corner_l" || s.zone() == "corner_r")),
        ("above3", "Triple frontal/45°", |s| s.shot_type() == "3P" && s.zone() != "corner_l" && s.zone() != "corner_r"),
        ("ft", "Tiros libres", |s| s.shot_type() == "FT"),
    ];
    buckets
        .iter()
        .map(|(id, label, test)| {
            let list: Vec<&&MatchEvent> = shots.iter().filter(|s| test(s)).collect();
            let made: Vec<&&&MatchEvent> = list.iter().filter(|s| s.is_made()).collect();
            let points: i64 = made.iter().map(|s| s.points()).sum();
            let expected: f64 = list.iter().map(|s| s.parabola().xfg * s.points() as f64).sum();
            let xfg = if list.is_empty() {
                None
            } else {
                Some(list.iter().map(|s| s.parabola().xfg).sum::<f64>() / list.len() as f64 * 100.0)
            };
            ProfileRow {
                id: id.to_string(),
                label: label.to_string(),
                attempts: list.len(),
                made: made.len(),
                pct: pct(made.len(), list.len()),
                points,
                xfg,
                above_expected: points as f64 - expected,
            }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MomentumPoint {
    pub t: f64,
    pub q: i64,
    pub clock: f64,
    pub home: i64,
    pub away: i64,
    pub diff: i64,
    #[serde(rename = "eventId")]
    pub event_id: String,
    pub team: Side,
    pub points: i64,
}

pub fn compute_momentum(events: &[MatchEvent]) -> Vec<MomentumPoint> {
    let mut out = vec![MomentumPoint {
        t: 0.0,
        q: 1,
        clock: 600.0,
        home: 0,
        away: 0,
        diff: 0,
        event_id: "start".to_string(),
        team: Side::Home,
        points: 0,
    }];
    for ev in events {
        if !ev.is_shot() || !ev.is_made() {
            continue;
        }
        let sc = ev.score();
        out.push(MomentumPoint {
            t: ev.t,
            q: ev.q,
            clock: ev.clock,
            home: sc.home,
            away: sc.away,
            diff: sc.home - sc.away,
            event_id: ev.id.clone(),
            team: ev.side().unwrap_or(Side::Home),
            points: ev.points(),
        });
    }
    out
}

pub fn parabola_coefficients(shot: &MatchEvent) -> (f64, f64, f64, f64) {
    let p = shot.parabola();
    let d = p.target_distance_m;
    let h0 = p.release_height_m;
    let tan = (p.entry_angle_deg * std::f64::consts::PI / 180.0).tan();
    let a = (h0 - 3.05 - d * tan) / (d * d);
    let b = -tan - 2.0 * a * d;
    (a, b, h0, d)
}

pub fn sample_parabola(shot: &MatchEvent, n: usize) -> Vec<(f64, f64)> {
    let (a, b, c, d) = parabola_coefficients(shot);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let x = (i as f64 / n as f64) * d;
        pts.push((x, c + b * x + a * x * x));
    }
    pts
}
