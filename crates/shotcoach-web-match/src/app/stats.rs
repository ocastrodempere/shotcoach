use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::export::*;
use super::*;

pub(crate) fn stats_tab(s: AppState) -> AnyView {
    view! { {move || stats_body(s)} }.into_any()
}

pub(crate) fn click_sort(s: AppState, key: &str) {
    if s.stats_sort_key.get_untracked() == key {
        let d = s.stats_sort_dir.get_untracked();
        s.stats_sort_dir.set(-d);
    } else {
        s.stats_sort_key.set(key.to_string());
        s.stats_sort_dir.set(if key == "name" { 1 } else { -1 });
    }
}

pub(crate) fn stats_body(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else {
        return empty_view();
    };
    let m = &ds.match_data;
    let events = &ds.events;
    let (h, a) = compute_both_team_stats(events);
    let players = compute_player_stats(events, m);
    let quarters = compute_quarter_stats(events, m.quarters);
    let shots: Vec<&MatchEvent> = events.iter().filter(|e| e.is_shot()).collect();
    let play_types = compute_play_type_stats(&shots);
    let profile = compute_shot_profile(&shots);
    let box_team = if s.stats_box_team.get() == "away" {
        Side::Away
    } else {
        Side::Home
    };
    let sort_key = s.stats_sort_key.get();
    let sort_dir = s.stats_sort_dir.get();

    let kpis: Vec<(&str, Option<f64>, Option<f64>, String)> = vec![
        ("TC%", h.fg.pct, a.fg.pct, format!("{}/{} y {}/{}", h.fg.m, h.fg.a, a.fg.m, a.fg.a)),
        ("T2%", h.two.pct, a.two.pct, format!("{}/{} y {}/{}", h.two.m, h.two.a, a.two.m, a.two.a)),
        ("T3%", h.three.pct, a.three.pct, format!("{}/{} y {}/{}", h.three.m, h.three.a, a.three.m, a.three.a)),
        ("TL%", h.ft.pct, a.ft.pct, format!("{}/{} y {}/{}", h.ft.m, h.ft.a, a.ft.m, a.ft.a)),
        ("eFG%", h.efg_pct, a.efg_pct, "Tiro de campo efectivo".to_string()),
        ("TS%", h.ts_pct, a.ts_pct, "Tiro verdadero".to_string()),
    ];
    let kpi_views = kpis
        .iter()
        .map(|(label, hv, av, sub)| {
            let hw = hv.unwrap_or(0.0).clamp(0.0, 100.0);
            let aw = av.unwrap_or(0.0).clamp(0.0, 100.0);
            view! {
                <div class="kpi card">
                    <div class="kpi-label">{*label}</div>
                    <div class="kpi-dual">
                        <span class="home-val">{fmt_pct(*hv, 1)}</span>
                        <span class="away-val">{fmt_pct(*av, 1)}</span>
                    </div>
                    <div class="dual-bars">
                        <i style=format!("width:{}%;background:var(--home)", hw)></i>
                        <i style=format!("width:{}%;background:var(--away)", aw)></i>
                    </div>
                    <div class="kpi-sub">{sub.clone()}</div>
                </div>
            }
        })
        .collect_view();

    let cmp_rows: Vec<(String, String, String, f64, f64)> = vec![
        ("Puntos".into(), format!("{}", h.points), format!("{}", a.points), h.points as f64, a.points as f64),
        (
            "Tiros de campo".into(),
            format!("{}/{} ({})", h.fg.m, h.fg.a, fmt_pct(h.fg.pct, 1)),
            format!("{}/{} ({})", a.fg.m, a.fg.a, fmt_pct(a.fg.pct, 1)),
            h.fg.pct.unwrap_or(0.0),
            a.fg.pct.unwrap_or(0.0),
        ),
        (
            "Triples".into(),
            format!("{}/{} ({})", h.three.m, h.three.a, fmt_pct(h.three.pct, 1)),
            format!("{}/{} ({})", a.three.m, a.three.a, fmt_pct(a.three.pct, 1)),
            h.three.pct.unwrap_or(0.0),
            a.three.pct.unwrap_or(0.0),
        ),
        (
            "Tiros libres".into(),
            format!("{}/{} ({})", h.ft.m, h.ft.a, fmt_pct(h.ft.pct, 1)),
            format!("{}/{} ({})", a.ft.m, a.ft.a, fmt_pct(a.ft.pct, 1)),
            h.ft.pct.unwrap_or(0.0),
            a.ft.pct.unwrap_or(0.0),
        ),
        ("eFG%".into(), fmt_pct(h.efg_pct, 1), fmt_pct(a.efg_pct, 1), h.efg_pct.unwrap_or(0.0), a.efg_pct.unwrap_or(0.0)),
        ("TS%".into(), fmt_pct(h.ts_pct, 1), fmt_pct(a.ts_pct, 1), h.ts_pct.unwrap_or(0.0), a.ts_pct.unwrap_or(0.0)),
        ("Posesiones".into(), fmt_num(h.possessions, 1), fmt_num(a.possessions, 1), h.possessions, a.possessions),
        ("Rating ofensivo".into(), fmt_num(h.ortg, 1), fmt_num(a.ortg, 1), h.ortg, a.ortg),
        (
            "Rating defensivo".into(),
            h.drtg.map(|v| fmt_num(v, 1)).unwrap_or_else(|| "–".into()),
            a.drtg.map(|v| fmt_num(v, 1)).unwrap_or_else(|| "–".into()),
            h.drtg.unwrap_or(0.0),
            a.drtg.unwrap_or(0.0),
        ),
        ("Puntos por posesión".into(), fmt_num(h.ppp, 2), fmt_num(a.ppp, 2), h.ppp, a.ppp),
        (
            "Rebotes (O+D)".into(),
            format!("{} ({}+{})", h.rebounds.total, h.rebounds.off, h.rebounds.def),
            format!("{} ({}+{})", a.rebounds.total, a.rebounds.off, a.rebounds.def),
            h.rebounds.total as f64,
            a.rebounds.total as f64,
        ),
        ("Asistencias".into(), format!("{}", h.assists), format!("{}", a.assists), h.assists as f64, a.assists as f64),
        ("Robos".into(), format!("{}", h.steals), format!("{}", a.steals), h.steals as f64, a.steals as f64),
        ("Tapones".into(), format!("{}", h.blocks), format!("{}", a.blocks), h.blocks as f64, a.blocks as f64),
        ("Pérdidas".into(), format!("{}", h.turnovers), format!("{}", a.turnovers), h.turnovers as f64, a.turnovers as f64),
        ("Faltas".into(), format!("{}", h.fouls), format!("{}", a.fouls), h.fouls as f64, a.fouls as f64),
        ("Puntos en la pintura".into(), format!("{}", h.points_paint), format!("{}", a.points_paint), h.points_paint as f64, a.points_paint as f64),
        ("Puntos en transición".into(), format!("{}", h.points_fast_break), format!("{}", a.points_fast_break), h.points_fast_break as f64, a.points_fast_break as f64),
        ("Puntos de 2ª oportunidad".into(), format!("{}", h.points_second_chance), format!("{}", a.points_second_chance), h.points_second_chance as f64, a.points_second_chance as f64),
        ("Puntos tras pérdida".into(), format!("{}", h.points_off_turnover), format!("{}", a.points_off_turnover), h.points_off_turnover as f64, a.points_off_turnover as f64),
        ("Puntos desde el tiro libre".into(), format!("{}", h.points_from_ft), format!("{}", a.points_from_ft), h.points_from_ft as f64, a.points_from_ft as f64),
        ("xFG% (calidad de tiro)".into(), fmt_pct(h.xfg, 1), fmt_pct(a.xfg, 1), h.xfg.unwrap_or(0.0), a.xfg.unwrap_or(0.0)),
        (
            "Puntos sobre lo esperado".into(),
            signed_f((h.points_above_expected * 10.0).round() / 10.0),
            signed_f((a.points_above_expected * 10.0).round() / 10.0),
            h.points_above_expected.abs(),
            a.points_above_expected.abs(),
        ),
    ];
    let cmp_views = cmp_rows
        .iter()
        .map(|(label, hv, av, hn, an)| {
            let max = hn.max(*an).max(1e-6);
            view! {
                <tr>
                    <td class="num home-cell">
                        <span class="cmp-val">{hv.clone()}</span>
                        <span class="cmp-bar left"><i style=format!("width:{}%;background:var(--home)", (hn / max) * 100.0)></i></span>
                    </td>
                    <td class="center cmp-label">{label.clone()}</td>
                    <td class="away-cell">
                        <span class="cmp-val">{av.clone()}</span>
                        <span class="cmp-bar right"><i style=format!("width:{}%;background:var(--away)", (an / max) * 100.0)></i></span>
                    </td>
                </tr>
            }
        })
        .collect_view();

    let mut quarter_rows: Vec<AnyView> = Vec::new();
    for q in &quarters {
        for (i, side) in [Side::Home, Side::Away].into_iter().enumerate() {
            let row = if side == Side::Home { &q.home } else { &q.away };
            let cls = if i == 0 { "group-start" } else { "" };
            quarter_rows.push(
                view! {
                    <tr class=cls>
                        {if i == 0 {
                            view! { <td rowspan="2" class="lead q-cell">{format!("Q{}", q.q)}</td> }.into_any()
                        } else {
                            empty_view()
                        }}
                        <td><span class="team-cell">{team_dot(side, 8)}" "{team_short(m, side)}</span></td>
                        <td class="num"><b>{format!("{}", row.points)}</b></td>
                        <td class="num">{format!("{}/{}", row.fg.m, row.fg.a)}</td>
                        <td class="num">{format!("{}/{}", row.three.m, row.three.a)}</td>
                        <td class="num">{format!("{}/{}", row.ft.m, row.ft.a)}</td>
                        <td class="num">{format!("{}", row.rebounds)}</td>
                        <td class="num">{format!("{}", row.assists)}</td>
                        <td class="num">{format!("{}", row.turnovers)}</td>
                        <td class="num">{format!("{}", row.fouls)}</td>
                    </tr>
                }
                .into_any(),
            );
        }
    }
    let totals_for = |side: Side| -> (i64, String, String, String, usize, usize, usize, usize) {
        let rows: Vec<&QuarterTeamStats> = quarters
            .iter()
            .map(|q| if side == Side::Home { &q.home } else { &q.away })
            .collect();
        let sum = |f: &dyn Fn(&QuarterTeamStats) -> usize| -> usize { rows.iter().map(|r| f(r)).sum() };
        let fg_m = sum(&|r| r.fg.m);
        let fg_a = sum(&|r| r.fg.a);
        let t3_m = sum(&|r| r.three.m);
        let t3_a = sum(&|r| r.three.a);
        let ft_m = sum(&|r| r.ft.m);
        let ft_a = sum(&|r| r.ft.a);
        (
            rows.iter().map(|r| r.points).sum(),
            format!("{}/{}", fg_m, fg_a),
            format!("{}/{}", t3_m, t3_a),
            format!("{}/{}", ft_m, ft_a),
            sum(&|r| r.rebounds),
            sum(&|r| r.assists),
            sum(&|r| r.turnovers),
            sum(&|r| r.fouls),
        )
    };
    for (i, side) in [Side::Home, Side::Away].into_iter().enumerate() {
        let t = totals_for(side);
        let cls = if i == 0 { "total-row group-start" } else { "total-row" };
        quarter_rows.push(
            view! {
                <tr class=cls>
                    {if i == 0 {
                        view! { <td rowspan="2" class="lead q-cell">"Total"</td> }.into_any()
                    } else {
                        empty_view()
                    }}
                    <td><span class="team-cell">{team_dot(side, 8)}" "{team_short(m, side)}</span></td>
                    <td class="num"><b>{format!("{}", t.0)}</b></td>
                    <td class="num">{t.1}</td>
                    <td class="num">{t.2}</td>
                    <td class="num">{t.3}</td>
                    <td class="num">{format!("{}", t.4)}</td>
                    <td class="num">{format!("{}", t.5)}</td>
                    <td class="num">{format!("{}", t.6)}</td>
                    <td class="num">{format!("{}", t.7)}</td>
                </tr>
            }
            .into_any(),
        );
    }

    let mut box_rows: Vec<&PlayerStats> = players.iter().filter(|p| p.team == box_team).collect();
    box_rows.sort_by(|x, y| {
        if sort_key == "name" {
            let ord = x.name.cmp(&y.name);
            if sort_dir >= 0 { ord } else { ord.reverse() }
        } else {
            let vx = player_sort_val(x, &sort_key);
            let vy = player_sort_val(y, &sort_key);
            let ord = vx.partial_cmp(&vy).unwrap_or(std::cmp::Ordering::Equal);
            if sort_dir >= 0 { ord } else { ord.reverse() }
        }
    });
    let box_head = BOX_COLS
        .iter()
        .map(|(key, label)| {
            let key = key.to_string();
            let label = label.to_string();
            let active = key == sort_key;
            let arrow = if active {
                if sort_dir == -1 { " ↓" } else { " ↑" }
            } else {
                ""
            };
            let key2 = key.clone();
            let th_class = if key == "name" { "" } else { "num" };
            view! {
                <th class=th_class>
                    <button
                        type="button"
                        class=if active { "sort-btn active" } else { "sort-btn" }
                        on:click=move |_| click_sort(s, &key2)
                        aria-label=format!("Ordenar por {}", label)
                    >{format!("{}{}", label, arrow)}</button>
                </th>
            }
        })
        .collect_view();
    let box_body = box_rows
        .iter()
        .map(|p| {
            let cells = BOX_COLS
                .iter()
                .skip(1)
                .map(|(key, _)| {
                    let cls = if *key == "pm" {
                        if p.plus_minus >= 0 { "num good" } else { "num bad" }
                    } else {
                        "num"
                    };
                    view! { <td class=cls>{player_cell(p, key)}</td> }
                })
                .collect_view();
            let sub = format!("{}{}", p.position, if p.starter { ", titular" } else { "" });
            view! {
                <tr>
                    <td class="lead">
                        <span class="player-cell">
                            <span class="jersey">{format!("{}", p.number)}</span>
                            <span>
                                {p.name.clone()}
                                <span class="sub">{sub}</span>
                            </span>
                        </span>
                    </td>
                    {cells}
                </tr>
            }
        })
        .collect_view();

    let play_type_views = play_types
        .iter()
        .map(|pt| {
            view! {
                <tr>
                    <td class="lead">{pt.play_type.clone()}</td>
                    <td class="num">{format!("{}%", pt.frequency.round() as i64)}</td>
                    <td class="num">{format!("{}/{}", pt.made, pt.attempts)}</td>
                    <td class="num"><b>{fmt_pct(pt.pct, 0)}</b></td>
                    <td class="num">{pt.ppp.map(|v| fmt_num(v, 2)).unwrap_or_else(|| "–".into())}</td>
                </tr>
            }
        })
        .collect_view();
    let profile_views = profile
        .iter()
        .map(|row| {
            let cls = if row.above_expected >= 0.0 { "num good" } else { "num bad" };
            view! {
                <tr>
                    <td class="lead">{row.label.clone()}</td>
                    <td class="num">{format!("{}/{}", row.made, row.attempts)}</td>
                    <td class="num"><b>{fmt_pct(row.pct, 0)}</b></td>
                    <td class="num muted">{fmt_pct(row.xfg, 0)}</td>
                    <td class=cls>{signed_f((row.above_expected * 10.0).round() / 10.0)}</td>
                </tr>
            }
        })
        .collect_view();

    let box_seg = segmented(
        "Equipo",
        box_team.as_str(),
        &[("home", team_short(m, Side::Home).as_str()), ("away", team_short(m, Side::Away).as_str())],
        Callback::new(move |v: String| s.stats_box_team.set(v)),
    );

    view! {
        <div class="stack">
            <div class="kpi-grid six">{kpi_views}</div>

            <div class="card pad">
                <div class="card-head">
                    <h3>"Comparativa de equipos"</h3>
                    <div class="legend-inline">
                        <span>{team_dot(Side::Home, 8)}" "{team_name(m, Side::Home)}</span>
                        <span>{team_dot(Side::Away, 8)}" "{team_name(m, Side::Away)}</span>
                    </div>
                </div>
                <div class="table-wrap">
                    <table class="table cmp-table">
                        <thead>
                            <tr>
                                <th class="num">{team_short(m, Side::Home)}</th>
                                <th class="center">"Métrica"</th>
                                <th>{team_short(m, Side::Away)}</th>
                            </tr>
                        </thead>
                        <tbody>{cmp_views}</tbody>
                    </table>
                </div>
            </div>

            <div class="card pad">
                <div class="card-head">
                    <h3>"Por cuarto"</h3>
                    <span class="muted small">"Parciales y estadísticas por periodo"</span>
                </div>
                <div class="table-wrap">
                    <table class="table">
                        <thead>
                            <tr>
                                <th>"Cuarto"</th>
                                <th>"Equipo"</th>
                                <th class="num">"PTS"</th>
                                <th class="num">"TC"</th>
                                <th class="num">"T3"</th>
                                <th class="num">"TL"</th>
                                <th class="num">"REB"</th>
                                <th class="num">"AST"</th>
                                <th class="num">"PER"</th>
                                <th class="num">"FP"</th>
                            </tr>
                        </thead>
                        <tbody>{quarter_rows}</tbody>
                    </table>
                </div>
            </div>

            <div class="card pad">
                <div class="card-head">
                    <h3>"Box score por jugador"</h3>
                    {box_seg}
                </div>
                <div class="table-wrap">
                    <table class="table box-table">
                        <thead>
                            <tr>{box_head}</tr>
                        </thead>
                        <tbody>{box_body}</tbody>
                    </table>
                </div>
                <p class="muted small">"Pulsa una cabecera para ordenar. ± es el diferencial de puntos mientras el jugador está en pista; Racha es su mejor serie de aciertos consecutivos."</p>
            </div>

            <div class="two-col">
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Tipo de jugada"</h3>
                        <span class="muted small">"Tiros de campo"</span>
                    </div>
                    <div class="table-wrap">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Jugada"</th>
                                    <th class="num">"Frec."</th>
                                    <th class="num">"TCA"</th>
                                    <th class="num">"TC%"</th>
                                    <th class="num">"PPP"</th>
                                </tr>
                            </thead>
                            <tbody>{play_type_views}</tbody>
                        </table>
                    </div>
                </div>
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Perfil de tiro"</h3>
                        <span class="muted small">"Real vs esperado"</span>
                    </div>
                    <div class="table-wrap">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Tipo"</th>
                                    <th class="num">"TCA"</th>
                                    <th class="num">"TC%"</th>
                                    <th class="num">"xFG%"</th>
                                    <th class="num">"+/-"</th>
                                </tr>
                            </thead>
                            <tbody>{profile_views}</tbody>
                        </table>
                    </div>
                </div>
            </div>
        </div>
    }
    .into_any()
}
