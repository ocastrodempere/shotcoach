use std::collections::HashMap;

use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use crate::logic::export::*;
use super::*;

pub(crate) fn chip(tone: &str, text: impl Into<String>) -> AnyView {
    let class = format!("chip chip-{}", tone);
    let text = text.into();
    view! { <span class=class>{text}</span> }.into_any()
}

pub(crate) fn team_dot(side: Side, size: i32) -> AnyView {
    let bg = if side == Side::Home { "var(--home)" } else { "var(--away)" };
    let style = format!("width:{}px;height:{}px;background:{}", size, size, bg);
    view! { <span class="team-dot" style=style aria-hidden="true"></span> }.into_any()
}

pub(crate) fn segmented(label: &str, value: &str, options: &[(&str, &str)], on_change: Callback<String>) -> AnyView {
    let label = label.to_string();
    let buttons = options
        .iter()
        .map(|(v, l)| {
            let v = v.to_string();
            let l = l.to_string();
            let pressed = v.as_str() == value;
            let v2 = v.clone();
            view! {
                <button
                    type="button"
                    aria-pressed=if pressed { "true" } else { "false" }
                    on:click=move |_| on_change.run(v2.clone())
                >{l}</button>
            }
        })
        .collect_view();
    view! { <div class="seg" role="group" aria-label=label>{buttons}</div> }.into_any()
}

pub(crate) fn kpi(label: &str, value: String, sub: String, accent: bool) -> AnyView {
    let label = label.to_string();
    let class = if accent { "kpi-value accent" } else { "kpi-value" };
    view! {
        <div class="kpi card">
            <div class="kpi-label">{label}</div>
            <div class=class>{value}</div>
            <div class="kpi-sub">{sub}</div>
        </div>
    }
    .into_any()
}

pub(crate) fn signed_i(n: i64) -> String {
    if n > 0 {
        format!("+{}", n)
    } else {
        format!("{}", n)
    }
}

pub(crate) fn signed_f(n: f64) -> String {
    if n > 0.0 {
        format!("+{}", n)
    } else {
        format!("{}", n)
    }
}

pub(crate) fn fmt_f(v: f64, d: usize) -> String {
    format!("{:.*}", d, v).replace('.', ",")
}

pub(crate) fn fmt_num(v: f64, d: usize) -> String {
    format!("{:.*}", d, v)
}

pub(crate) fn empty_view() -> AnyView {
    view! { <></> }.into_any()
}

pub(crate) fn topbar(theme: RwSignal<String>, on_toggle: Callback<()>, actions: AnyView) -> AnyView {
    view! {
        <header class="topbar">
            <div class="topbar-inner">
                <a class="back-link" href="/" aria-label="Volver al inicio">"‹ Volver"</a>
                <div class="brand">
                    <img class="brand-mark" src="/brand/andromeda-mark.png" alt="" width="30" height="30" />
                    <div>
                        <p class="brand-name">"ShotCoach"</p>
                        <p class="brand-sub">"Análisis de partido"</p>
                    </div>
                </div>
                <div class="top-actions">
                    <button
                        type="button"
                        class="btn btn-secondary btn-icon"
                        on:click=move |_| on_toggle.run(())
                        aria-label=move || if theme.get() == "dark" { "Cambiar a tema claro" } else { "Cambiar a tema oscuro" }
                        title=move || if theme.get() == "dark" { "Tema claro" } else { "Tema oscuro" }
                    >
                        "◐"
                    </button>
                    {actions}
                </div>
            </div>
        </header>
    }
    .into_any()
}

pub(crate) fn footer() -> AnyView {
    view! {
        <footer class="footer">
            <span>{format!("ShotCoach {} · análisis de partido", shotcoach_version::short())}</span>
            <span>"Procesado local, sin subir el vídeo a la nube."</span>
        </footer>
    }
    .into_any()
}

pub(crate) fn format_date_es(date: &str) -> String {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return date.to_string();
    }
    let Ok(y) = parts[0].parse::<i64>() else { return date.to_string() };
    let Ok(m) = parts[1].parse::<i64>() else { return date.to_string() };
    let Ok(d) = parts[2].parse::<i64>() else { return date.to_string() };
    let months = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    let month = months.get((m - 1).clamp(0, 11) as usize).copied().unwrap_or("");
    format!("{} {} {}", d, month, y)
}

pub(crate) fn camera_line(meta: &serde_json::Value) -> String {
    let cam = meta.get("camera").cloned().unwrap_or(serde_json::Value::Null);
    if cam.get("mode").and_then(|v| v.as_str()) != Some("tracking") {
        return String::new();
    }
    let coverage = cam.get("coverage").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let mut s = format!("Cámara móvil (PTZ) · seguimiento {}%", (coverage * 100.0).round() as i64);
    if let Some(rt) = cam.get("refTime").and_then(|v| v.as_f64()) {
        s.push_str(&format!(" · referencia {} s", rt.round() as i64));
    }
    if let Some(count) = meta.get("actions").and_then(|a| a.get("count")).and_then(|v| v.as_i64()) {
        if count > 0 {
            s.push_str(&format!(" · {} acciones", count));
        }
    }
    s
}

pub(crate) const BOX_COLS: [(&str, &str); 15] = [
    ("name", "Jugador"),
    ("seconds", "MIN"),
    ("points", "PTS"),
    ("fg", "TC"),
    ("three", "T3"),
    ("ft", "TL"),
    ("fgPct", "TC%"),
    ("reb", "REB"),
    ("ast", "AST"),
    ("stl", "ROB"),
    ("blk", "TAP"),
    ("tov", "PER"),
    ("pf", "FP"),
    ("pm", "±"),
    ("streak", "Racha"),
];

pub(crate) fn player_sort_val(p: &PlayerStats, key: &str) -> f64 {
    match key {
        "seconds" => p.seconds,
        "points" => p.points as f64,
        "fg" => p.fg.m as f64,
        "three" => p.three.m as f64,
        "ft" => p.ft.m as f64,
        "fgPct" => p.fg.pct.unwrap_or(-1.0),
        "reb" => p.rebounds.total as f64,
        "ast" => p.assists as f64,
        "stl" => p.steals as f64,
        "blk" => p.blocks as f64,
        "tov" => p.turnovers as f64,
        "pf" => p.fouls as f64,
        "pm" => p.plus_minus as f64,
        "streak" => p.best_streak as f64,
        _ => p.points as f64,
    }
}

pub(crate) fn player_cell(p: &PlayerStats, key: &str) -> String {
    match key {
        "seconds" => format_minutes(p.seconds),
        "points" => format!("{}", p.points),
        "fg" => format!("{}/{}", p.fg.m, p.fg.a),
        "three" => format!("{}/{}", p.three.m, p.three.a),
        "ft" => format!("{}/{}", p.ft.m, p.ft.a),
        "fgPct" => fmt_pct(p.fg.pct, 0),
        "reb" => format!("{}", p.rebounds.total),
        "ast" => format!("{}", p.assists),
        "stl" => format!("{}", p.steals),
        "blk" => format!("{}", p.blocks),
        "tov" => format!("{}", p.turnovers),
        "pf" => format!("{}", p.fouls),
        "pm" => signed_i(p.plus_minus),
        "streak" => format!("{}", p.best_streak),
        _ => p.name.clone(),
    }
}

pub(crate) fn event_description(
    ev: &MatchEvent,
    m: &Match,
    idx: &HashMap<String, (Player, Side)>,
) -> (String, String, String) {
    let neutral = "neutral".to_string();
    if ev.event_type == "shot" {
        let p = player_name(idx, ev.player_id());
        let made = ev.is_made();
        let tone = if made { "made" } else { "miss" }.to_string();
        if ev.shot_type() == "FT" {
            return (
                format!("{} {} el tiro libre", p, if made { "anota" } else { "falla" }),
                String::new(),
                tone,
            );
        }
        let kind = if ev.shot_type() == "3P" { "triple" } else { "canasta de 2" };
        let mut extras: Vec<String> = vec![zone_label(ev.zone()).to_string(), ev.play_type().to_string()];
        if let Some(a) = ev.assisted_by.as_ref() {
            extras.push(format!("asist. {}", player_name(idx, a)));
        }
        if let Some(b) = ev.blocked_by.as_ref() {
            extras.push(format!("tapón de {}", player_name(idx, b)));
        }
        if !made {
            if let Some(mt) = ev.miss_type.as_ref() {
                extras.push(miss_label(mt).to_string());
            }
        }
        if ev.and_one == Some(true) {
            extras.push("y adicional".to_string());
        }
        return (
            format!("{} {} {}", p, if made { "anota" } else { "falla" }, kind),
            extras.join(", "),
            tone,
        );
    }
    if ev.event_type == "rebound" {
        return (
            format!(
                "{} captura rebote {}",
                player_name(idx, ev.player_id()),
                if ev.off_def.as_deref() == Some("off") { "ofensivo" } else { "defensivo" }
            ),
            String::new(),
            neutral,
        );
    }
    if ev.event_type == "turnover" {
        return (
            format!("{}, {}", player_name(idx, ev.player_id()), turnover_label(ev.kind())),
            ev.stolen_by
                .as_ref()
                .map(|s| format!("Robo de {}", player_name(idx, s)))
                .unwrap_or_default(),
            neutral,
        );
    }
    if ev.event_type == "foul" {
        return (
            format!("{}, {}", player_name(idx, ev.player_id()), foul_label(ev.kind())),
            ev.on_player
                .as_ref()
                .map(|s| format!("Sobre {}", player_name(idx, s)))
                .unwrap_or_default(),
            neutral,
        );
    }
    if ev.event_type == "timeout" {
        return (
            format!("Tiempo muerto {}", team_name(m, ev.team.unwrap_or(Side::Home))),
            String::new(),
            neutral,
        );
    }
    if ev.event_type == "sub" {
        return (
            format!(
                "Cambio {}: entra {}",
                team_short(m, ev.team.unwrap_or(Side::Home)),
                player_name(idx, ev.player_in.as_deref().unwrap_or(""))
            ),
            format!("Sale {}", player_name(idx, ev.player_out.as_deref().unwrap_or(""))),
            neutral,
        );
    }
    if ev.event_type == "action" {
        let label = action_kind_label(ev.kind()).to_string();
        let team = team_name(m, ev.team.unwrap_or(Side::Home));
        let dur = match ev.t_end {
            Some(te) if te > ev.t => format!(" · {} s", fmt_f(te - ev.t, 1)),
            _ => String::new(),
        };
        let detail = if ev.detail().is_empty() { label.clone() } else { ev.detail().to_string() };
        if ev.kind() == "ataque" {
            return (format!("{}: {}", team, detail), format!("Posesión{}", dur), neutral);
        }
        if ev.kind() == "rebote" {
            return (format!("{}: {}", team, detail), label, neutral);
        }
        return (detail, format!("{} · {}{}", label, team, dur), neutral);
    }
    (ev.label().to_string(), String::new(), neutral)
}
