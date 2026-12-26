use std::collections::HashMap;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::export::*;
use crate::logic::pdf::build_actions_pdf;
use super::*;

pub(crate) const PLAYS_PAGE: usize = 15;

pub(crate) fn plays_tab(s: AppState) -> AnyView {
    view! {
        <>
            {move || plays_body(s)}
            {move || match s.plays_clip.get() {
                Some(id) => {
                    let Some(ds) = s.dataset.get_untracked() else { return empty_view() };
                    let Some(ev) = ds.events.iter().find(|e| e.id == id).cloned() else { return empty_view() };
                    clip_modal(s, ev, s.clip_video_ref)
                }
                None => empty_view(),
            }}
        </>
    }
    .into_any()
}

pub(crate) fn slugify(id: &str) -> String {
    let base = if id.is_empty() { "partido" } else { id };
    let mut out = String::new();
    let mut last_dash = false;
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

pub(crate) fn export_clips_zip(s: AppState, job_id: String, ids: Vec<String>, filename: String) {
    s.plays_zip_busy.set(true);
    s.plays_zip_error.set(None);
    wasm_bindgen_futures::spawn_local(async move {
        let mut i = 0;
        while i < ids.len() {
            let end = (i + 60).min(ids.len());
            if let Err(e) = post_clips(&job_id, &ids[i..end]).await {
                s.plays_zip_error.set(Some(e));
                s.plays_zip_busy.set(false);
                return;
            }
            i = end;
        }
        let query = ids
            .iter()
            .map(|id| format!("ids={}", js_sys::encode_uri_component(id).as_string().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!("/api/match/jobs/{}/export.zip?{}", job_id, query);
        let resp_val = match wasm_bindgen_futures::JsFuture::from(win().fetch_with_str(&url)).await {
            Ok(v) => v,
            Err(e) => {
                s.plays_zip_error.set(Some(format!("{:?}", e)));
                s.plays_zip_busy.set(false);
                return;
            }
        };
        let resp: Response = resp_val.unchecked_into();
        if !resp.ok() {
            let msg = error_from(&resp).await;
            s.plays_zip_error.set(Some(msg));
            s.plays_zip_busy.set(false);
            return;
        }
        match resp.blob() {
            Ok(p) => match wasm_bindgen_futures::JsFuture::from(p).await {
                Ok(b) => {
                    let blob: Blob = b.unchecked_into();
                    if !download_blob(&filename, &blob) {
                        s.plays_zip_error.set(Some("No se pudo descargar el archivo".to_string()));
                    }
                }
                Err(e) => s.plays_zip_error.set(Some(format!("{:?}", e))),
            },
            Err(e) => s.plays_zip_error.set(Some(format!("{:?}", e))),
        }
        s.plays_zip_busy.set(false);
    });
}

pub(crate) fn plays_body(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else {
        return empty_view();
    };
    let m = &ds.match_data;
    let events = &ds.events;
    let idx = player_index(m);
    let team = s.plays_team.get();
    let quarter = s.plays_quarter.get();
    let action = s.plays_action.get();
    let outcome = s.plays_outcome.get();
    let player = s.plays_player.get();
    let zone = s.plays_zone.get();
    let play_type = s.plays_play_type.get();
    let expanded = s.plays_expanded.get();
    let export_format = s.plays_format.get();
    let zip_busy = s.plays_zip_busy.get();
    let zip_error = s.plays_zip_error.get();
    let job_id = s.job.get_untracked().map(|j| j.id).unwrap_or_default();
    let zip_ready = m.status == "final";

    let filtered: Vec<&MatchEvent> = events
        .iter()
        .filter(|ev| {
            if ev.event_type == "period" {
                return false;
            }
            if team != "all" && ev.team.map(|t| t.as_str()) != Some(team.as_str()) {
                return false;
            }
            if quarter != 0 && ev.q != quarter as i64 {
                return false;
            }
            if action != "all" {
                if let Some(kind) = action.strip_prefix("action:") {
                    if ev.event_type != "action" || ev.kind() != kind {
                        return false;
                    }
                } else if action == "action" {
                    if ev.event_type != "action" {
                        return false;
                    }
                } else if action == "2P" || action == "3P" || action == "FT" {
                    if ev.event_type != "shot" || ev.shot_type() != action {
                        return false;
                    }
                } else if ev.event_type != action {
                    return false;
                }
            }
            if outcome != "all" && (ev.event_type != "shot" || ev.outcome.as_deref() != Some(outcome.as_str())) {
                return false;
            }
            if zone != "all" && (ev.event_type != "shot" || ev.zone() != zone) {
                return false;
            }
            if play_type != "all" && (ev.event_type != "shot" || ev.play_type() != play_type) {
                return false;
            }
            if player != "all" {
                if matches!(ev.event_type.as_str(), "shot" | "rebound" | "turnover" | "foul") {
                    if ev.player_id() != player {
                        return false;
                    }
                } else if ev.event_type == "sub" {
                    if ev.player_in.as_deref() != Some(player.as_str()) && ev.player_out.as_deref() != Some(player.as_str()) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            true
        })
        .collect();
    let total_actions = events.iter().filter(|e| e.event_type != "period").count();
    let slug = slugify(&m.id);
    let filter_summary = format!(
        "{} · {} · {} · {} · {} · {} · {}",
        if team == "all" { "Equipo: ambos".to_string() } else { format!("Equipo: {}", team_name(m, Side::from_str(&team).unwrap_or(Side::Home))) },
        if quarter == 0 { "Cuarto: todos".to_string() } else { format!("Cuarto: Q{}", quarter) },
        if action == "all" {
            "Acción: todas".to_string()
        } else if let Some(kind) = action.strip_prefix("action:") {
            format!("Acción: {}", action_kind_label(kind))
        } else if action == "action" {
            "Acción: acciones detectadas".to_string()
        } else {
            format!("Acción: {}", action)
        },
        if outcome == "all" { "Resultado: todos".to_string() } else if outcome == "made" { "Resultado: anotados".to_string() } else { "Resultado: fallados".to_string() },
        if player == "all" { "Jugador: todos".to_string() } else { format!("Jugador: {}", player_name(&idx, &player)) },
        if zone == "all" { "Zona: todas".to_string() } else { format!("Zona: {}", zone_label(&zone)) },
        if play_type == "all" { "Tipo de jugada: todos".to_string() } else { format!("Tipo de jugada: {}", play_type) },
    );

    let streaks = compute_streaks(events, m);
    let mut run_by_shot: HashMap<String, i64> = HashMap::new();
    for r in &streaks.runs {
        if r.points >= 6 {
            for sid in &r.shot_ids {
                run_by_shot.insert(sid.clone(), r.points);
            }
        }
    }

    let filtered_owned: Vec<MatchEvent> = filtered.iter().map(|e| (*e).clone()).collect();
    let export_ids: Vec<String> = filtered.iter().map(|e| e.id.clone()).collect();
    let export_count = filtered.len();
    let export_slug = slug.clone();
    let export_summary = filter_summary.clone();
    let export_m = m.clone();
    let export_meta = ds.meta.clone();
    let export_events = filtered_owned.clone();
    let export_team = team.clone();
    let export_quarter = quarter;
    let export_action = action.clone();
    let export_outcome = outcome.clone();
    let export_player = player.clone();
    let export_zone = zone.clone();
    let export_play_type = play_type.clone();
    let export_format_c = export_format.clone();
    let export_selection = Callback::new(move |_: ()| {
        if export_count == 0 {
            return;
        }
        let item = if export_format_c == "pdf" {
            let report = build_actions_pdf(&export_m, &export_events, Some("Acciones filtradas"), Some(&export_meta));
            let kb = (report.content.len() as f64 / 1024.0).round() as i64;
            ExportItem {
                id: "plays-pdf".into(),
                title: "Acciones filtradas".into(),
                format: "PDF".into(),
                filename: report.filename,
                mime: "application/pdf".into(),
                content: String::new(),
                bytes: Some(report.content),
                desc: format!("Listado de {} acciones filtradas ({}).", export_count, export_summary),
                meta: format!("{} KB, A4", kb),
            }
        } else if export_format_c == "csv" {
            let csv = events_to_csv(&export_events, &export_m);
            let rows = csv.lines().count().saturating_sub(1);
            ExportItem {
                id: "plays-csv".into(),
                title: "Acciones filtradas".into(),
                format: "CSV".into(),
                filename: format!("{}-acciones-filtradas.csv", export_slug),
                mime: "text/csv".into(),
                content: csv,
                bytes: None,
                desc: format!("Una fila por acción filtrada ({}).", export_summary),
                meta: format!("{} filas, 10 columnas", rows),
            }
        } else {
            let payload = serde_json::json!({
                "schema": "shotcoach.match.v1",
                "generatedAt": iso_now(),
                "match": export_m,
                "filters": {
                    "team": export_team,
                    "quarter": export_quarter,
                    "action": export_action,
                    "outcome": export_outcome,
                    "player": export_player,
                    "zone": export_zone,
                    "playType": export_play_type,
                },
                "count": export_count,
                "events": export_events,
            });
            let json = serde_json::to_string_pretty(&payload).unwrap_or_default();
            let kb = (json.len() as f64 / 1024.0).round() as i64;
            ExportItem {
                id: "plays-json".into(),
                title: "Acciones filtradas".into(),
                format: "JSON".into(),
                filename: format!("{}-acciones-filtradas.json", export_slug),
                mime: "application/json".into(),
                content: json,
                bytes: None,
                desc: format!("Acciones filtradas con el partido y los filtros aplicados ({}).", export_summary),
                meta: format!("{} KB, esquema shotcoach.match.v1", kb),
            }
        };
        s.export_item.set(Some(item));
    });
    let zip_ids = export_ids.clone();
    let zip_job = job_id.clone();
    let zip_name = format!("{}-acciones.zip", slug);
    let export_zip = Callback::new(move |_: ()| {
        if zip_ids.is_empty() {
            return;
        }
        export_clips_zip(s, zip_job.clone(), zip_ids.clone(), zip_name.clone());
    });

    let team_seg = segmented(
        "Equipo",
        &team,
        &[("all", "Ambos"), ("home", team_short(m, Side::Home).as_str()), ("away", team_short(m, Side::Away).as_str())],
        Callback::new(move |v: String| {
            s.plays_team.set(v.clone());
            if v != "all" && s.plays_player.get_untracked() != "all" {
                let Some(ds) = s.dataset.get_untracked() else { return };
                let idx = player_index(&ds.match_data);
                if let Some((_, pside)) = idx.get(&s.plays_player.get_untracked()) {
                    if pside.as_str() != v {
                        s.plays_player.set("all".to_string());
                    }
                }
            }
        }),
    );
    let quarter_seg = segmented(
        "Cuarto",
        &if quarter == 0 { "all".to_string() } else { quarter.to_string() },
        &[("all", "Todos"), ("1", "1C"), ("2", "2C"), ("3", "3C"), ("4", "4C")],
        Callback::new(move |v: String| {
            s.plays_quarter.set(if v == "all" { 0 } else { v.parse::<i32>().unwrap_or(0) });
        }),
    );
    let format_seg = segmented(
        "Formato",
        &export_format,
        &[("csv", "CSV"), ("json", "JSON"), ("pdf", "PDF")],
        Callback::new(move |v: String| s.plays_format.set(v)),
    );

    let action_opts = view! {
        <>
            <option value="all" selected=action == "all">"Todas las acciones"</option>
            <option value="2P" selected=action == "2P">"T2"</option>
            <option value="3P" selected=action == "3P">"T3"</option>
            <option value="FT" selected=action == "FT">"TL"</option>
            <option value="rebound" selected=action == "rebound">"Rebotes"</option>
            <option value="turnover" selected=action == "turnover">"Pérdidas"</option>
            <option value="foul" selected=action == "foul">"Faltas"</option>
            <option value="timeout" selected=action == "timeout">"Tiempos muertos"</option>
            <option value="sub" selected=action == "sub">"Cambios"</option>
            <option value="action" selected=action == "action">"Acciones detectadas (todas)"</option>
            {ACTION_KIND_ORDER.iter().map(|k| {
                let val = format!("action:{}", k);
                let is_sel = action == val;
                view! { <option value=val.clone() selected=is_sel>{action_kind_label(k)}</option> }
            }).collect_view()}
        </>
    };
    let roster_sides: Vec<Side> = if team == "all" {
        vec![Side::Home, Side::Away]
    } else {
        vec![Side::from_str(&team).unwrap_or(Side::Home)]
    };
    let mut player_opts: Vec<AnyView> = vec![view! { <option value="all" selected=player == "all">"Todos los jugadores"</option> }.into_any()];
    for sd in roster_sides {
        let team_data = m.teams.get(sd);
        let mut opts: Vec<AnyView> = Vec::new();
        for p in &team_data.roster {
            let pid = p.id.clone();
            let is_sel = pid == player;
            let label = format!("#{} {}", p.number, p.name);
            opts.push(view! { <option value=pid selected=is_sel>{label}</option> }.into_any());
        }
        player_opts.push(view! { <optgroup label=team_data.name.clone()>{opts}</optgroup> }.into_any());
    }
    let zone_opts = ZONE_ORDER
        .iter()
        .map(|z| {
            let is_sel = zone == *z;
            view! { <option value=*z selected=is_sel>{zone_label(z)}</option> }
        })
        .collect_view();
    let mut play_type_list: Vec<String> = vec!["Sin clasificar".to_string()];
    play_type_list.extend(PLAY_TYPE_ORDER.iter().map(|s| s.to_string()));
    let play_type_opts = play_type_list
        .iter()
        .map(|pt| {
            let is_sel = play_type == *pt;
            view! { <option value=pt.clone() selected=is_sel>{pt.clone()}</option> }
        })
        .collect_view();

    let mut quarter_cards: Vec<AnyView> = Vec::new();
    for q in 1..=m.quarters.max(4) {
        let list: Vec<&&MatchEvent> = filtered.iter().filter(|ev| ev.q == q).collect();
        if list.is_empty() {
            continue;
        }
        let q_i = q as i32;
        let is_open = expanded.contains(&q_i);
        let visible: Vec<&&MatchEvent> = if is_open { list.clone() } else { list.iter().take(PLAYS_PAGE).copied().collect() };
        let hidden = list.len() - visible.len();
        let rows = visible
            .iter()
            .map(|ev| {
                let d = event_description(ev, m, &idx);
                let run_pts = if ev.event_type == "shot" { run_by_shot.get(&ev.id).copied() } else { None };
                let side = ev.team.unwrap_or(Side::Home);
                let sc = ev.score();
                let mut tags: Vec<AnyView> = Vec::new();
                if ev.event_type == "shot" {
                    tags.push(if ev.is_made() {
                        chip("made", format!("+{}", ev.points()))
                    } else {
                        chip("miss", "Fallo")
                    });
                }
                if let Some(rp) = run_pts {
                    tags.push(chip("gold", format!("{}-0", rp)));
                }
                if ev.event_type == "shot" {
                    let flags = ev.flags();
                    if flags.clutch {
                        tags.push(chip("brand", "Clutch"));
                    }
                    if flags.fast_break {
                        tags.push(chip("neutral", "Transición"));
                    }
                    if flags.second_chance {
                        tags.push(chip("neutral", "2ª op."));
                    }
                }
                if ev.event_type == "action" {
                    let tone = if ev.kind() == "bloqueo_directo" {
                        "gold"
                    } else if ev.kind() == "ataque" {
                        "brand"
                    } else {
                        "neutral"
                    };
                    tags.push(chip(tone, action_kind_label(ev.kind())));
                }
                let clip_id = ev.id.clone();
                let play_id = ev.id.clone();
                view! {
                    <div class="play-row">
                        <span class="play-clock">{format_clock(ev.clock)}</span>
                        <span class=format!("play-mark {}", d.2) aria-hidden="true"></span>
                        <span class="play-main">
                            <span class="play-title">
                                {team_dot(side, 8)}" "{d.0.clone()}
                            </span>
                            {if !d.1.is_empty() {
                                view! { <span class="play-sub">{d.1.clone()}</span> }.into_any()
                            } else {
                                empty_view()
                            }}
                        </span>
                        <span class="play-tags">{tags}</span>
                        <span class="play-score">{format!("{}–{}", sc.home, sc.away)}</span>
                        <span class="play-actions">
                            <button type="button" class="btn btn-secondary btn-sm play-clip-btn" on:click=move |_| s.plays_clip.set(Some(clip_id.clone()))>
                                "Ver clip"
                            </button>
                            <button type="button" class="btn btn-ghost btn-sm play-3d" on:click=move |_| play_single(s, &play_id.clone()) title="Ver en replay 3D" aria-label="Ver en replay 3D">
                                "▶"
                            </button>
                        </span>
                    </div>
                }
                .into_any()
            })
            .collect_view();
        let more = if list.len() > PLAYS_PAGE {
            view! {
                <div class="plays-more">
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        on:click=move |_| {
                            s.plays_expanded.update(|v| {
                                if let Some(pos) = v.iter().position(|x| *x == q_i) {
                                    v.remove(pos);
                                } else {
                                    v.push(q_i);
                                }
                            });
                        }
                    >
                        {if is_open { "Mostrar menos".to_string() } else { format!("Mostrar {} acciones más", hidden) }}
                    </button>
                </div>
            }
            .into_any()
        } else {
            empty_view()
        };
        quarter_cards.push(
            view! {
                <div class="card pad">
                    <div class="card-head">
                        <h3>{format!("{}º cuarto", q)}</h3>
                        <span class="muted small">{format!("{} acciones", list.len())}</span>
                    </div>
                    <div class="plays-list">{rows}</div>
                    {more}
                </div>
            }
            .into_any(),
        );
    }

    view! {
        <div class="stack">
            <div class="card filters-card">
                <div class="filter-row">
                    {team_seg}
                    {quarter_seg}
                    <label class="select-wrap">
                        <span class="sr-only">"Tipo de acción"</span>
                        <select aria-label="Tipo de acción" on:change=move |ev| s.plays_action.set(event_target_value(&ev))>
                            {action_opts}
                        </select>
                    </label>
                    <label class="select-wrap">
                        <span class="sr-only">"Resultado"</span>
                        <select aria-label="Resultado" on:change=move |ev| s.plays_outcome.set(event_target_value(&ev))>
                            <option value="all" selected=outcome == "all">"Todos los resultados"</option>
                            <option value="made" selected=outcome == "made">"Anotados"</option>
                            <option value="miss" selected=outcome == "miss">"Fallados"</option>
                        </select>
                    </label>
                    <label class="select-wrap">
                        <span class="sr-only">"Jugador"</span>
                        <select aria-label="Jugador" on:change=move |ev| s.plays_player.set(event_target_value(&ev))>
                            {player_opts}
                        </select>
                    </label>
                    <label class="select-wrap">
                        <span class="sr-only">"Zona"</span>
                        <select aria-label="Zona" on:change=move |ev| s.plays_zone.set(event_target_value(&ev))>
                            <option value="all" selected=zone == "all">"Todas las zonas"</option>
                            {zone_opts}
                        </select>
                    </label>
                    <label class="select-wrap">
                        <span class="sr-only">"Tipo de jugada"</span>
                        <select aria-label="Tipo de jugada" on:change=move |ev| s.plays_play_type.set(event_target_value(&ev))>
                            <option value="all" selected=play_type == "all">"Todos los tipos de jugada"</option>
                            {play_type_opts}
                        </select>
                    </label>
                    <span class="spacer"></span>
                    <span class="muted small tabular">{format!("{} de {} acciones", filtered.len(), total_actions)}</span>
                </div>
                <div class="filter-row plays-export">
                    <span class="muted small">"Exportar selección"</span>
                    {format_seg}
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        disabled=filtered.is_empty()
                        on:click=move |_| export_selection.run(())
                    >{format!("Exportar selección ({})", export_format.to_uppercase())}</button>
                    <button
                        type="button"
                        class="btn btn-primary btn-sm"
                        disabled=(zip_busy || filtered.is_empty() || !zip_ready)
                        on:click=move |_| export_zip.run(())
                    >{if zip_busy { "Preparando clips…" } else { "Exportar clips (.zip)" }}</button>
                    {if !zip_ready {
                        view! { <span class="muted small">"Los clips estarán disponibles al terminar el análisis."</span> }.into_any()
                    } else {
                        empty_view()
                    }}
                    <span class="spacer"></span>
                    <span class="muted small hide-sm">"El .zip incluye acciones.csv, acciones.json, partido.json y un clip por acción."</span>
                </div>
                {zip_error.map(|e| view! { <div class="error-box" role="alert">{e}</div> }.into_any()).unwrap_or_else(empty_view)}
            </div>

            {quarter_cards}

            {if filtered.is_empty() {
                view! {
                    <div class="card hint-card">
                        <div>
                            <b>"Sin acciones con estos filtros"</b>
                            <p class="muted small">"Prueba a ampliar el equipo, el cuarto, el jugador o el tipo de acción."</p>
                        </div>
                    </div>
                }.into_any()
            } else {
                empty_view()
            }}
        </div>
    }
    .into_any()
}
