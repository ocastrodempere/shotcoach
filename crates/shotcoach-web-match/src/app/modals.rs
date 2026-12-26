use std::collections::HashMap;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use super::*;

pub(crate) fn review_list(s: AppState) -> AnyView {
    let shots = s.review_shots.get();
    let selected = s.review_selected.get();
    let Some(ds) = s.dataset.get_untracked() else {
        return empty_view();
    };
    let idx = player_index(&ds.match_data);
    let mut ordered = shots.clone();
    ordered.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let mut scores: HashMap<String, (i64, i64)> = HashMap::new();
    let mut h = 0i64;
    let mut a = 0i64;
    for sh in &ordered {
        if sh.is_made() {
            match sh.team.unwrap_or(Side::Home) {
                Side::Home => h += sh.points(),
                Side::Away => a += sh.points(),
            }
        }
        scores.insert(sh.id.clone(), (h, a));
    }
    let rows = ordered
        .iter()
        .map(|sh| {
            let id = sh.id.clone();
            let is_sel = sh.id == selected;
            let (sh_h, sh_a) = scores.get(&sh.id).copied().unwrap_or((0, 0));
            let made = sh.is_made();
            let kind = if sh.shot_type() == "FT" {
                "TL"
            } else if sh.shot_type() == "3P" {
                "Triple"
            } else {
                "T2"
            };
            let title = format!(
                "{} · {} {}",
                player_name(&idx, sh.player_id()),
                kind,
                if made { "anotado" } else { "fallado" }
            );
            let sub = format!(
                "Q{} · {}{}",
                sh.q,
                zone_label(sh.zone()),
                if sh.play_type().is_empty() || sh.play_type() == "Sin clasificar" {
                    String::new()
                } else {
                    format!(" · {}", sh.play_type())
                }
            );
            view! {
                <button
                    type="button"
                    role="option"
                    aria-selected=if is_sel { "true" } else { "false" }
                    class=if is_sel { "review-row selected" } else { "review-row" }
                    on:click=move |_| s.review_selected.set(id.clone())
                >
                    <span class="r-clock tabular">{format_clock(sh.clock)}</span>
                    {team_dot(sh.team.unwrap_or(Side::Home), 8)}
                    <span class="r-main">
                        <span class="r-title">{title}</span>
                        <span class="r-sub">{sub}</span>
                    </span>
                    <span class="r-score">{format!("{}–{}", sh_h, sh_a)}</span>
                </button>
            }
        })
        .collect_view();
    view! { <>{rows}</> }.into_any()
}

pub(crate) fn review_editor(s: AppState, close: Callback<()>) -> AnyView {
    let shots = s.review_shots.get();
    let selected_id = s.review_selected.get();
    let dirty = s.review_dirty.get();
    let read_only = s.status.get().map(|st| st.status != "done").unwrap_or(false);
    let Some(ds) = s.dataset.get_untracked() else {
        return empty_view();
    };
    let m = &ds.match_data;
    let idx = player_index(m);
    let mut ordered = shots.clone();
    ordered.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let selected = shots.iter().find(|x| x.id == selected_id).cloned();
    let Some(sel) = selected else {
        return view! {
            <>
                <p class="muted small">"No hay tiros detectados en este vídeo."</p>
                <div class="review-actions" style="margin-top:auto;padding-top:12px;border-top:1px solid var(--rule)">
                    <button type="button" class="btn btn-ghost" on:click=move |_| close.run(())>
                        {if dirty { "Descartar" } else { "Cerrar" }}
                    </button>
                </div>
            </>
        }
        .into_any();
    };
    let sel_id = sel.id.clone();
    let pos = ordered.iter().position(|x| x.id == sel.id).map(|i| i + 1).unwrap_or(0);
    let total = ordered.len();
    let made = sel.is_made();
    let side = sel.team.unwrap_or(Side::Home);
    let team_short_home = m.teams.home.short.clone();
    let team_short_away = m.teams.away.short.clone();
    let roster = m.teams.get(side).roster.clone();
    let sel_player = sel.player.clone().unwrap_or_default();
    let sel_play_type = sel.play_type.clone().unwrap_or_else(|| "Sin clasificar".to_string());
    let sel_shot_type = sel.shot_type().to_string();
    let sel_outcome = sel.outcome.clone().unwrap_or_else(|| "miss".to_string());
    let sel_side = side.as_str().to_string();
    let para = sel.parabola();
    let arc_label = if para.arc_type == "high" {
        "arco alto"
    } else if para.arc_type == "normal" {
        "arco normal"
    } else {
        "arco plano"
    };
    let zone_quality = format!(
        "{} · xFG {}% · {}",
        zone_label(sel.zone()),
        (para.xfg * 100.0).round() as i64,
        arc_label
    );
    let detail_sub = format!(
        "Q{} {} · {} m · {}",
        sel.q,
        format_clock(sel.clock),
        fmt_f(sel.distance_m(), 1),
        zone_label(sel.zone())
    );

    let id_outcome = sel_id.clone();
    let on_outcome = Callback::new(move |v: String| {
        let id = id_outcome.clone();
        patch_shot(s, &id, |sh| sh.outcome = Some(v.clone()));
    });
    let id_type = sel_id.clone();
    let on_type = Callback::new(move |v: String| {
        let id = id_type.clone();
        patch_shot(s, &id, |sh| {
            let x = sh.court_x.unwrap_or(0.0);
            let z = sh.court_z.unwrap_or(0.0);
            let zone = zone_for_type(&v, x, z).to_string();
            let pts = points_for_type(&v);
            let xfg = xfg_for(&v, &zone, sh.distance_m.unwrap_or(0.0));
            sh.shot_type = Some(v.clone());
            sh.zone = Some(zone);
            sh.points = Some(pts);
            let mut p = sh.parabola.clone().unwrap_or_default();
            p.xfg = xfg;
            sh.parabola = Some(p);
        });
    });
    let id_team = sel_id.clone();
    let on_team = Callback::new(move |v: String| {
        let id = id_team.clone();
        patch_shot(s, &id, |sh| {
            let s_side = if v == "away" { Side::Away } else { Side::Home };
            sh.team = Some(s_side);
            sh.player = Some(format!("{}-unassigned", s_side.as_str()));
        });
    });
    let id_player = sel_id.clone();
    let on_player = Callback::new(move |ev: web_sys::Event| {
        let v = event_target_value(&ev);
        let id = id_player.clone();
        patch_shot(s, &id, |sh| sh.player = Some(v.clone()));
    });
    let id_play = sel_id.clone();
    let on_play = Callback::new(move |ev: web_sys::Event| {
        let v = event_target_value(&ev);
        let id = id_play.clone();
        patch_shot(s, &id, |sh| sh.play_type = Some(v.clone()));
    });
    let id_play_shot = sel_id.clone();
    let play_shot = Callback::new(move |_: ()| {
        let id = id_play_shot.clone();
        let t = s
            .review_shots
            .get_untracked()
            .iter()
            .find(|x| x.id == id)
            .map(|x| x.t)
            .unwrap_or(0.0);
        if let Some(v) = s.review_video_ref.get_untracked() {
            let _ = v.set_current_time((t - 0.6).max(0.0));
            let _ = v.play();
        }
    });
    let id_save = sel_id.clone();
    let _ = id_save;
    let save = Callback::new(move |_: ()| {
        let Some(ds) = s.dataset.get_untracked() else {
            return;
        };
        let shots_now = s.review_shots.get_untracked();
        let (new_match, new_events) = recompute_match(&shots_now, &ds.match_data);
        s.dataset.update(|d| {
            if let Some(d) = d {
                d.match_data = new_match.clone();
                d.events = new_events.clone();
            }
        });
        s.version.update(|v| *v += 1);
        s.review_open.set(false);
        s.review_dirty.set(false);
    });

    let outcome_seg = segmented(
        "Resultado del tiro",
        &sel_outcome,
        &[("made", "Anotado"), ("miss", "Fallado")],
        on_outcome,
    );
    let type_seg = segmented(
        "Tipo de tiro",
        &sel_shot_type,
        &[("2P", "T2"), ("3P", "T3"), ("FT", "TL")],
        on_type,
    );
    let team_seg = segmented(
        "Equipo",
        &sel_side,
        &[("home", team_short_home.as_str()), ("away", team_short_away.as_str())],
        on_team,
    );
    let roster_opts = roster
        .iter()
        .map(|p| {
            let pid = p.id.clone();
            let label = if p.number > 0 {
                format!("#{} {}", p.number, p.name)
            } else {
                p.name.clone()
            };
            let is_sel = pid == sel_player;
            view! { <option value=pid selected=is_sel>{label}</option> }
        })
        .collect_view();
    let mut play_types: Vec<String> = vec!["Sin clasificar".to_string()];
    play_types.extend(PLAY_TYPE_ORDER.iter().map(|s| s.to_string()));
    let play_opts = play_types
        .iter()
        .map(|pt| {
            let is_sel = *pt == sel_play_type;
            view! { <option value=pt.clone() selected=is_sel>{pt.clone()}</option> }
        })
        .collect_view();

    let _ = &idx;
    view! {
        <>
            <div class="detail-head">
                <div>
                    <div class="detail-title">{format!("Tiro {} de {}", pos, total)}</div>
                    <div class="detail-sub">{detail_sub}</div>
                </div>
                {if made {
                    chip("made", format!("Anotado +{}", sel.points()))
                } else {
                    chip("miss", "Fallado")
                }}
            </div>

            <div class="form-grid">
                <div class="field">
                    "Resultado"
                    {outcome_seg}
                </div>
                <div class="field">
                    "Tipo de tiro"
                    {type_seg}
                </div>
                <div class="field">
                    "Equipo"
                    {team_seg}
                </div>
                <label class="field">
                    "Jugador"
                    <select disabled=read_only on:change=move |ev| on_player.run(ev)>
                        {roster_opts}
                    </select>
                </label>
                <label class="field">
                    "Tipo de jugada"
                    <select disabled=read_only on:change=move |ev| on_play.run(ev)>
                        {play_opts}
                    </select>
                </label>
                <div class="field">
                    "Zona y calidad"
                    <span class="review-note" style="padding-top:4px">{zone_quality}</span>
                </div>
            </div>

            <div class="review-actions">
                <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| play_shot.run(())>
                    "▶ Ver el tiro en el vídeo"
                </button>
                <span class="spacer"></span>
                <span class="muted small tabular">
                    {format!("Marcador: {}–{}", ds.match_data.final_score.home, ds.match_data.final_score.away)}
                </span>
            </div>

            <div class="review-actions" style="margin-top:auto;padding-top:12px;border-top:1px solid var(--rule)">
                <button type="button" class="btn btn-ghost" on:click=move |_| close.run(())>
                    {if dirty { "Descartar" } else { "Cerrar" }}
                </button>
                <span class="spacer"></span>
                <button
                    type="button"
                    class="btn btn-primary"
                    disabled=(!dirty || read_only)
                    on:click=move |_| save.run(())
                >"Guardar cambios"</button>
            </div>
            {if dirty {
                view! { <p class="review-note">"Los cambios sin guardar se descartan al cerrar."</p> }.into_any()
            } else {
                empty_view()
            }}
        </>
    }
    .into_any()
}

pub(crate) fn review_modal(s: AppState, video_ref: NodeRef<html::Video>) -> AnyView {
    let close = Callback::new(move |_: ()| {
        s.review_open.set(false);
        s.review_dirty.set(false);
    });
    let video_url = s.job.get_untracked().map(|j| j.video_url).unwrap_or_default();
    let read_only = move || s.status.get().map(|st| st.status != "done").unwrap_or(false);
    view! {
        <div class="modal-backdrop">
            <div class="modal" role="dialog" aria-modal="true" aria-label="Revisar jugadas" style="max-width:880px">
                <div class="modal-head">
                    <h2>"Revisar jugadas"</h2>
                    <button type="button" class="btn btn-icon btn-ghost" on:click=move |_| close.run(()) aria-label="Cerrar">"✕"</button>
                </div>
                <p class="review-note">
                    "El pipeline solo detecta el vuelo del balón: equipo, jugador, tipo de tiro y tipo de jugada se asignan aquí. Los cambios recalculan marcador, cuartos, porcentajes, xFG y exportaciones."
                </p>
                {move || if read_only() {
                    view! {
                        <div class="error-box" role="status" style="margin-top:8px">
                            "Análisis en curso: los datos son parciales. Puedes revisar los tiros, pero guardar cambios se habilita al terminar el análisis."
                        </div>
                    }.into_any()
                } else {
                    empty_view()
                }}
                <div class="review-layout" style="margin-top:12px">
                    <div class="stack" style="gap:10px">
                        <video
                            node_ref=video_ref
                            class="review-video"
                            src=video_url
                            controls
                            playsinline
                            preload="metadata"
                            muted
                        ></video>
                        <div class="review-list" role="listbox" aria-label="Tiros detectados">
                            {move || review_list(s)}
                        </div>
                    </div>
                    <div class="review-editor">
                        {move || review_editor(s, close)}
                    </div>
                </div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn export_modal(s: AppState, item: ExportItem) -> AnyView {
    let close = Callback::new(move |_: ()| s.export_item.set(None));
    let has_bytes = item.bytes.is_some();
    let preview = if item.content.chars().count() > 14000 {
        let cut: String = item.content.chars().take(14000).collect();
        format!("{}\n… (vista previa recortada; descarga el archivo para verlo completo)", cut)
    } else {
        item.content.clone()
    };
    let copy_text = item.content.clone();
    let copy = Callback::new(move |_: ()| {
        if copy_to_clipboard(&copy_text) {
            s.export_copied.set(true);
            after_ms(1800, move || s.export_copied.set(false));
        }
    });
    let dl_name = item.filename.clone();
    let dl_content = item.content.clone();
    let dl_bytes = item.bytes.clone();
    let dl_mime = item.mime.clone();
    let download = Callback::new(move |_: ()| {
        let ok = match &dl_bytes {
            Some(bytes) => download_bytes(&dl_name, bytes, &dl_mime),
            None => download_text(&dl_name, &dl_content, &dl_mime),
        };
        s.export_dl_error.set(!ok);
    });
    let pdf_url = item.bytes.as_ref().and_then(|b| object_url(b, &item.mime));
    let pdf_url_cleanup = pdf_url.clone();
    on_cleanup(move || {
        if let Some(url) = pdf_url_cleanup {
            revoke_object_url(&url);
        }
    });
    let kb = item
        .bytes
        .as_ref()
        .map(|b| (b.len() as f64 / 1024.0).round() as i64)
        .unwrap_or(1)
        .max(1);
    let summary_desc = if item.id == "pdf" {
        "Incluye portada, marcador por cuartos, comparativa, zonas, mejores jugadores, listado de tiros y notas."
    } else {
        "Incluye las acciones filtradas con cuarto, reloj, equipo, jugador, tipo, zona, resultado y anotación."
    };
    let pdf_summary = if has_bytes && pdf_url.is_some() {
        let url = pdf_url.clone().unwrap_or_default();
        view! {
            <>
                <div class="pdf-summary">
                    <span><b>{item.filename.clone()}</b></span>
                    <span>{format!("{} · {} KB", item.format, kb)}</span>
                    <span>{summary_desc}</span>
                </div>
                <iframe class="pdf-preview" src=url title=format!("Vista previa de {}", item.title)></iframe>
            </>
        }
        .into_any()
    } else {
        view! { <pre class="pre" id="export-pre" tabindex="0">{preview}</pre> }.into_any()
    };
    let title = format!("{} ({})", item.title, item.format);
    let title_attr = title.clone();
    let open_url = pdf_url.clone();
    view! {
        <div class="modal-backdrop">
            <div class="modal" role="dialog" aria-modal="true" aria-label=title_attr style="max-width:880px">
                <div class="modal-head">
                    <h2>{title}</h2>
                    <button type="button" class="btn btn-icon btn-ghost" on:click=move |_| close.run(()) aria-label="Cerrar">"✕"</button>
                </div>
                <p class="muted small">{item.desc.clone()}</p>
                <div class="export-modal-actions">
                    {if has_bytes {
                        empty_view()
                    } else {
                        view! {
                            <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| copy.run(())>
                                {move || if s.export_copied.get() { "Copiado" } else { "Copiar" }}
                            </button>
                        }
                        .into_any()
                    }}
                    {match open_url {
                        Some(url) => view! {
                            <a class="btn btn-secondary btn-sm" href=url target="_blank" rel="noreferrer">"Abrir en pestaña"</a>
                        }
                        .into_any(),
                        None => empty_view(),
                    }}
                    <button type="button" class="btn btn-primary btn-sm" on:click=move |_| download.run(())>
                        {format!("Descargar {}", item.filename)}
                    </button>
                </div>
                {move || if s.export_dl_error.get() {
                    view! { <p class="bad small" role="alert">"No se pudo descargar el archivo. Prueba a copiar el contenido."</p> }.into_any()
                } else {
                    empty_view()
                }}
                {pdf_summary}
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn video_modal(s: AppState) -> AnyView {
    let close = Callback::new(move |_: ()| s.video_open.set(false));
    let job = s.job.get_untracked();
    let (video_url, file_name) = job
        .map(|j| (j.video_url, j.file_name))
        .unwrap_or_else(|| (String::new(), String::new()));
    let meta = s
        .dataset
        .get_untracked()
        .map(|d| d.meta)
        .unwrap_or(serde_json::Value::Null);
    let video = meta.get("video").cloned().unwrap_or(serde_json::Value::Null);
    let width = video.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
    let height = video.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
    let fps = video.get("fps").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let dur = video.get("durationS").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let detector = meta
        .get("detector")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    view! {
        <div class="modal-backdrop">
            <div class="modal" role="dialog" aria-modal="true" aria-label="Vídeo original" style="max-width:880px">
                <div class="modal-head">
                    <h2>"Vídeo original"</h2>
                    <button type="button" class="btn btn-icon btn-ghost" on:click=move |_| close.run(()) aria-label="Cerrar">"✕"</button>
                </div>
                <video class="video-original" src=video_url.clone() controls playsinline preload="metadata"></video>
                <div class="video-result" style="margin-top:10px">
                    <div class="video-result-grid">
                        <div><span class="muted small">"Resolución"</span><b>{format!("{} × {}", width, height)}</b></div>
                        <div><span class="muted small">"Fotogramas por segundo"</span><b>{format!("{} fps", fps.round() as i64)}</b></div>
                        <div><span class="muted small">"Duración"</span><b>{format!("{} s", dur.round() as i64)}</b></div>
                        <div><span class="muted small">"Detector"</span><b>{detector}</b></div>
                    </div>
                    <div class="calib-actions">
                        <span class="muted small">{file_name.clone()}</span>
                        <span class="spacer"></span>
                        <a class="btn btn-secondary btn-sm" href=video_url download=file_name.clone()>"Descargar vídeo"</a>
                    </div>
                </div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn clip_modal(s: AppState, ev: MatchEvent, video_ref: NodeRef<html::Video>) -> AnyView {
    let close = Callback::new(move |_: ()| {
        s.plays_clip.set(None);
        s.clip_error.set(None);
        s.clip_ended.set(false);
    });
    let job = s.job.get_untracked();
    let (video_url, job_id) = job
        .map(|j| (j.video_url, j.id))
        .unwrap_or_else(|| (String::new(), String::new()));
    let Some(ds) = s.dataset.get_untracked() else {
        return empty_view();
    };
    let idx = player_index(&ds.match_data);
    let start = (ev.t - 2.5).max(0.0);
    let end = ev.t + 2.0;
    let d = event_description(&ev, &ds.match_data, &idx);
    let tone = d.2.clone();
    let chip_text = if ev.event_type == "shot" {
        if ev.is_made() {
            format!("+{}", ev.points())
        } else {
            "Fallo".to_string()
        }
    } else if ev.event_type == "timeout" {
        "Tiempo muerto".to_string()
    } else if ev.event_type == "sub" {
        "Cambio".to_string()
    } else if ev.event_type == "rebound" {
        "Rebote".to_string()
    } else if ev.event_type == "turnover" {
        "Pérdida".to_string()
    } else if ev.event_type == "action" {
        action_kind_label(ev.kind()).to_string()
    } else {
        "Falta".to_string()
    };
    let ev_id = ev.id.clone();
    let ev_id2 = ev.id.clone();
    let play_from_start = Callback::new(move |_: ()| {
        if let Some(v) = video_ref.get_untracked() {
            let _ = v.set_current_time(start);
            s.clip_ended.set(false);
            let _ = v.play();
        }
    });
    let download_clip = Callback::new(move |_: ()| {
        let id = ev_id.clone();
        let jid = job_id.clone();
        s.clip_busy.set(true);
        s.clip_error.set(None);
        wasm_bindgen_futures::spawn_local(async move {
            match post_clips(&jid, &[id.clone()]).await {
                Ok(clips) => {
                    let found = clips.iter().find(|c| c.id == id).cloned().or_else(|| clips.first().cloned());
                    match found {
                        Some(c) => {
                            let doc = doc();
                            if let Ok(el) = doc.create_element("a") {
                                if let Ok(a) = el.dyn_into::<web_sys::HtmlAnchorElement>() {
                                    a.set_href(&c.url);
                                    a.set_download(&format!("{}.webm", id));
                                    if let Some(body) = doc.body() {
                                        let _ = body.append_child(&a);
                                    }
                                    a.click();
                                    a.remove();
                                }
                            }
                        }
                        None => s.clip_error.set(Some("El servidor no devolvió el clip".to_string())),
                    }
                }
                Err(e) => s.clip_error.set(Some(e)),
            }
            s.clip_busy.set(false);
        });
    });
    let ev_id3 = ev_id2.clone();
    let on_play_event = Callback::new(move |_: ()| {
        let id = ev_id3.clone();
        s.plays_clip.set(None);
        play_single(s, &id);
    });
    let end_for_time = end;
    let on_time_update = Callback::new(move |ev: web_sys::Event| {
        let v: HtmlVideoElement = event_target(&ev);
        if v.current_time() >= end_for_time {
            v.pause();
            s.clip_ended.set(true);
        }
    });
    let on_ended = Callback::new(move |_: web_sys::Event| s.clip_ended.set(true));
    let on_play = Callback::new(move |_: web_sys::Event| s.clip_ended.set(false));
    let status_final = ds.match_data.status == "final";
    let sub = d.1.clone();
    view! {
        <div class="modal-backdrop">
            <div class="modal" role="dialog" aria-modal="true" aria-label="Clip de la jugada" style="max-width:880px">
                <div class="modal-head">
                    <h2>"Clip de la jugada"</h2>
                    <button type="button" class="btn btn-icon btn-ghost" on:click=move |_| close.run(()) aria-label="Cerrar">"✕"</button>
                </div>
                <div class="clip-head">
                    <div>
                        <div class="detail-title">{d.0.clone()}</div>
                        <div class="detail-sub">
                            {format!("Q{} {} · {} · Marcador {}–{}", ev.q, format_clock(ev.clock), team_name(&ds.match_data, ev.team.unwrap_or(Side::Home)), ev.score().home, ev.score().away)}
                        </div>
                    </div>
                    {chip(&tone, chip_text)}
                </div>
                <div class="clip-video-wrap">
                    <video
                        node_ref=video_ref
                        class="clip-video"
                        src=video_url
                        controls
                        playsinline
                        preload="metadata"
                        on:timeupdate=move |ev| on_time_update.run(ev)
                        on:play=move |ev| on_play.run(ev)
                        on:ended=move |ev| on_ended.run(ev)
                    ></video>
                </div>
                <div class="clip-meta">
                    <span class="muted small">
                        {format!("Clip: 2.5 s antes → 2.0 s después (Q{} {})", ev.q, format_clock(ev.clock))}
                    </span>
                    <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| play_from_start.run(())>
                        "▶ Reproducir de nuevo"
                    </button>
                </div>
                {move || if s.clip_ended.get() {
                    view! { <p class="muted small">"Fin del clip. Pulsa «Reproducir de nuevo» para volver a verlo."</p> }.into_any()
                } else {
                    empty_view()
                }}
                {if !sub.is_empty() {
                    view! { <p class="muted small">{sub.clone()}</p> }.into_any()
                } else {
                    empty_view()
                }}
                <div class="clip-actions">
                    <button type="button" class="btn btn-primary btn-sm" on:click=move |_| on_play_event.run(())>
                        "▶ Ver en replay 3D"
                    </button>
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        disabled=move || (s.clip_busy.get() || !status_final)
                        on:click=move |_| download_clip.run(())
                    >
                        {move || if s.clip_busy.get() { "Preparando clip…" } else { "Descargar clip" }}
                    </button>
                </div>
                {move || match s.clip_error.get() {
                    Some(e) => view! { <div class="error-box" role="alert">{e}</div> }.into_any(),
                    None => empty_view(),
                }}
            </div>
        </div>
    }
    .into_any()
}
