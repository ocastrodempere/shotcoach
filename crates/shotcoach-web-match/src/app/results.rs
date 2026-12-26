use leptos::html;
use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use super::*;

pub(crate) fn timeline_pct(s: AppState, total_t: f64) -> f64 {
    let Some(ds) = s.dataset.get() else { return 0.0 };
    let events = replay_events(&ds);
    let cursor = s.cursor.get();
    let t = if cursor >= 0 {
        events.get(cursor as usize).map(|e| e.t).unwrap_or(0.0)
    } else {
        0.0
    };
    if total_t <= 0.0 {
        0.0
    } else {
        (t / total_t * 100.0).clamp(0.0, 100.0)
    }
}

pub(crate) fn timeline(s: AppState, total_t: f64, shots: Vec<MatchEvent>) -> AnyView {
    let track_ref = NodeRef::<html::Div>::new();
    let dragging = RwSignal::new(false);
    let pos_from_event = move |client_x: i32| -> f64 {
        let Some(el) = track_ref.get_untracked() else { return 0.0 };
        let rect = el.get_bounding_client_rect();
        if rect.width() <= 0.0 {
            return 0.0;
        }
        let x = (client_x as f64 - rect.left()).clamp(0.0, rect.width());
        x / rect.width() * total_t
    };
    let ticks = shots
        .iter()
        .map(|sh| {
            let left = format!("{}%", (sh.t / total_t * 100.0).clamp(0.0, 100.0));
            let class = format!("timeline-tick {}", sh.outcome.as_deref().unwrap_or("miss"));
            view! { <span class=class style=format!("left:{}", left)></span> }
        })
        .collect_view();
    view! {
        <div
            node_ref=track_ref
            class="timeline"
            role="slider"
            tabindex="0"
            aria-label="Línea temporal del partido"
            aria-valuemin="0"
            aria-valuemax=format!("{}", total_t)
            aria-valuenow=move || {
                let Some(ds) = s.dataset.get() else { return "0".to_string() };
                let events = replay_events(&ds);
                let cursor = s.cursor.get();
                let t = if cursor >= 0 { events.get(cursor as usize).map(|e| e.t.round() as i64).unwrap_or(0) } else { 0 };
                format!("{}", t)
            }
            on:pointerdown=move |ev: web_sys::PointerEvent| {
                if let Some(t) = ev.current_target() {
                    if let Ok(el) = t.dyn_into::<web_sys::Element>() {
                        let _ = el.set_pointer_capture(ev.pointer_id());
                    }
                }
                dragging.set(true);
                scrub_to(s, pos_from_event(ev.client_x()));
            }
            on:pointermove=move |ev: web_sys::PointerEvent| {
                if dragging.get_untracked() {
                    scrub_to(s, pos_from_event(ev.client_x()));
                }
            }
            on:pointerup=move |ev: web_sys::PointerEvent| {
                dragging.set(false);
                if let Some(t) = ev.current_target() {
                    if let Ok(el) = t.dyn_into::<web_sys::Element>() {
                        let _ = el.release_pointer_capture(ev.pointer_id());
                    }
                }
            }
            on:pointercancel=move |_| dragging.set(false)
            on:keydown=move |ev: web_sys::KeyboardEvent| {
                let key = ev.key();
                let Some(ds) = s.dataset.get_untracked() else { return };
                let events = replay_events(&ds);
                let cursor = s.cursor.get_untracked();
                let t_now = if cursor >= 0 { events.get(cursor as usize).map(|e| e.t).unwrap_or(0.0) } else { 0.0 };
                match key.as_str() {
                    "ArrowLeft" => { ev.prevent_default(); scrub_to(s, (t_now - 15.0).max(0.0)); }
                    "ArrowRight" => { ev.prevent_default(); scrub_to(s, (t_now + 15.0).min(total_t)); }
                    "Home" => { ev.prevent_default(); scrub_to(s, 0.0); }
                    "End" => { ev.prevent_default(); scrub_to(s, total_t); }
                    _ => {}
                }
            }
        >
            <div class="timeline-track">
                <div class="timeline-fill" style=move || format!("width:{}%", timeline_pct(s, total_t))></div>
                <span class="timeline-q" style="left:25%"></span>
                <span class="timeline-q" style="left:50%"></span>
                <span class="timeline-q" style="left:75%"></span>
                {ticks}
                <span class="timeline-thumb" style=move || format!("left:{}%", timeline_pct(s, total_t))></span>
            </div>
            <div class="timeline-marks">
                <span>"Q1"</span>
                <span>"Q2"</span>
                <span>"Q3"</span>
                <span>"Q4"</span>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn scoreboard(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let m = &ds.match_data;
    let events = replay_events(&ds);
    let cursor = s.cursor.get();
    let playing = s.playing.get();
    let current = if cursor >= 0 { events.get(cursor as usize) } else { None };
    let score = current.map(|e| e.score()).unwrap_or_default();
    let q = current.map(|e| e.q).unwrap_or(1);
    let clock = current.map(|e| e.clock).unwrap_or(m.quarter_seconds);
    let finished = cursor >= events.len() as i32 - 1;
    let status = if finished {
        "Final"
    } else if playing {
        "En juego"
    } else if cursor < 0 {
        "Listo"
    } else {
        "Pausa"
    };
    let status_class = if finished {
        "score-status".to_string()
    } else if playing {
        "score-status live".to_string()
    } else {
        "score-status".to_string()
    };
    view! {
        <div class="scorebar">
            <div class="team-block home">
                <div class="team-name">{team_dot(Side::Home, 9)}" "{team_name(m, Side::Home)}</div>
                <div class="team-sub">{format!("Local, {}", team_short(m, Side::Home))}</div>
            </div>
            <div class="score-center">
                <div class="score-line">
                    <span class="score-num home">{format!("{}", score.home)}</span>
                    <span class="score-sep">"–"</span>
                    <span class="score-num away">{format!("{}", score.away)}</span>
                </div>
                <div class="score-meta">
                    <span class="score-clock">{format!("Q{} {}", q, format_clock(clock))}</span>
                    <span class=status_class>{status}</span>
                </div>
            </div>
            <div class="team-block away">
                <div class="team-name">{team_name(m, Side::Away)}" "{team_dot(Side::Away, 9)}</div>
                <div class="team-sub">{format!("Visitante, {}", team_short(m, Side::Away))}</div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn shot_detail(s: AppState, shot: Option<MatchEvent>, can_edit: bool) -> AnyView {
    let Some(ds) = s.dataset.get_untracked() else { return empty_view() };
    let m = &ds.match_data;
    let idx = player_index(m);
    let Some(shot) = shot else {
        return view! {
            <div class="card hint-card">
                <div>
                    <b>"Aún no hay ningún tiro seleccionado"</b>
                    <p class="muted small">"Pulsa play para revivir el partido tiro a tiro o elige una jugada en «Jugadas»."</p>
                </div>
            </div>
        }
        .into_any();
    };
    let made = shot.is_made();
    let side = shot.team.unwrap_or(Side::Home);
    let para = shot.parabola();
    let flags = shot.flags();
    let sub = if shot.shot_type() == "FT" {
        "tiro libre".to_string()
    } else {
        format!(
            "{}, {}",
            if shot.shot_type() == "3P" { "triple" } else { "canasta de 2" },
            zone_label(shot.zone())
        )
    };
    let arc_label = if para.arc_type == "high" {
        "Alto"
    } else if para.arc_type == "normal" {
        "Normal"
    } else {
        "Plano"
    };
    let edit_id = shot.id.clone();
    let edit_btn = if can_edit {
        view! {
            <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| open_review(s, Some(edit_id.clone()))>
                "Editar tiro"
            </button>
        }
        .into_any()
    } else {
        empty_view()
    };
    let mut tags: Vec<AnyView> = Vec::new();
    if let Some(a) = shot.assisted_by.clone() {
        tags.push(chip("brand", format!("Asist. {}", player_name(&idx, &a))));
    }
    if let Some(b) = shot.blocked_by.clone() {
        tags.push(chip("miss", format!("Tapón {}", player_name(&idx, &b))));
    }
    if !made {
        if let Some(mt) = shot.miss_type.clone() {
            tags.push(chip("miss", miss_label(&mt)));
        }
    }
    if shot.and_one == Some(true) {
        tags.push(chip("gold", "Y adicional"));
    }
    if flags.fast_break {
        tags.push(chip("neutral", "Transición"));
    }
    if flags.second_chance {
        tags.push(chip("neutral", "2ª oportunidad"));
    }
    if flags.off_turnover {
        tags.push(chip("neutral", "Tras pérdida"));
    }
    if flags.clutch {
        tags.push(chip("brand", "Clutch"));
    }
    tags.push(chip("neutral", format!("Reloj posesión {} s", fmt_num(shot.shot_clock.unwrap_or(0.0), 0))));
    view! {
        <div class="card detail-card side-detail">
            <div class="detail-left">
                <div class="detail-head">
                    <div>
                        <div class="detail-title">
                            {player_name(&idx, shot.player_id())}" "<span class="muted">{format!("({})", team_short(m, side))}</span>
                        </div>
                        <div class="detail-sub">{format!("Q{} {}, {}", shot.q, format_clock(shot.clock), sub)}</div>
                    </div>
                    <div class="detail-actions">
                        {if made { chip("made", format!("Anotado +{}", shot.points())) } else { chip("miss", "Fallado") }}
                        {edit_btn}
                    </div>
                </div>
                <Shot3DView s=s source=Shot3DSource::Partido />
            </div>
            <div class="detail-right">
                <div class="metric-grid">
                    <div class="metric"><span>"Distancia"</span><b>{format!("{} m", fmt_f(shot.distance_m(), 1))}</b></div>
                    <div class="metric"><span>"Ángulo de entrada"</span><b>{format!("{}°", fmt_f(para.entry_angle_deg, 1))}</b></div>
                    <div class="metric"><span>"Apex"</span><b>{format!("{} m", fmt_f(para.apex_height_m, 2))}</b></div>
                    <div class="metric"><span>"Salida"</span><b>{format!("{} m", fmt_f(para.release_height_m, 2))}</b></div>
                    <div class="metric"><span>"Tiempo de vuelo"</span><b>{format!("{} s", fmt_f(para.flight_time_s, 2))}</b></div>
                    <div class="metric"><span>"Tipo de arco"</span><b>{arc_label}</b></div>
                    <div class="metric"><span>"xFG del tiro"</span><b>{format!("{}%", (para.xfg * 100.0).round() as i64)}</b></div>
                    <div class="metric"><span>"Tipo de jugada"</span><b>{shot.play_type().to_string()}</b></div>
                </div>
                <div class="detail-tags">{tags}</div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn live_stats(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let events = replay_events(&ds);
    let cursor = s.cursor.get();
    let up_to: Vec<MatchEvent> = if cursor >= 0 {
        events[..((cursor as usize + 1).min(events.len()))].to_vec()
    } else {
        Vec::new()
    };
    let (h, a) = compute_both_team_stats(&up_to);
    let fmt = |v: Option<f64>| match v {
        Some(x) => format!("{}%", x.round() as i64),
        None => "–".to_string(),
    };
    let rows = [
        ("Puntos", format!("{}", h.points), format!("{}", a.points)),
        ("TC%", fmt(h.fg.pct), fmt(a.fg.pct)),
        ("T2%", fmt(h.two.pct), fmt(a.two.pct)),
        ("T3%", fmt(h.three.pct), fmt(a.three.pct)),
        ("TL%", fmt(h.ft.pct), fmt(a.ft.pct)),
        ("Rebotes", format!("{}", h.rebounds.total), format!("{}", a.rebounds.total)),
        ("Asistencias", format!("{}", h.assists), format!("{}", a.assists)),
        ("Pérdidas", format!("{}", h.turnovers), format!("{}", a.turnovers)),
    ];
    let m = &ds.match_data;
    let row_views = rows
        .iter()
        .map(|(label, hv, av)| {
            view! {
                <div class="live-row">
                    <b class="home-val">{hv.clone()}</b>
                    <span>{*label}</span>
                    <b class="away-val">{av.clone()}</b>
                </div>
            }
        })
        .collect_view();
    view! {
        <div class="card pad side-card">
            <div class="card-head">
                <h3>"Estadísticas en directo"</h3>
                <span class="muted small">"hasta la jugada actual"</span>
            </div>
            <div class="live-head">
                <span class="home-val">{team_short(m, Side::Home)}</span>
                <span></span>
                <span class="away-val">{team_short(m, Side::Away)}</span>
            </div>
            {row_views}
        </div>
    }
    .into_any()
}

pub(crate) fn streak_panel(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let m = &ds.match_data;
    let events = replay_events(&ds);
    let cursor = s.cursor.get();
    let up_to: Vec<MatchEvent> = if cursor >= 0 {
        events[..((cursor as usize + 1).min(events.len()))].to_vec()
    } else {
        Vec::new()
    };
    let streaks = compute_streaks(&up_to, m);
    let idx = player_index(m);
    let last_scoring_idx = up_to
        .iter()
        .rposition(|e| e.is_shot() && e.is_made())
        .map(|i| i as i32)
        .unwrap_or(-1);
    let last_run = streaks.runs.last().cloned();
    let active = last_run.filter(|r| r.points >= 2 && cursor - last_scoring_idx <= 2);
    let best_home = streaks.team_make_streaks.get("home").cloned().flatten();
    let best_away = streaks.team_make_streaks.get("away").cloned().flatten();
    let active_view = match active {
        Some(run) => {
            let color = if run.team == Side::Home { "var(--home)" } else { "var(--away)" };
            let scorers = run
                .scorers
                .iter()
                .map(|sc| format!("{} {}", player_name(&idx, &sc.player_id), sc.points))
                .collect::<Vec<_>>()
                .join(", ");
            view! {
                <div class="active-run">
                    <div class="active-run-score" style=format!("color:{}", color)>{format!("{}-0", run.points)}</div>
                    <div>
                        <b>{team_name(m, run.team)}</b>
                        <div class="muted small">{scorers}</div>
                    </div>
                </div>
            }
            .into_any()
        }
        None => view! { <p class="muted small">"Sin racha activa en este punto del partido."</p> }.into_any(),
    };
    let home_row = match best_home {
        Some(st) => view! {
            <div class="mini-row">
                {chip("home", team_short(m, Side::Home))}
                <span>"Mejor racha de aciertos: "<b>{format!("{} {}", st.count, if st.count == 1 { "seguida" } else { "seguidas" })}</b>{format!(" (Q{})", st.q)}</span>
            </div>
        }
        .into_any(),
        None => empty_view(),
    };
    let away_row = match best_away {
        Some(st) => view! {
            <div class="mini-row">
                {chip("away", team_short(m, Side::Away))}
                <span>"Mejor racha de aciertos: "<b>{format!("{} {}", st.count, if st.count == 1 { "seguida" } else { "seguidas" })}</b>{format!(" (Q{})", st.q)}</span>
            </div>
        }
        .into_any(),
        None => empty_view(),
    };
    view! {
        <div class="card pad side-card">
            <div class="card-head">
                <h3>"Rachas"</h3>
            </div>
            {active_view}
            <div class="mini-list">
                {home_row}
                {away_row}
                <div class="mini-row">
                    {chip("neutral", "Liderato")}
                    <span><b>{format!("{}", streaks.lead_changes.len())}</b>" cambios, "<b>{format!("{}", streaks.ties)}</b>" empates"</span>
                </div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn mini_feed(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let m = &ds.match_data;
    let idx = player_index(m);
    let events = replay_events(&ds);
    let cursor = s.cursor.get();
    let up_to: Vec<MatchEvent> = if cursor >= 0 {
        events[..((cursor as usize + 1).min(events.len()))].to_vec()
    } else {
        Vec::new()
    };
    let last: Vec<&MatchEvent> = up_to.iter().rev().take(6).collect();
    let items = last
        .iter()
        .map(|ev| {
            let id = ev.id.clone();
            let text = short_event(ev, m, &idx);
            let sc = ev.score();
            let side = ev.team.unwrap_or(Side::Home);
            view! {
                <button type="button" class="feed-item" on:click=move |_| play_single(s, &id.clone())>
                    <span class="feed-clock">{format_clock(ev.clock)}</span>
                    {if ev.event_type != "period" { team_dot(side, 8) } else { empty_view() }}
                    <span class="feed-text">{text}</span>
                    <span class="feed-score">{format!("{}–{}", sc.home, sc.away)}</span>
                </button>
            }
        })
        .collect_view();
    view! {
        <div class="card pad side-card">
            <div class="card-head">
                <h3>"Últimas jugadas"</h3>
            </div>
            {if last.is_empty() {
                view! { <p class="muted small">"Pulsa play para empezar el replay."</p> }.into_any()
            } else {
                empty_view()
            }}
            <div class="feed-list">{items}</div>
        </div>
    }
    .into_any()
}

pub(crate) fn partido_tab(s: AppState) -> AnyView {
    let meta_line = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let date_str = format_date_es(&m.date);
        let line = [m.competition.clone(), date_str, m.venue.clone()]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(". ");
        let cam = camera_line(&ds.meta);
        view! {
            <p class="match-meta">
                {line}
                {if !cam.is_empty() {
                    view! { <span class="cam-note">{format!(" · {}", cam)}</span> }.into_any()
                } else {
                    empty_view()
                }}
            </p>
        }
        .into_any()
    };

    let focus_seg = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let sh = team_short(m, Side::Home);
        let sa = team_short(m, Side::Away);
        let current = s.focus.get();
        segmented(
            "Pista",
            &current,
            &[("all", "Todos"), ("home", sh.as_str()), ("away", sa.as_str())],
            Callback::new(move |v: String| s.focus.set(v)),
        )
    };

    let focus_note = move || {
        let Some(ds) = s.dataset.get() else { return String::new() };
        let m = &ds.match_data;
        let f = s.focus.get();
        if f == "all" {
            "Pista completa, dos aros".to_string()
        } else {
            let side = if f == "away" { Side::Away } else { Side::Home };
            format!("Medio campo de {}", team_short(m, side))
        }
    };

    let badge = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let idx = player_index(m);
        let events = replay_events(&ds);
        let cursor = s.cursor.get();
        if cursor < 0 {
            return empty_view();
        }
        let Some(ev) = events.get(cursor as usize) else { return empty_view() };
        let side = ev.team.unwrap_or(Side::Home);
        let color = if side == Side::Home { "var(--team-home-arena)" } else { "var(--team-away-arena)" };
        let text = banner_text(ev, m, &idx);
        view! {
            <div class="court-badge top-left" style=format!("border-left-color:{}", color)>
                {team_dot(side, 8)}
                <span>{text}</span>
            </div>
        }
        .into_any()
    };

    let run_badge = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let events = replay_events(&ds);
        let cursor = s.cursor.get();
        let up_to: Vec<MatchEvent> = if cursor >= 0 {
            events[..((cursor as usize + 1).min(events.len()))].to_vec()
        } else {
            Vec::new()
        };
        let streaks = compute_streaks(&up_to, m);
        let last_scoring_idx = up_to.iter().rposition(|e| e.is_shot() && e.is_made()).map(|i| i as i32).unwrap_or(-1);
        let Some(last_run) = streaks.runs.last() else { return empty_view() };
        if last_run.points >= 6 && cursor - last_scoring_idx <= 2 {
            view! {
                <div class="court-badge streak top-right">
                    {format!("Racha {} {}-0", team_short(m, last_run.team), last_run.points)}
                </div>
            }
            .into_any()
        } else {
            empty_view()
        }
    };

    let legend = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let focus = s.focus.get();
        view! {
            <div class="court-legend">
                <span><i class="lg-dot made"></i>" Anotado"</span>
                <span><i class="lg-dot miss"></i>" Fallado"</span>
                {if focus != "away" {
                    view! { <span>{team_dot(Side::Home, 8)}" Aro "{team_short(m, Side::Home)}</span> }.into_any()
                } else {
                    empty_view()
                }}
                {if focus != "home" {
                    view! { <span>{team_dot(Side::Away, 8)}" Aro "{team_short(m, Side::Away)}</span> }.into_any()
                } else {
                    empty_view()
                }}
            </div>
        }
        .into_any()
    };

    let controls = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let m = &ds.match_data;
        let total_t = (m.quarters.max(1) as f64) * m.quarter_seconds;
        let events = replay_events(&ds);
        let all_shots: Vec<MatchEvent> = ds.events.iter().filter(|e| e.is_shot()).cloned().collect();
        let cursor = s.cursor.get();
        let playing = s.playing.get();
        let speed = s.speed.get();
        let speed_str = format!("{}", speed);
        let speed_seg = segmented(
            "Velocidad de reproducción",
            &speed_str,
            &[("0.5", "0,5×"), ("1", "1×"), ("2", "2×"), ("4", "4×")],
            Callback::new(move |v: String| {
                if let Ok(f) = v.parse::<f64>() {
                    s.speed.set(f);
                }
            }),
        );
        view! {
            <div class="controls">
                <div class="controls-row">
                    <button type="button" class="btn btn-icon" on:click=move |_| step_by(s, -1) aria-label="Jugada anterior" title="Anterior">"◀"</button>
                    <button type="button" class="play-btn" on:click=move |_| toggle_play(s) aria-label=if playing { "Pausar" } else { "Reproducir" }>
                        {if playing { "⏸" } else { "▶" }}
                    </button>
                    <button type="button" class="btn btn-icon" on:click=move |_| step_by(s, 1) aria-label="Jugada siguiente" title="Siguiente">"▶"</button>
                    <button type="button" class="btn btn-icon" on:click=move |_| reset_replay(s) aria-label="Reiniciar replay" title="Reiniciar">"↺"</button>
                    <span class="spacer"></span>
                    <span class="muted small hide-sm">"Velocidad"</span>
                    {speed_seg}
                    <span class="muted small tabular">{format!("{}/{}", cursor + 1, events.len())}</span>
                </div>
                {timeline(s, total_t, all_shots)}
            </div>
        }
        .into_any()
    };

    let detail = move || {
        let Some(ds) = s.dataset.get() else { return empty_view() };
        let events = replay_events(&ds);
        let cursor = s.cursor.get();
        let anim = s.anim.get();
        let anim_shot = anim.and_then(|a| events.get(a.index as usize).filter(|e| e.is_shot()).cloned());
        let current_shot = if let Some(sh) = anim_shot {
            Some(sh)
        } else if cursor >= 0 {
            events[..((cursor as usize + 1).min(events.len()))]
                .iter()
                .rev()
                .find(|e| e.is_shot())
                .cloned()
        } else {
            None
        };
        let can_edit = s.status.get().map(|st| st.status == "done").unwrap_or(true);
        shot_detail(s, current_shot, can_edit)
    };

    view! {
        <div class="stack">
            <div class="replay-grid">
                <div class="stack">
                    {meta_line}
                    <div class="arena">
                        {move || scoreboard(s)}
                        <div class="arena-focus">
                            <span class="arena-focus-label">"Pista"</span>
                            {focus_seg}
                            <span class="spacer"></span>
                            <span class="arena-focus-note">{focus_note}</span>
                        </div>
                        <div class="court-wrap">
                            <Court3D s=s />
                            {badge}
                            {run_badge}
                            {legend}
                        </div>
                        {controls}
                    </div>
                </div>
                <aside class="side-sheet">
                    {detail}
                    {move || live_stats(s)}
                    {move || streak_panel(s)}
                    {move || mini_feed(s)}
                </aside>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn live_banner(s: AppState) -> AnyView {
    let Some(st) = s.status.get() else { return empty_view() };
    if st.status == "done" {
        return empty_view();
    }
    let error = s.error.get();
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let progress = st.progress.round() as i64;
    let shots = if st.shots > 0 { st.shots } else { ds.meta.get("shots").and_then(|v| v.as_i64()).unwrap_or(0) };
    let is_err = error.is_some();
    let msg = match &error {
        Some(e) => e.clone(),
        None => format!("{}% · {} tiros detectados. Los datos se actualizan solos.", progress, shots),
    };
    view! {
        <div class=if is_err { "live-banner error" } else { "live-banner" } role="status">
            <div class="live-banner-main">
                <span class="live-dot"></span>
                <b>{if is_err { "Análisis con error" } else { "Analizando el partido…" }}</b>" "
                <span class="muted small">{msg}</span>
                <span class="spacer"></span>
                <span class="live-pct">{format!("{}%", progress)}</span>
            </div>
            <div class="progress" aria-hidden="true"><i style=format!("width:{}%", progress)></i></div>
            <p class="muted small">
                {if is_err {
                    "Se muestran los datos parciales disponibles. Vuelve a subir el vídeo para reintentar."
                } else {
                    "Datos parciales: los tiros y las estadísticas se actualizan solos conforme avanza el análisis."
                }}
            </p>
        </div>
    }
    .into_any()
}

pub(crate) fn results_view(s: AppState) -> AnyView {
    let on_toggle = Callback::new(move |_: ()| {
        let next = if s.theme.get_untracked() == "dark" { "light" } else { "dark" };
        s.theme.set(next.to_string());
    });
    let actions = view! {
        <>
            <button type="button" class="btn btn-secondary" on:click=move |_| s.video_open.set(true)><span>"Vídeo original"</span></button>
            <button type="button" class="btn btn-secondary" on:click=move |_| open_review(s, None)><span>"Revisar jugadas"</span></button>
            <button type="button" class="btn btn-secondary" on:click=move |_| new_match(s)><span>"Subir otro partido"</span></button>
            <button type="button" class="btn btn-primary" on:click=move |_| s.tab.set("datos".to_string())><span>"Exportar datos"</span></button>
        </>
    }
    .into_any();
    let top = topbar(s.theme, on_toggle, actions);
    let tabs = TABS
        .iter()
        .map(|(id, label)| {
            let id = id.to_string();
            let label = label.to_string();
            let id2 = id.clone();
            view! {
                <button
                    type="button"
                    role="tab"
                    aria-selected=move || if s.tab.get() == id { "true" } else { "false" }
                    class="tab"
                    on:click=move |_| {
                        if id2 != "partido" {
                            s.playing.set(false);
                        }
                        s.tab.set(id2.clone());
                    }
                >{label}</button>
            }
        })
        .collect_view();
    view! {
        <div class="app">
            {top}
            <main class="main">
                {move || live_banner(s)}
                <nav class="tabs" role="tablist" aria-label="Secciones del análisis">{tabs}</nav>
                {move || match s.tab.get().as_str() {
                    "mapa" => map_tab(s),
                    "porcentajes" => stats_tab(s),
                    "rachas" => streaks_tab(s),
                    "jugadas" => plays_tab(s),
                    "datos" => data_tab(s),
                    _ => partido_tab(s),
                }}
            </main>
            {move || {
                let Some(ds) = s.dataset.get() else { return empty_view() };
                let shots = ds.events.iter().filter(|e| e.is_shot()).count();
                let detector = ds.meta.get("detector").and_then(|v| v.as_str()).unwrap_or("").to_string();
                view! {
                    <footer class="footer">
                        <span>{format!("ShotCoach {} · análisis de partido", shotcoach_version::short())}</span>
                        <span>{format!("{}, {} tiros, detector {}", ds.match_data.competition, shots, detector)}</span>
                    </footer>
                }.into_any()
            }}
        </div>
    }
    .into_any()
}
