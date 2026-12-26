use std::collections::HashMap;

use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use super::*;

pub(crate) fn map_body(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else { return empty_view() };
    let m = &ds.match_data;
    let idx = player_index(m);
    let all_shots: Vec<&MatchEvent> = ds.events.iter().filter(|e| e.is_shot()).collect();
    let focus = s.map_focus.get();
    let quarter = s.map_quarter.get();
    let player = s.map_player.get();
    let outcome = s.map_outcome.get();
    let show_zones = s.map_show_zones.get();
    let show_labels = s.map_show_labels.get();
    let show_dots = s.map_show_dots.get();
    let selected_id = s.map_selected.get();
    let base: Vec<&MatchEvent> = all_shots
        .iter()
        .copied()
        .filter(|sh| {
            (focus == "all" || sh.team.map(|t| t.as_str()) == Some(focus.as_str()))
                && (quarter == 0 || sh.q == quarter as i64)
                && (player == "all" || sh.player_id() == player)
        })
        .collect();
    let dots: Vec<&MatchEvent> = base
        .iter()
        .copied()
        .filter(|sh| outcome == "all" || sh.outcome.as_deref() == Some(outcome.as_str()))
        .collect();
    let home_stats = zone_stats_map(&base, Side::Home);
    let away_stats = zone_stats_map(&base, Side::Away);
    let profile = compute_shot_profile(&base);
    let selected = selected_id.as_ref().and_then(|id| all_shots.iter().find(|sh| &sh.id == id).copied());
    let fga: Vec<&&MatchEvent> = dots.iter().filter(|sh| sh.shot_type() != "FT").collect();
    let fgm = fga.iter().filter(|sh| sh.is_made()).count();
    let fg_pct = if fga.is_empty() { None } else { Some(fgm as f64 / fga.len() as f64 * 100.0) };
    let mut zone_rows: Vec<ZoneStat> = compute_zone_stats(&base).into_iter().filter(|z| z.attempted > 0).collect();
    zone_rows.sort_by(|a, b| b.attempted.cmp(&a.attempted));

    let half = focus != "all";
    let side = if focus == "away" { Side::Away } else { Side::Home };
    let side_filter = if half { Some(side) } else { None };
    let court = court_svg(
        half,
        side,
        "#fbfaf6",
        "#14191f",
        if show_zones { Some((&home_stats, &away_stats)) } else { None },
        &dots,
        side_filter,
        selected_id.as_deref(),
        None,
        show_dots,
        show_labels,
        true,
        s,
    );

    let focus_seg = segmented(
        "Pista",
        &focus,
        &[("all", "Todos"), ("home", team_short(m, Side::Home).as_str()), ("away", team_short(m, Side::Away).as_str())],
        Callback::new(move |v: String| {
            s.map_focus.set(v.clone());
            if v != "all" && s.map_player.get_untracked() != "all" {
                let Some(ds) = s.dataset.get_untracked() else { return };
                let idx = player_index(&ds.match_data);
                if let Some((_, pside)) = idx.get(&s.map_player.get_untracked()) {
                    if pside.as_str() != v {
                        s.map_player.set("all".to_string());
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
            s.map_quarter.set(if v == "all" { 0 } else { v.parse::<i32>().unwrap_or(0) });
        }),
    );
    let outcome_seg = segmented(
        "Resultado",
        &outcome,
        &[("all", "Todos"), ("made", "Anotados"), ("miss", "Fallados")],
        Callback::new(move |v: String| s.map_outcome.set(v)),
    );
    let roster_sides: Vec<Side> = if focus == "all" { vec![Side::Home, Side::Away] } else { vec![side] };
    let mut player_opts: Vec<AnyView> = vec![view! { <option value="all" selected=player == "all">"Todos los jugadores"</option> }.into_any()];
    for sd in roster_sides {
        let team = m.teams.get(sd);
        let mut opts: Vec<AnyView> = Vec::new();
        for p in &team.roster {
            let pid = p.id.clone();
            let is_sel = pid == player;
            let label = format!("#{} {}", p.number, p.name);
            opts.push(view! { <option value=pid selected=is_sel>{label}</option> }.into_any());
        }
        player_opts.push(view! { <optgroup label=team.name.clone()>{opts}</optgroup> }.into_any());
    }

    let selected_card = match selected {
        Some(sh) => {
            let made = sh.is_made();
            let sd = sh.team.unwrap_or(Side::Home);
            let para = sh.parabola();
            let sub = if sh.shot_type() == "FT" {
                "tiro libre".to_string()
            } else {
                format!(
                    "{}, {}",
                    if sh.shot_type() == "3P" { "triple" } else { "canasta de 2" },
                    zone_label(sh.zone())
                )
            };
            let play_id = sh.id.clone();
            let edit_id = sh.id.clone();
            let can_edit = s.status.get().map(|st| st.status == "done").unwrap_or(true);
            let miss_line = if !made {
                sh.miss_type.as_ref().map(|mt| {
                    let extra = sh
                        .blocked_by
                        .as_ref()
                        .map(|b| format!(", tapón de {}", player_name(&idx, b)))
                        .unwrap_or_default();
                    format!("Fallo: {}{}", miss_label(mt), extra)
                })
            } else {
                None
            };
            let assist_line = sh.assisted_by.as_ref().map(|a| format!("Asistencia: {}", player_name(&idx, a)));
            view! {
                <div class="card detail-card single">
                    <div class="detail-head">
                        <div>
                            <div class="detail-title">
                                {player_name(&idx, sh.player_id())}" "<span class="muted">{format!("({})", team_short(m, sd))}</span>
                            </div>
                            <div class="detail-sub">{format!("Q{} {}, {}", sh.q, format_clock(sh.clock), sub)}</div>
                        </div>
                        {if made { chip("made", format!("Anotado +{}", sh.points())) } else { chip("miss", "Fallado") }}
                    </div>
                    <Shot3DView s=s source=Shot3DSource::Map />
                    <div class="metric-grid">
                        <div class="metric"><span>"Distancia"</span><b>{format!("{} m", fmt_f(sh.distance_m(), 1))}</b></div>
                        <div class="metric"><span>"Ángulo de entrada"</span><b>{format!("{}°", fmt_f(para.entry_angle_deg, 1))}</b></div>
                        <div class="metric"><span>"Apex"</span><b>{format!("{} m", fmt_f(para.apex_height_m, 2))}</b></div>
                        <div class="metric"><span>"Vuelo"</span><b>{format!("{} s", fmt_f(para.flight_time_s, 2))}</b></div>
                        <div class="metric"><span>"xFG del tiro"</span><b>{format!("{}%", (para.xfg * 100.0).round() as i64)}</b></div>
                        <div class="metric"><span>"Tipo de jugada"</span><b>{sh.play_type().to_string()}</b></div>
                    </div>
                    {miss_line.map(|l| view! { <p class="muted small">{l}</p> }.into_any()).unwrap_or_else(empty_view)}
                    {assist_line.map(|l| view! { <p class="muted small">{l}</p> }.into_any()).unwrap_or_else(empty_view)}
                    <div class="calib-actions">
                        <button type="button" class="btn btn-primary" on:click=move |_| play_single(s, &play_id.clone())>
                            "▶ Ver animación en el replay"
                        </button>
                        {if can_edit {
                            view! {
                                <button type="button" class="btn btn-secondary" on:click=move |_| open_review(s, Some(edit_id.clone()))>
                                    "Editar tiro"
                                </button>
                            }.into_any()
                        } else {
                            empty_view()
                        }}
                    </div>
                </div>
            }
            .into_any()
        }
        None => view! {
            <div class="card hint-card">
                <div>
                    <b>"Selecciona un tiro en la pista"</b>
                    <p class="muted small">"Pulsa cualquier punto del mapa para ver su parábola, el ángulo de entrada y el resto de métricas."</p>
                </div>
            </div>
        }
        .into_any(),
    };

    let zone_rows_views = zone_rows
        .iter()
        .map(|z| {
            let cls = if z.above_expected >= 0.0 { "num good" } else { "num bad" };
            view! {
                <tr>
                    <td class="lead">
                        <span class="zone-dot" style=format!("background:{}", zone_fill_color(z.pct))></span>
                        {z.label.clone()}
                    </td>
                    <td class="num">{format!("{}/{}", z.made, z.attempted)}</td>
                    <td class="num"><b>{fmt_pct(z.pct, 0)}</b></td>
                    <td class="num muted">{fmt_pct(z.xfg, 0)}</td>
                    <td class=cls>{signed_f((z.above_expected * 10.0).round() / 10.0)}</td>
                </tr>
            }
        })
        .collect_view();
    let profile_views = profile
        .iter()
        .map(|row| {
            let pct = row.pct.unwrap_or(0.0);
            let color = if row.pct.map(|p| p >= 50.0).unwrap_or(false) { "var(--made)" } else { "var(--miss)" };
            let xfg_mark = row.xfg.map(|x| {
                view! { <em style=format!("left:{}%", x) title=format!("xFG {:.0}%", x)></em> }.into_any()
            }).unwrap_or_else(empty_view);
            view! {
                <div class="profile-row">
                    <div class="profile-top">
                        <span class="lead">{row.label.clone()}</span>
                        <span class="muted small">{format!("{}/{}, {}", row.made, row.attempts, fmt_pct(row.pct, 0))}</span>
                    </div>
                    <div class="bar-track">
                        <i style=format!("width:{}%;background:{}", pct, color)></i>
                        {xfg_mark}
                    </div>
                </div>
            }
        })
        .collect_view();

    view! {
        <div class="map-grid">
            <div class="stack">
                <div class="card filters-card">
                    <div class="filter-row">
                        {focus_seg}
                        {quarter_seg}
                        {outcome_seg}
                        <label class="select-wrap">
                            <span class="sr-only">"Jugador"</span>
                            <select aria-label="Jugador" on:change=move |ev| s.map_player.set(event_target_value(&ev))>
                                {player_opts}
                            </select>
                        </label>
                    </div>
                    <div class="filter-row toggles">
                        <label class="check">
                            <input type="checkbox" prop:checked=move || s.map_show_zones.get() on:change=move |ev| s.map_show_zones.set(event_target_checked(&ev)) />
                            " Zonas de calor"
                        </label>
                        <label class="check">
                            <input type="checkbox" prop:checked=move || s.map_show_labels.get() on:change=move |ev| s.map_show_labels.set(event_target_checked(&ev)) />
                            " Porcentajes por zona"
                        </label>
                        <label class="check">
                            <input type="checkbox" prop:checked=move || s.map_show_dots.get() on:change=move |ev| s.map_show_dots.set(event_target_checked(&ev)) />
                            " Puntos de tiro"
                        </label>
                        <span class="spacer"></span>
                        <span class="muted small">{format!("{} tiros, TC {}", dots.len(), fmt_pct(fg_pct, 1))}</span>
                    </div>
                </div>
                <div class=if half { "card court-card focused" } else { "card court-card" }>
                    <div class="court-wrap">
                        {court}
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
                            <span class="muted hide-sm">"Pulsa un punto para ver el tiro"</span>
                        </div>
                    </div>
                </div>
            </div>
            <div class="stack">
                {selected_card}
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Porcentaje por zona"</h3>
                        <span class="muted small">{format!("{} tiros", base.len())}</span>
                    </div>
                    <div class="table-wrap">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Zona"</th>
                                    <th class="num">"TCA"</th>
                                    <th class="num">"TC%"</th>
                                    <th class="num">"xFG%"</th>
                                    <th class="num">"+/-"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {zone_rows_views}
                                {if zone_rows.is_empty() {
                                    view! { <tr><td colspan="5" class="muted">"Sin tiros con estos filtros."</td></tr> }.into_any()
                                } else {
                                    empty_view()
                                }}
                            </tbody>
                        </table>
                    </div>
                </div>
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Perfil de tiro"</h3>
                        <span class="muted small">"TC real vs esperado"</span>
                    </div>
                    <div class="profile-list">{profile_views}</div>
                    <p class="muted small">"La marca vertical indica el porcentaje esperado (xFG) según zona y tipo de tiro."</p>
                </div>
            </div>
        </div>
    }
    .into_any()
}

pub(crate) fn zone_stats_map(shots: &[&MatchEvent], side: Side) -> HashMap<String, ZoneStat> {
    let filtered: Vec<&MatchEvent> = shots
        .iter()
        .copied()
        .filter(|s| s.team.unwrap_or(Side::Home) == side)
        .collect();
    compute_zone_stats(&filtered)
        .into_iter()
        .map(|z| (z.zone.clone(), z))
        .collect()
}

pub(crate) fn map_tab(s: AppState) -> AnyView {
    view! { {move || map_body(s)} }.into_any()
}
