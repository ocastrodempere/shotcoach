use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use super::*;

pub(crate) fn streaks_tab(s: AppState) -> AnyView {
    view! { {move || streaks_body(s)} }.into_any()
}

pub(crate) fn momentum_chart(s: AppState, momentum: &[MomentumPoint], runs: &[Run], total_t: f64) -> AnyView {
    let svg_ref = NodeRef::<leptos::svg::Svg>::new();
    let width: f64 = 760.0;
    let height: f64 = 270.0;
    let pad_l: f64 = 36.0;
    let pad_r: f64 = 14.0;
    let pad_t: f64 = 22.0;
    let pad_b: f64 = 28.0;
    let plot_w = (width - pad_l - pad_r).max(100.0);
    let plot_h = height - pad_t - pad_b;
    let max_abs = momentum.iter().map(|p| (p.diff as f64).abs()).fold(10.0f64, f64::max);
    let y_max = (max_abs / 5.0).ceil() * 5.0;
    let total_t = total_t.max(1.0);
    let x_of = move |t: f64| pad_l + (t / total_t) * plot_w;
    let y_of = move |d: f64| pad_t + (1.0 - (d + y_max) / (2.0 * y_max)) * plot_h;
    let zero_y = y_of(0.0);

    let mut line = String::new();
    for (i, p) in momentum.iter().enumerate() {
        let x = x_of(p.t);
        let y = y_of(p.diff as f64);
        if i == 0 {
            line.push_str(&format!("M {:.1} {:.1}", x, y));
        } else {
            line.push_str(&format!(" H {:.1} V {:.1}", x, y));
        }
    }
    line.push_str(&format!(" H {:.1}", x_of(total_t)));
    let area = format!(
        "{} L {:.1} {:.1} L {:.1} {:.1} Z",
        line,
        x_of(total_t),
        zero_y,
        x_of(0.0),
        zero_y
    );

    let mut children: Vec<AnyView> = Vec::new();
    children.push(
        view! {
            <defs>
                <clipPath id="mom-pos">
                    <rect x=format!("{:.1}", pad_l) y=format!("{:.1}", pad_t) width=format!("{:.1}", plot_w) height=format!("{:.1}", (zero_y - pad_t).max(0.0)) />
                </clipPath>
                <clipPath id="mom-neg">
                    <rect x=format!("{:.1}", pad_l) y=format!("{:.1}", zero_y) width=format!("{:.1}", plot_w) height=format!("{:.1}", (height - pad_b - zero_y).max(0.0)) />
                </clipPath>
            </defs>
        }
        .into_any(),
    );
    for v in [-y_max, -y_max / 2.0, 0.0, y_max / 2.0, y_max] {
        let y = y_of(v);
        let label = if v > 0.0 { format!("+{}", v as i64) } else { format!("{}", v as i64) };
        let dash = if v == 0.0 { "none" } else { "3 4" };
        let sw = if v == 0.0 { "1.5" } else { "1" };
        children.push(
            view! {
                <g>
                    <line x1=format!("{:.1}", pad_l) x2=format!("{:.1}", width - pad_r) y1=format!("{:.1}", y) y2=format!("{:.1}", y) stroke="var(--line)" stroke-width=sw stroke-dasharray=dash />
                    <text x=format!("{:.1}", pad_l - 6.0) y=format!("{:.1}", y) text-anchor="end" dominant-baseline="middle" font-size="10" fill="var(--ink-muted)" font-weight="600">{label}</text>
                </g>
            }
            .into_any(),
        );
    }
    for q in 0..4 {
        let qf = q as f64;
        let qx = x_of(qf * 600.0);
        let mid = x_of(qf * 600.0 + 300.0);
        children.push(
            view! {
                <g>
                    {if q > 0 {
                        view! { <line x1=format!("{:.1}", qx) x2=format!("{:.1}", qx) y1=format!("{:.1}", pad_t) y2=format!("{:.1}", height - pad_b) stroke="var(--line)" stroke-width="1" /> }.into_any()
                    } else {
                        empty_view()
                    }}
                    <text x=format!("{:.1}", mid) y=format!("{:.1}", height - 8.0) text-anchor="middle" font-size="10" fill="var(--ink-muted)" font-weight="700">{format!("Q{}", q + 1)}</text>
                </g>
            }
            .into_any(),
        );
    }
    for r in runs.iter().filter(|r| r.points >= 8) {
        let x0 = x_of(r.start_t);
        let x1 = x_of(r.end_t);
        let w = (x1 - x0).max(3.0);
        let color = if r.team == Side::Home { "var(--home)" } else { "var(--away)" };
        children.push(
            view! {
                <g>
                    <rect x=format!("{:.1}", x0) y=format!("{:.1}", pad_t) width=format!("{:.1}", w) height=format!("{:.1}", plot_h) fill=color opacity="0.1" />
                    {if w > 30.0 {
                        view! {
                            <text x=format!("{:.1}", x0 + w / 2.0) y=format!("{:.1}", pad_t + 11.0) text-anchor="middle" font-size="10" font-weight="800" fill=color>{format!("{}-0", r.points)}</text>
                        }.into_any()
                    } else {
                        empty_view()
                    }}
                </g>
            }
            .into_any(),
        );
    }
    children.push(
        view! {
            <g clip-path="url(#mom-pos)">
                <path d=area.clone() fill="var(--home)" opacity="0.28" />
                <path d=line.clone() fill="none" stroke="var(--home)" stroke-width="2.2" stroke-linejoin="round" />
            </g>
        }
        .into_any(),
    );
    children.push(
        view! {
            <g clip-path="url(#mom-neg)">
                <path d=area fill="var(--away)" opacity="0.28" />
                <path d=line fill="none" stroke="var(--away)" stroke-width="2.2" stroke-linejoin="round" />
            </g>
        }
        .into_any(),
    );
    for r in runs.iter().filter(|r| r.points >= 6) {
        let cx = x_of(r.end_t);
        let cy = y_of((r.end_score.home - r.end_score.away) as f64);
        let stroke = if r.team == Side::Home { "var(--home)" } else { "var(--away)" };
        children.push(
            view! {
                <circle cx=format!("{:.1}", cx) cy=format!("{:.1}", cy) r="3.2" fill="var(--surface)" stroke=stroke stroke-width="2" />
            }
            .into_any(),
        );
    }
    let hover = s.momentum_hover.get();
    let hover_pt = if hover >= 0 { momentum.get(hover as usize).cloned() } else { None };
    if let Some(hp) = hover_pt.clone() {
        let hx = x_of(hp.t);
        let hy = y_of(hp.diff as f64);
        children.push(
            view! {
                <g pointer-events="none">
                    <line x1=format!("{:.1}", hx) x2=format!("{:.1}", hx) y1=format!("{:.1}", pad_t) y2=format!("{:.1}", height - pad_b) stroke="var(--ink-muted)" stroke-width="1" stroke-dasharray="3 3" />
                    <circle cx=format!("{:.1}", hx) cy=format!("{:.1}", hy) r="4.5" fill="var(--ink)" stroke="var(--surface)" stroke-width="2" />
                </g>
            }
            .into_any(),
        );
    }
    let momentum_c = momentum.to_vec();
    let on_move = move |ev: web_sys::PointerEvent| {
        let Some(el) = svg_ref.get_untracked() else {
            return;
        };
        let rect = el.get_bounding_client_rect();
        let x = ev.client_x() as f64 - rect.left();
        let t = ((x - pad_l) / plot_w) * total_t;
        let mut best = 0usize;
        let mut best_d = f64::INFINITY;
        for (i, p) in momentum_c.iter().enumerate() {
            let d = (p.t - t).abs();
            if d < best_d {
                best_d = d;
                best = i;
            }
        }
        if s.momentum_hover.get_untracked() != best as i32 {
            s.momentum_hover.set(best as i32);
        }
    };
    let momentum_c2 = momentum.to_vec();
    let on_click = move |_: web_sys::MouseEvent| {
        let h = s.momentum_hover.get_untracked();
        if h >= 0 {
            if let Some(p) = momentum_c2.get(h as usize) {
                jump_to_time(s, p.t, true);
            }
        }
    };
    let has_hover = hover_pt.is_some();
    let tooltip = hover_pt.map(|hp| {
        let left = x_of(hp.t).clamp(86.0, width - 86.0);
        let top = (y_of(hp.diff as f64) - 48.0).max(4.0);
        view! {
            <div class="mom-tooltip" style=format!("left:{}px;top:{}px", left, top)>
                <b>{format!("Q{} {}", hp.q, format_clock(hp.clock))}</b>
                <span>{format!("{}–{} ({})", hp.home, hp.away, signed_i(hp.diff))}</span>
            </div>
        }
        .into_any()
    });
    view! {
        <div class="momentum-wrap">
            <svg
                node_ref=svg_ref
                width=format!("{}", width)
                height=format!("{}", height)
                role="img"
                aria-label="Gráfico de momentum: diferencia de marcador a lo largo del partido"
                on:pointermove=on_move
                on:pointerleave=move |_| s.momentum_hover.set(-1)
                on:click=on_click
                style=if has_hover { "cursor:pointer;display:block" } else { "cursor:default;display:block" }
            >
                {children}
            </svg>
            {tooltip.unwrap_or_else(empty_view)}
        </div>
    }
    .into_any()
}

pub(crate) fn streaks_body(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else {
        return empty_view();
    };
    let m = &ds.match_data;
    let events = &ds.events;
    let streaks = compute_streaks(events, m);
    let momentum = compute_momentum(events);
    let idx = player_index(m);
    let total_t = (m.quarters.max(1) as f64) * m.quarter_seconds;
    let max_run = streaks.max_run.clone();
    let best_team_streak = [Side::Home, Side::Away]
        .into_iter()
        .filter_map(|side| {
            streaks
                .team_make_streaks
                .get(side.as_str())
                .cloned()
                .flatten()
                .map(|st| (side, st))
        })
        .max_by_key(|(_, st)| st.count);
    let longest_drought = streaks.droughts.first().cloned();
    let home_big = streaks.biggest_lead.get("home").cloned().unwrap_or_default();
    let away_big = streaks.biggest_lead.get("away").cloned().unwrap_or_default();
    let clutch_home = streaks.clutch.get("home").cloned().unwrap_or_default();
    let clutch_away = streaks.clutch.get("away").cloned().unwrap_or_default();

    let kpis = view! {
        <div class="kpi-grid">
            {kpi(
                "Mayor racha (parcial)",
                max_run.as_ref().map(|r| format!("{}-0", r.points)).unwrap_or_else(|| "–".into()),
                max_run.as_ref().map(|r| format!("{}, Q{}, {}–{}", team_name(m, r.team), r.q, format_clock(r.start_clock), format_clock(r.end_clock))).unwrap_or_default(),
                true,
            )}
            {if home_big.lead >= away_big.lead {
                kpi(
                    "Mayor ventaja",
                    format!("+{}", home_big.lead),
                    format!("{}, Q{} ({}–{})", team_short(m, Side::Home), home_big.q, home_big.score.home, home_big.score.away),
                    false,
                )
            } else {
                kpi(
                    "Mayor ventaja",
                    format!("+{}", away_big.lead),
                    format!("{}, Q{} ({}–{})", team_short(m, Side::Away), away_big.q, away_big.score.home, away_big.score.away),
                    false,
                )
            }}
            {kpi(
                "Cambios de liderato",
                format!("{}", streaks.lead_changes.len()),
                format!("{} empates durante el partido", streaks.ties),
                false,
            )}
            {kpi(
                "Mejor racha de aciertos",
                best_team_streak.as_ref().map(|(_, st)| format!("{} seguidos", st.count)).unwrap_or_else(|| "–".into()),
                best_team_streak.as_ref().map(|(side, st)| format!("{}, Q{}", team_short(m, *side), st.q)).unwrap_or_default(),
                false,
            )}
            {kpi(
                "Sequía más larga",
                longest_drought.as_ref().map(|d| format_minutes(d.duration_s as f64)).unwrap_or_else(|| "–".into()),
                longest_drought.as_ref().map(|d| format!("{} sin anotar, Q{}", team_short(m, d.team), d.q)).unwrap_or_default(),
                false,
            )}
            {kpi(
                "Clutch (últimos 5')",
                format!("{}/{} y {}/{}", clutch_home.fgm, clutch_home.fga, clutch_away.fgm, clutch_away.fga),
                format!("{} {}, {} {}", team_short(m, Side::Home), fmt_pct(clutch_home.pct, 0), team_short(m, Side::Away), fmt_pct(clutch_away.pct, 0)),
                false,
            )}
        </div>
    }
    .into_any();

    let big_runs = streaks
        .big_runs
        .iter()
        .map(|r| {
            let color = if r.team == Side::Home { "var(--home)" } else { "var(--away)" };
            let scorers = r
                .scorers
                .iter()
                .map(|sc| format!("{} {}", player_name(&idx, &sc.player_id), sc.points))
                .collect::<Vec<_>>()
                .join(", ");
            let start_t = r.start_t;
            view! {
                <div class=format!("run-row {}", r.team.as_str())>
                    <div class="run-score" style=format!("color:{}", color)>{format!("{}-0", r.points)}</div>
                    <div class="run-body">
                        <div class="run-title">
                            {team_dot(r.team, 8)}" "<b>{team_name(m, r.team)}</b>
                            <span class="muted">{format!("Q{}, {}–{}", r.q, format_clock(r.start_clock), format_clock(r.end_clock))}</span>
                        </div>
                        <div class="run-sub">
                            {format!("{}–{} → {}–{}. {}", r.start_score.home, r.start_score.away, r.end_score.home, r.end_score.away, scorers)}
                        </div>
                    </div>
                    <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| jump_to_time(s, start_t, true)>"Ver"</button>
                </div>
            }
        })
        .collect_view();

    let player_streaks = streaks
        .player_make_streaks
        .iter()
        .take(10)
        .map(|st| {
            let start_t = st.start_t;
            let when = format_clock(m.quarter_seconds - (st.start_t - (st.q as f64 - 1.0) * m.quarter_seconds));
            view! {
                <tr>
                    <td class="lead">
                        <span class="team-cell">{team_dot(st.team, 8)}" "{player_name(&idx, &st.player_id)}</span>
                    </td>
                    <td class="num"><b>{format!("{}", st.count)}</b></td>
                    <td class="muted">{format!("Q{}, {}", st.q, when)}</td>
                    <td class="num">
                        <button type="button" class="btn btn-ghost btn-sm" on:click=move |_| jump_to_time(s, start_t, true)>"Ver"</button>
                    </td>
                </tr>
            }
        })
        .collect_view();

    let mut mini_rows: Vec<AnyView> = Vec::new();
    for d in &streaks.droughts {
        mini_rows.push(
            view! {
                <div class="mini-row">
                    {chip(if d.team == Side::Home { "home" } else { "away" }, team_short(m, d.team))}
                    <span><b>{format_minutes(d.duration_s as f64)}</b>{format!(" sin anotar, Q{}", d.q)}</span>
                </div>
            }
            .into_any(),
        );
    }
    for lc in &streaks.lead_changes {
        mini_rows.push(
            view! {
                <div class="mini-row">
                    {chip(if lc.to == Side::Home { "home" } else { "away" }, team_short(m, lc.to))}
                    <span>{format!("Cambio de liderato, Q{} {}, ", lc.q, format_clock(lc.clock))}<b>{format!("{}–{}", lc.score.home, lc.score.away)}</b></span>
                </div>
            }
            .into_any(),
        );
    }

    view! {
        <div class="stack">
            <div class="card pad">
                <div class="card-head">
                    <h3>"Momentum del partido"</h3>
                    <div class="legend-inline">
                        <span>{team_dot(Side::Home, 8)}" "{team_name(m, Side::Home)}</span>
                        <span>{team_dot(Side::Away, 8)}" "{team_name(m, Side::Away)}</span>
                        <span class="muted small">"Diferencia de marcador. Pulsa para ir al replay."</span>
                    </div>
                </div>
                {momentum_chart(s, &momentum, &streaks.runs, total_t)}
            </div>

            {kpis}

            <div class="card pad">
                <div class="card-head">
                    <h3>"Parciales (rachas de anotación)"</h3>
                    <span class="muted small">"Rachas de 6 o más puntos sin respuesta"</span>
                </div>
                <div class="runs-list">{big_runs}</div>
            </div>

            <div class="two-col">
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Rachas de aciertos por jugador"</h3>
                        <span class="muted small">"Mejor serie consecutiva sin fallar"</span>
                    </div>
                    <div class="table-wrap">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Jugador"</th>
                                    <th class="num">"Aciertos"</th>
                                    <th>"Cuándo"</th>
                                    <th></th>
                                </tr>
                            </thead>
                            <tbody>{player_streaks}</tbody>
                        </table>
                    </div>
                </div>
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Sequías y cambios de liderato"</h3>
                    </div>
                    <div class="mini-list">{mini_rows}</div>
                </div>
            </div>
        </div>
    }
    .into_any()
}
