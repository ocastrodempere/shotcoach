//! Match events, running score and the `shotcoach.match.v1` dataset.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::config::{MatchConfig, RimCfg};
use crate::flight::Candidate;
use crate::geom::{clamp, court_uv, points_for, quarter_clock, round_to, shot_type_for, xfg_for, zone_for};

pub const STAGES: [(&str, &str, &str); 5] = [
    ("scan", "Escaneo del vídeo", "Detección del balón (modelo PTZ propio, D-FINE, YOLOv8n o color HSV) y, con cámara móvil, seguimiento del encuadre por homografía sobre el parqué."),
    ("flights", "Segmentación de vuelos", "Los puntos del balón se agrupan en vuelos y se ajusta la parábola de cada uno."),
    ("shots", "Clasificación de tiros", "Anotado o fallado por geometría balón-aro; tipo de fallo y descarte de pases y botes."),
    ("metrics", "Posición y métricas", "Homografía de la pintura, altura de salida, distancia, zona, ángulo de entrada y xFG."),
    ("write", "Generación del dataset", "Eventos de tiro, acciones (ataques, bloqueos, saques…), marcador, cuartos y match.json listo para la interfaz."),
];

pub const STAGE_RANGES: [(&str, f64, f64); 5] = [
    ("scan", 0.0, 60.0),
    ("flights", 60.0, 90.0),
    ("shots", 90.0, 94.0),
    ("metrics", 94.0, 97.0),
    ("write", 97.0, 100.0),
];

pub fn global_progress(stage: &str, fraction: f64) -> f64 {
    let (lo, hi) = STAGE_RANGES
        .iter()
        .find(|(s, _, _)| *s == stage)
        .map(|(_, a, b)| (*a, *b))
        .unwrap_or((0.0, 100.0));
    round_to(lo + (hi - lo) * clamp(fraction, 0.0, 1.0), 1)
}

pub fn build_teams(config: &MatchConfig) -> Value {
    let mut out = serde_json::Map::new();
    for side in ["home", "away"] {
        let t = if side == "home" { &config.teams.home } else { &config.teams.away };
        let roster_cfg = if side == "home" { &config.players.home } else { &config.players.away };
        let mut roster = Vec::new();
        for (i, p) in roster_cfg.iter().enumerate() {
            let name = p.name.clone().unwrap_or_default().trim().to_string();
            if name.is_empty() {
                continue;
            }
            roster.push(json!({
                "id": format!("{side}-p{}", i + 1),
                "number": p.number.unwrap_or(0),
                "name": name,
                "position": p.position.clone().unwrap_or_default(),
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
        let pick = |o: &Option<String>, d: &str| o.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| d.to_string());
        out.insert(
            side.to_string(),
            json!({
                "id": side,
                "name": pick(&t.name, default_name),
                "short": pick(&t.short, default_short),
                "color": pick(&t.color, default_color),
                "coach": t.coach.clone().unwrap_or_default(),
                "roster": roster,
            }),
        );
    }
    Value::Object(out)
}

pub struct ShotBuildCtx<'a> {
    pub fps: f64,
    pub q_seconds: f64,
    pub quarters: i64,
    pub attacking: &'a str,
    pub switch_half: bool,
    pub duration: f64,
    pub height: f64,
}

pub fn build_shot_events(kept: &[Candidate], ctx: &ShotBuildCtx) -> Vec<Value> {
    let mut events = Vec::with_capacity(kept.len());
    for (n, cand) in kept.iter().enumerate() {
        let (rx, y0, rz) = cand.release;
        let dist = cand.distance;
        let zone = zone_for(rx, rz, "2P");
        let shot_type = shot_type_for(zone);
        let points_val = points_for(shot_type);
        let t = round_to((cand.start_frame as f64 / ctx.fps).max(0.0), 2);
        let t_end = round_to((cand.end_frame as f64 / ctx.fps).max(t), 2);
        let (q, clock) = quarter_clock(t, ctx.q_seconds, ctx.quarters);
        let team = if ctx.switch_half && t >= ctx.duration / 2.0 {
            if ctx.attacking == "home" { "away" } else { "home" }
        } else {
            ctx.attacking
        };
        let player = format!("{team}-unassigned");
        let (tx, tz) = cand.target;
        let apex_h = cand.apex_height;
        let parabola = json!({
            "releaseHeightM": round_to(y0, 2),
            "apexHeightM": round_to(apex_h, 2),
            "apexDistanceM": round_to(cand.apex_distance, 2),
            "entryAngleDeg": round_to(clamp(cand.entry_angle, 18.0, 82.0), 1),
            "releaseAngleDeg": round_to(clamp(cand.release_angle, 18.0, 85.0), 1),
            "flightTimeS": round_to(cand.t_rim, 2),
            "arcType": if apex_h >= 4.75 { "high" } else if apex_h >= 4.15 { "normal" } else { "flat" },
            "targetDistanceM": round_to(((tx - rx).powi(2) + (tz - rz).powi(2)).sqrt(), 2),
            "xfg": xfg_for(shot_type, zone, dist),
        });
        let (tu, tv) = court_uv(tx, tz);
        let (u, v) = court_uv(rx, rz);
        let denom = (0.024 * ctx.height).max(4.5);
        let mut ev = json!({
            "id": format!("s-{:03}", n + 1),
            "type": "shot",
            "t": t,
            "tEnd": t_end,
            "q": q,
            "clock": round_to(clock, 1),
            "team": team,
            "player": player,
            "outcome": cand.outcome,
            "points": points_val,
            "shotType": shot_type,
            "zone": zone,
            "u": u,
            "v": v,
            "courtX": round_to(rx, 2),
            "courtZ": round_to(rz, 2),
            "distanceM": round_to(dist, 2),
            "playType": "Sin clasificar",
            "parabola": parabola,
            "flags": {"fastBreak": false, "secondChance": false, "offTurnover": false, "clutch": false},
            "shotClock": 0,
            "scoreAfter": {"home": 0, "away": 0},
            "targetU": tu,
            "targetV": tv,
            "targetCourtX": round_to(tx, 2),
            "targetCourtZ": round_to(tz, 2),
            "releaseFrame": cand.start_frame,
            "endFrame": cand.end_frame,
            "confidence": round_to(clamp(1.0 - cand.rms / denom, 0.0, 1.0), 2),
        });
        if cand.outcome == "miss" {
            if let Some(mt) = cand.miss_type {
                ev["missType"] = json!(mt);
            }
        }
        events.push(ev);
    }
    events
}

/// Sort, assign ids, running score, quarter totals and clutch flag.
pub fn score_events(events: &mut Vec<Value>, q_seconds: f64, quarters: i64) -> (Value, Vec<Value>) {
    events.sort_by(|a, b| {
        let ta = a["t"].as_f64().unwrap_or(0.0);
        let tb = b["t"].as_f64().unwrap_or(0.0);
        ta.partial_cmp(&tb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")))
    });
    let mut score_home: i64 = 0;
    let mut score_away: i64 = 0;
    let mut quarter_scores: Vec<[i64; 3]> = vec![[0, 0, 0]; quarters as usize];
    for (i, qs) in quarter_scores.iter_mut().enumerate() {
        qs[0] = (i + 1) as i64;
    }
    let mut shot_n = 0;
    let mut action_n = 0;
    for ev in events.iter_mut() {
        let is_shot = ev["type"] == "shot";
        if is_shot {
            shot_n += 1;
            ev["id"] = json!(format!("s-{shot_n:03}"));
            let before_diff = (score_home - score_away).abs();
            let team = ev["team"].as_str().unwrap_or("home").to_string();
            if ev["outcome"] == "made" {
                let pts = ev["points"].as_i64().unwrap_or(2);
                if team == "home" {
                    score_home += pts;
                } else {
                    score_away += pts;
                }
                let q = ev["q"].as_i64().unwrap_or(1).clamp(1, quarters) as usize - 1;
                if team == "home" {
                    quarter_scores[q][1] += pts;
                } else {
                    quarter_scores[q][2] += pts;
                }
            }
            ev["scoreAfter"] = json!({"home": score_home, "away": score_away});
            let clock = ev["clock"].as_f64().unwrap_or(0.0);
            let q = ev["q"].as_i64().unwrap_or(1);
            ev["flags"]["clutch"] = json!(q_seconds >= 300.0 && q == quarters && clock <= 300.0 && before_diff <= 5);
        } else {
            action_n += 1;
            ev["id"] = json!(format!("a-{action_n:03}"));
            ev["scoreAfter"] = json!({"home": score_home, "away": score_away});
        }
    }
    let qs_json: Vec<Value> = quarter_scores
        .iter()
        .map(|q| json!({"q": q[0], "home": q[1], "away": q[2]}))
        .collect();
    (json!({"home": score_home, "away": score_away}), qs_json)
}

pub struct DatasetInfo<'a> {
    pub match_date: String,
    pub competition: String,
    pub venue: String,
    pub q_seconds: f64,
    pub quarters: i64,
    pub teams: Value,
    pub match_id: String,
    pub score: Value,
    pub quarter_scores: Vec<Value>,
    pub fps: f64,
    pub orig_w: i64,
    pub orig_h: i64,
    pub orig_frames: i64,
    pub duration: f64,
    pub work_w: i64,
    pub work_h: i64,
    pub downscaled: bool,
    pub detector_name: String,
    pub rim_cfg: &'a RimCfg,
    pub rim_r: f64,
    pub paint: &'a [[f64; 2]],
    pub partial: bool,
    pub progress: f64,
    pub camera_meta: Value,
    pub attacking: String,
    pub switch_half: bool,
    pub actions: &'a [Value],
}

pub fn build_dataset(events: &[Value], info: &DatasetInfo) -> Value {
    let mut match_obj = serde_json::Map::new();
    match_obj.insert("id".into(), json!(info.match_id));
    match_obj.insert("date".into(), json!(info.match_date));
    match_obj.insert("competition".into(), json!(info.competition));
    match_obj.insert("venue".into(), json!(info.venue));
    match_obj.insert("quarterSeconds".into(), json!(info.q_seconds.round() as i64));
    match_obj.insert("quarters".into(), json!(info.quarters));
    match_obj.insert("status".into(), json!(if info.partial { "live" } else { "final" }));
    let mut starters = serde_json::Map::new();
    for side in ["home", "away"] {
        let ids: Vec<String> = info.teams[side]["roster"]
            .as_array()
            .map(|r| r.iter().filter_map(|p| p["id"].as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        starters.insert(side.to_string(), json!(ids));
    }
    match_obj.insert("teams".into(), info.teams.clone());
    match_obj.insert("starters".into(), Value::Object(starters));
    match_obj.insert("finalScore".into(), info.score.clone());
    match_obj.insert("quarterScores".into(), json!(info.quarter_scores));

    let shot_events: Vec<&Value> = events.iter().filter(|e| e["type"] == "shot").collect();
    let made = shot_events.iter().filter(|e| e["outcome"] == "made").count();
    let mut by_kind: HashMap<String, i64> = HashMap::new();
    for a in info.actions {
        let k = a["kind"].as_str().unwrap_or("").to_string();
        *by_kind.entry(k).or_insert(0) += 1;
    }
    let mut cam_meta = if info.camera_meta.is_object() { info.camera_meta.clone() } else { json!({}) };
    if cam_meta.get("mode").is_none() {
        cam_meta["mode"] = json!("fixed");
    }
    let stages: Vec<Value> = STAGES.iter().map(|(id, title, desc)| json!({"id": id, "title": title, "desc": desc})).collect();
    let paint_json: Vec<Value> = info.paint.iter().map(|p| json!([p[0], p[1]])).collect();

    json!({
        "schema": "shotcoach.match.v1",
        "generatedAt": chrono::Local::now().format("%Y-%m-%d").to_string(),
        "match": Value::Object(match_obj),
        "events": events,
        "meta": {
            "video": {
                "fps": round_to(info.fps, 2),
                "width": info.orig_w,
                "height": info.orig_h,
                "frames": info.orig_frames,
                "durationS": round_to(info.duration, 2),
            },
            "workSize": {"width": info.work_w, "height": info.work_h},
            "downscaled": info.downscaled,
            "detector": info.detector_name,
            "camera": cam_meta,
            "calibration": {
                "rim": {"u": info.rim_cfg.u, "v": info.rim_cfg.v, "radiusU": round_to(info.rim_r / info.work_w as f64, 5)},
                "paint": paint_json,
            },
            "shots": shot_events.len(),
            "made": made,
            "miss": shot_events.len() - made,
            "actions": {"count": info.actions.len(), "byKind": by_kind},
            "rejectedFlights": 0,
            "attackingTeam": info.attacking,
            "switchAtHalf": info.switch_half,
            "partial": info.partial,
            "progress": round_to(info.progress, 1),
            "stages": stages,
            "notes": [
                "Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado.",
                "Equipo, jugador, tipo de jugada y tiros libres se asignan en la revisión; no se inventan rebotes, faltas ni pérdidas.",
                "Con cámara móvil (PTZ) el encuadre se sigue por homografía sobre el parqué y las trayectorias se llevan al fotograma de referencia.",
                "Las acciones (ataques, bloqueos, saques, pases, rebotes, pérdidas, defensa) son heurísticas a partir del balón y de las posiciones de los jugadores; revísalas antes de darlas por buenas.",
            ],
        },
    })
}
