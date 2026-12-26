use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::analytics::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerStats {
    #[serde(rename = "playerId")]
    pub player_id: String,
    pub team: Side,
    pub name: String,
    pub number: i64,
    pub position: String,
    pub starter: bool,
    pub seconds: f64,
    pub points: i64,
    pub fg: ShootingLine,
    pub two: ShootingLine,
    pub three: ShootingLine,
    pub ft: ShootingLine,
    #[serde(rename = "efgPct")]
    pub efg_pct: Option<f64>,
    pub rebounds: Rebounds,
    pub assists: usize,
    pub steals: usize,
    pub blocks: usize,
    pub turnovers: usize,
    pub fouls: usize,
    #[serde(rename = "plusMinus")]
    pub plus_minus: i64,
    #[serde(rename = "bestStreak")]
    pub best_streak: i64,
    #[serde(rename = "shotCount")]
    pub shot_count: usize,
    pub xfg: Option<f64>,
    #[serde(rename = "pointsAboveExpected")]
    pub points_above_expected: f64,
    #[serde(rename = "clutchPoints")]
    pub clutch_points: i64,
}

pub fn compute_player_stats(events: &[MatchEvent], m: &Match) -> Vec<PlayerStats> {
    let idx = player_index(m);
    let mut stats: HashMap<String, PlayerStats> = HashMap::new();
    for (id, (p, side)) in &idx {
        stats.insert(
            id.clone(),
            PlayerStats {
                player_id: id.clone(),
                team: *side,
                name: p.name.clone(),
                number: p.number,
                position: p.position.clone(),
                starter: p.starter,
                ..Default::default()
            },
        );
    }
    let mut on_court: HashMap<Side, Vec<String>> = HashMap::new();
    on_court.insert(Side::Home, m.starters.home.clone());
    on_court.insert(Side::Away, m.starters.away.clone());
    let mut last_t: HashMap<Side, f64> = HashMap::new();
    last_t.insert(Side::Home, 0.0);
    last_t.insert(Side::Away, 0.0);
    let mut cur_streak: HashMap<String, i64> = HashMap::new();
    let total_t = m.quarters as f64 * m.quarter_seconds;

    let add_time = |side: Side, t: f64, stats: &mut HashMap<String, PlayerStats>, last_t: &mut HashMap<Side, f64>, on_court: &HashMap<Side, Vec<String>>| {
        let last = *last_t.get(&side).unwrap_or(&0.0);
        let dt = (t - last).max(0.0);
        if let Some(ids) = on_court.get(&side) {
            for id in ids {
                if let Some(st) = stats.get_mut(id) {
                    st.seconds += dt;
                }
            }
        }
        last_t.insert(side, t);
    };

    for ev in events {
        match ev.event_type.as_str() {
            "period" => {
                if ev.label().starts_with("Final") {
                    add_time(Side::Home, ev.t, &mut stats, &mut last_t, &on_court);
                    add_time(Side::Away, ev.t, &mut stats, &mut last_t, &on_court);
                } else if ev.label().starts_with("Inicio") {
                    last_t.insert(Side::Home, ev.t);
                    last_t.insert(Side::Away, ev.t);
                }
            }
            "sub" => {
                let side = ev.side().unwrap_or(Side::Home);
                add_time(side, ev.t, &mut stats, &mut last_t, &on_court);
                if let Some(list) = on_court.get_mut(&side) {
                    if let Some(out) = &ev.player_out {
                        list.retain(|id| id != out);
                    }
                    if let Some(in_) = &ev.player_in {
                        list.push(in_.clone());
                    }
                }
            }
            "shot" => {
                let pid = ev.player_id().to_string();
                let Some(s) = stats.get_mut(&pid) else {
                    continue;
                };
                let para = ev.parabola();
                let flags = ev.flags();
                s.shot_count += 1;
                s.xfg = Some(s.xfg.unwrap_or(0.0) + para.xfg);
                s.points_above_expected -= para.xfg * ev.points() as f64;
                if ev.shot_type() == "FT" {
                    s.ft.a += 1;
                    if ev.is_made() {
                        s.ft.m += 1;
                        s.points += 1;
                        s.points_above_expected += 1.0;
                    }
                } else {
                    s.fg.a += 1;
                    if ev.shot_type() == "3P" {
                        s.three.a += 1;
                        if ev.is_made() {
                            s.three.m += 1;
                        }
                    } else {
                        s.two.a += 1;
                        if ev.is_made() {
                            s.two.m += 1;
                        }
                    }
                    if ev.is_made() {
                        s.fg.m += 1;
                        s.points += ev.points();
                        s.points_above_expected += ev.points() as f64;
                    }
                }
                if ev.is_made() {
                    if flags.clutch {
                        s.clutch_points += ev.points();
                    }
                    let cs = cur_streak.get(&pid).copied().unwrap_or(0) + 1;
                    cur_streak.insert(pid.clone(), cs);
                    if cs > s.best_streak {
                        s.best_streak = cs;
                    }
                    let side = ev.side().unwrap_or(Side::Home);
                    if let Some(ids) = on_court.get(&side) {
                        for id in ids {
                            if let Some(st) = stats.get_mut(id) {
                                st.plus_minus += ev.points();
                            }
                        }
                    }
                    if let Some(ids) = on_court.get(&side.other()) {
                        for id in ids {
                            if let Some(st) = stats.get_mut(id) {
                                st.plus_minus -= ev.points();
                            }
                        }
                    }
                } else {
                    cur_streak.insert(pid, 0);
                }
                if let Some(a) = &ev.assisted_by {
                    if let Some(st) = stats.get_mut(a) {
                        st.assists += 1;
                    }
                }
                if let Some(b) = &ev.blocked_by {
                    if let Some(st) = stats.get_mut(b) {
                        st.blocks += 1;
                    }
                }
            }
            "rebound" => {
                if let Some(s) = stats.get_mut(ev.player_id()) {
                    s.rebounds.total += 1;
                    if ev.off_def.as_deref() == Some("off") {
                        s.rebounds.off += 1;
                    } else {
                        s.rebounds.def += 1;
                    }
                }
            }
            "turnover" => {
                if let Some(st) = stats.get_mut(ev.player_id()) {
                    st.turnovers += 1;
                }
                if let Some(sb) = &ev.stolen_by {
                    if let Some(st) = stats.get_mut(sb) {
                        st.steals += 1;
                    }
                }
            }
            "foul" => {
                if let Some(st) = stats.get_mut(ev.player_id()) {
                    st.fouls += 1;
                }
            }
            _ => {}
        }
    }
    add_time(Side::Home, total_t, &mut stats, &mut last_t, &on_court);
    add_time(Side::Away, total_t, &mut stats, &mut last_t, &on_court);

    let mut out: Vec<PlayerStats> = stats
        .into_values()
        .map(|mut s| {
            s.fg.pct = pct(s.fg.m, s.fg.a);
            s.two.pct = pct(s.two.m, s.two.a);
            s.three.pct = pct(s.three.m, s.three.a);
            s.ft.pct = pct(s.ft.m, s.ft.a);
            s.efg_pct = if s.fg.a > 0 {
                Some((s.fg.m as f64 + 0.5 * s.three.m as f64) / s.fg.a as f64 * 100.0)
            } else {
                None
            };
            s.xfg = if s.shot_count > 0 {
                Some(s.xfg.unwrap_or(0.0) / s.shot_count as f64 * 100.0)
            } else {
                None
            };
            s
        })
        .collect();
    out.sort_by(|a, b| {
        a.team
            .as_str()
            .cmp(b.team.as_str())
            .then(b.points.cmp(&a.points))
            .then(a.number.cmp(&b.number))
    });
    out
}

pub fn build_full_export(m: &Match, events: &[MatchEvent], generated_at: &str) -> Value {
    let shots: Vec<&MatchEvent> = events.iter().filter(|e| e.is_shot()).collect();
    let streaks = compute_streaks(events, m);
    let (home_stats, away_stats) = compute_both_team_stats(events);
    let player_stats = compute_player_stats(events, m);
    let zones = compute_zone_stats(&shots);
    let quarters = compute_quarter_stats(events, m.quarters);
    let play_types = compute_play_type_stats(&shots);
    let profile = compute_shot_profile(&shots);
    let momentum = compute_momentum(events);
    let idx = player_index(m);
    let winner = if m.final_score.home >= m.final_score.away { "home" } else { "away" };
    let max_run = streaks.max_run.as_ref().map(|r| {
        json!({"team": r.team, "points": r.points, "q": r.q, "startT": r.start_t, "endT": r.end_t})
    });
    let runs: Vec<Value> = streaks
        .runs
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "team": r.team,
                "points": r.points,
                "startT": r.start_t,
                "endT": r.end_t,
                "q": r.q,
                "startClock": r.start_clock,
                "endClock": r.end_clock,
                "startScore": r.start_score,
                "endScore": r.end_score,
                "shots": r.shot_ids,
                "scorers": r.scorers.iter().map(|s| json!({"playerId": s.player_id, "name": player_name(&idx, &s.player_id), "points": s.points})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let big_runs: Vec<Value> = streaks
        .big_runs
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "team": r.team, "points": r.points, "startT": r.start_t, "endT": r.end_t,
                "q": r.q, "startScore": r.start_score, "endScore": r.end_score, "shotIds": r.shot_ids,
            })
        })
        .collect();
    let player_streaks: Vec<Value> = streaks
        .player_make_streaks
        .iter()
        .map(|s| {
            json!({
                "playerId": s.player_id, "name": player_name(&idx, &s.player_id), "team": s.team,
                "count": s.count, "startT": s.start_t, "endT": s.end_t, "q": s.q,
            })
        })
        .collect();
    let export_events: Vec<Value> = events
        .iter()
        .map(|ev| {
            let mut v = serde_json::to_value(ev).unwrap_or(Value::Null);
            if ev.is_shot() {
                let curve: Vec<Value> = sample_parabola(ev, 24)
                    .into_iter()
                    .map(|(x, y)| json!([(x * 100.0).round() / 100.0, (y * 100.0).round() / 100.0]))
                    .collect();
                if let Some(obj) = v.as_object_mut() {
                    if let Some(para) = obj.get_mut("parabola").and_then(|p| p.as_object_mut()) {
                        para.insert("curve".to_string(), Value::Array(curve));
                    }
                }
            }
            v
        })
        .collect();
    json!({
        "schema": shotcoach_version::MATCH_SCHEMA,
        "app": {"name": shotcoach_version::APP_NAME, "version": shotcoach_version::APP_VERSION},
        "generatedAt": generated_at,
        "match": m,
        "summary": {
            "finalScore": m.final_score,
            "winner": winner,
            "margin": (m.final_score.home - m.final_score.away).abs(),
            "quarterScores": m.quarter_scores,
            "leadChanges": streaks.lead_changes.len(),
            "ties": streaks.ties,
            "biggestLead": streaks.biggest_lead,
            "maxRun": max_run,
            "totalShots": shots.len(),
            "clutchShots": shots.iter().filter(|s| s.flags().clutch).count(),
        },
        "teamStats": {"home": home_stats, "away": away_stats},
        "playerStats": player_stats,
        "zones": zones,
        "quarters": quarters,
        "playTypes": play_types,
        "shotProfile": profile,
        "runs": runs,
        "bigRuns": big_runs,
        "streaks": {
            "teamMakeStreaks": streaks.team_make_streaks,
            "playerMakeStreaks": player_streaks,
            "droughts": streaks.droughts,
            "leadChanges": streaks.lead_changes,
            "clutch": streaks.clutch,
        },
        "momentum": momentum,
        "events": export_events,
    })
}

fn csv_cell(value: &str) -> String {
    if value.contains('"') || value.contains(',') || value.contains(';') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_row(cells: Vec<String>) -> String {
    cells.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(";")
}

fn num(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

pub fn shots_to_csv(events: &[MatchEvent], m: &Match) -> String {
    let idx = player_index(m);
    let header = [
        "id", "cuarto", "reloj", "t_seg", "equipo", "jugador", "dorsal", "resultado", "puntos", "tipo", "zona",
        "u", "v", "distancia_m", "tipo_jugada", "asistencia", "tapón", "tipo_fallo", "xFG", "altura_salida_m",
        "altura_max_m", "angulo_entrada", "angulo_salida", "tiempo_vuelo_s", "tipo_arco", "transicion", "segunda_oportunidad",
        "tras_perdida", "clutch", "reloj_posesion", "marcador_local", "marcador_visitante",
    ];
    let mut lines = vec![header.join(";")];
    for s in events.iter().filter(|e| e.is_shot()) {
        let p = idx.get(s.player_id()).map(|(p, _)| p.clone());
        let para = s.parabola();
        let flags = s.flags();
        let sc = s.score();
        let row = vec![
            s.id.clone(),
            s.q.to_string(),
            format_clock(s.clock),
            num(s.t),
            team_name(m, s.side().unwrap_or(Side::Home)),
            p.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| s.player_id().to_string()),
            p.as_ref().map(|p| p.number.to_string()).unwrap_or_default(),
            if s.is_made() { "anotado".into() } else { "fallado".into() },
            s.points().to_string(),
            s.shot_type().to_string(),
            zone_label(s.zone()).to_string(),
            num(s.u.unwrap_or(0.0)),
            num(s.v.unwrap_or(0.0)),
            num(s.distance_m()),
            s.play_type().to_string(),
            s.assisted_by.as_ref().map(|a| player_name(&idx, a)).unwrap_or_default(),
            s.blocked_by.as_ref().map(|b| player_name(&idx, b)).unwrap_or_default(),
            s.miss_type.as_ref().map(|t| miss_label(t).to_string()).unwrap_or_default(),
            num(para.xfg),
            num(para.release_height_m),
            num(para.apex_height_m),
            num(para.entry_angle_deg),
            num(para.release_angle_deg),
            num(para.flight_time_s),
            match para.arc_type.as_str() {
                "high" => "alto".to_string(),
                "normal" => "normal".to_string(),
                _ => "plano".to_string(),
            },
            if flags.fast_break { "sí".into() } else { "no".into() },
            if flags.second_chance { "sí".into() } else { "no".into() },
            if flags.off_turnover { "sí".into() } else { "no".into() },
            if flags.clutch { "sí".into() } else { "no".into() },
            num(s.shot_clock.unwrap_or(0.0)),
            sc.home.to_string(),
            sc.away.to_string(),
        ];
        lines.push(csv_row(row));
    }
    lines.join("\n")
}

pub fn box_score_to_csv(events: &[MatchEvent], m: &Match) -> String {
    let players = compute_player_stats(events, m);
    let header = [
        "equipo", "dorsal", "jugador", "posicion", "titular", "minutos", "puntos", "TC", "T2", "T3", "TL", "TC%", "eFG%",
        "REB", "REBO", "REBD", "AST", "ROB", "TAP", "PER", "FP", "±", "mejor_racha", "xFG%", "pts_sobre_esperado",
    ];
    let mut lines = vec![header.join(";")];
    for p in players {
        let row = vec![
            team_name(m, p.team),
            p.number.to_string(),
            p.name.clone(),
            p.position.clone(),
            if p.starter { "sí".into() } else { "no".into() },
            format_minutes(p.seconds),
            p.points.to_string(),
            format!("{}/{}", p.fg.m, p.fg.a),
            format!("{}/{}", p.two.m, p.two.a),
            format!("{}/{}", p.three.m, p.three.a),
            format!("{}/{}", p.ft.m, p.ft.a),
            p.fg.pct.map(|v| format!("{:.1}", v)).unwrap_or_default(),
            p.efg_pct.map(|v| format!("{:.1}", v)).unwrap_or_default(),
            p.rebounds.total.to_string(),
            p.rebounds.off.to_string(),
            p.rebounds.def.to_string(),
            p.assists.to_string(),
            p.steals.to_string(),
            p.blocks.to_string(),
            p.turnovers.to_string(),
            p.fouls.to_string(),
            p.plus_minus.to_string(),
            p.best_streak.to_string(),
            p.xfg.map(|v| format!("{:.1}", v)).unwrap_or_default(),
            format!("{:.1}", p.points_above_expected),
        ];
        lines.push(csv_row(row));
    }
    lines.join("\n")
}

pub fn events_to_csv(events: &[MatchEvent], m: &Match) -> String {
    let idx = player_index(m);
    let header = ["id", "tipo", "cuarto", "reloj", "t_seg", "equipo", "jugador", "detalle", "marcador_local", "marcador_visitante"];
    let mut lines = vec![header.join(";")];
    for ev in events {
        let team = if ev.event_type == "period" {
            String::new()
        } else {
            team_name(m, ev.side().unwrap_or(Side::Home))
        };
        let mut player = String::new();
        let mut detail = String::new();
        match ev.event_type.as_str() {
            "shot" => {
                player = player_name(&idx, ev.player_id());
                detail = format!(
                    "{} {} ({}){}{}",
                    if ev.is_made() { "Anotado" } else { "Fallado" },
                    ev.shot_type(),
                    zone_label(ev.zone()),
                    ev.assisted_by.as_ref().map(|a| format!(" · asist. {}", player_name(&idx, a))).unwrap_or_default(),
                    ev.blocked_by.as_ref().map(|b| format!(" · tapón {}", player_name(&idx, b))).unwrap_or_default(),
                );
            }
            "rebound" => {
                player = player_name(&idx, ev.player_id());
                detail = format!("Rebote {}", if ev.off_def.as_deref() == Some("off") { "ofensivo" } else { "defensivo" });
            }
            "turnover" => {
                player = player_name(&idx, ev.player_id());
                detail = format!(
                    "{}{}",
                    turnover_label(ev.kind()),
                    ev.stolen_by.as_ref().map(|s| format!(" · robo {}", player_name(&idx, s))).unwrap_or_default()
                );
            }
            "foul" => {
                player = player_name(&idx, ev.player_id());
                detail = foul_label(ev.kind()).to_string();
            }
            "timeout" => detail = "Tiempo muerto".to_string(),
            "sub" => {
                player = ev.player_in.as_ref().map(|p| player_name(&idx, p)).unwrap_or_default();
                detail = format!("Entra por {}", ev.player_out.as_ref().map(|p| player_name(&idx, p)).unwrap_or_default());
            }
            "period" => detail = ev.label().to_string(),
            "action" => {
                detail = format!(
                    "{}{}",
                    if !ev.detail().is_empty() { ev.detail().to_string() } else { action_kind_label(ev.kind()).to_string() },
                    match ev.t_end {
                        Some(t_end) if t_end > ev.t => format!(" ({:.1} s)", t_end - ev.t),
                        _ => String::new(),
                    }
                );
            }
            _ => {}
        }
        let sc = ev.score();
        let row = vec![
            ev.id.clone(),
            ev.event_type.clone(),
            ev.q.to_string(),
            format_clock(ev.clock),
            num(ev.t),
            team,
            player,
            detail,
            sc.home.to_string(),
            sc.away.to_string(),
        ];
        lines.push(csv_row(row));
    }
    lines.join("\n")
}
