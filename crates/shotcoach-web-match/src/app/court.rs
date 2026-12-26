use std::collections::HashMap;

use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use super::*;

pub(crate) const ZONE_RECTS: [(&str, f64, f64, f64, f64); 11] = [
    ("paint_center", -2.45, 2.45, 0.0, 5.8),
    ("mid_center", -2.45, 2.45, 5.8, 8.3),
    ("wing_l_top", -6.6, -2.45, 5.8, 8.3),
    ("wing_r_top", 2.45, 6.6, 5.8, 8.3),
    ("wing_l_mid", -6.6, -2.45, 2.99, 5.8),
    ("wing_r_mid", 2.45, 6.6, 2.99, 5.8),
    ("corner_l", -7.5, -6.6, 0.0, 2.99),
    ("corner_r", 6.6, 7.5, 0.0, 2.99),
    ("three_l", -6.6, -2.45, 8.3, 10.6),
    ("three_c", -2.45, 2.45, 8.3, 10.6),
    ("three_r", 2.45, 6.6, 8.3, 10.6),
];

pub(crate) const ZONE_CENTERS: [(&str, f64, f64); 11] = [
    ("paint_center", 0.0, 3.2),
    ("mid_center", 0.0, 7.05),
    ("wing_l_top", -4.5, 7.05),
    ("wing_r_top", 4.5, 7.05),
    ("wing_l_mid", -4.5, 4.4),
    ("wing_r_mid", 4.5, 4.4),
    ("corner_l", -7.05, 1.5),
    ("corner_r", 7.05, 1.5),
    ("three_l", -4.5, 9.45),
    ("three_c", 0.0, 9.45),
    ("three_r", 4.5, 9.45),
];

pub(crate) fn zone_rect_svg(x0: f64, x1: f64, z0: f64, z1: f64, side: Side, half: bool) -> (f64, f64, f64, f64) {
    match side {
        Side::Home => (z0 * 50.0, (x0 + 7.5) * 50.0, (z1 - z0) * 50.0, (x1 - x0) * 50.0),
        Side::Away => {
            let base = if half { 14.0 } else { 28.0 };
            ((base - z1) * 50.0, (-x1 + 7.5) * 50.0, (z1 - z0) * 50.0, (x1 - x0) * 50.0)
        }
    }
}

pub(crate) fn zone_center_svg(cx: f64, cz: f64, side: Side, half: bool) -> (f64, f64) {
    match side {
        Side::Home => (cz * 50.0, (cx + 7.5) * 50.0),
        Side::Away => {
            let base = if half { 14.0 } else { 28.0 };
            ((base - cz) * 50.0, (-cx + 7.5) * 50.0)
        }
    }
}

pub(crate) fn shot_svg_xy(x: f64, z: f64, side: Side) -> (f64, f64) {
    match side {
        Side::Home => (z * 50.0, (x + 7.5) * 50.0),
        Side::Away => ((28.0 - z) * 50.0, (-x + 7.5) * 50.0),
    }
}

pub(crate) fn court_lines_views(half: bool, side: Side, line: &str) -> Vec<AnyView> {
    let mut out: Vec<AnyView> = Vec::new();
    let line = line.to_string();
    let lw = "2";
    let shapes = |out: &mut Vec<AnyView>| {
        let l = line.clone();
        out.push(view! { <rect x="0" y="252.5" width="290" height="245" fill="none" stroke=l.clone() stroke-width=lw /> }.into_any());
        out.push(view! { <circle cx="290" cy="375" r="90" fill="none" stroke=l.clone() stroke-width=lw /> }.into_any());
        out.push(view! { <line x1="60" y1="330" x2="60" y2="420" stroke=l.clone() stroke-width="3" /> }.into_any());
        out.push(view! { <circle cx="78.75" cy="375" r="11.25" fill="none" stroke="#e0b04a" stroke-width="2.5" /> }.into_any());
        out.push(view! { <path d="M 0 45 L 149.5 45 A 337.5 337.5 0 0 1 149.5 705 L 0 705" fill="none" stroke=l.clone() stroke-width=lw /> }.into_any());
    };
    if half {
        out.push(view! { <rect x="0" y="0" width="700" height="750" fill="none" stroke=line.clone() stroke-width="2.5" /> }.into_any());
        if side == Side::Home {
            shapes(&mut out);
        } else {
            let inner = {
                let mut v: Vec<AnyView> = Vec::new();
                shapes(&mut v);
                v
            };
            out.push(view! { <g transform="translate(700,0) scale(-1,1)">{inner}</g> }.into_any());
        }
    } else {
        out.push(view! { <rect x="0" y="0" width="1400" height="750" fill="none" stroke=line.clone() stroke-width="2.5" /> }.into_any());
        out.push(view! { <line x1="700" y1="0" x2="700" y2="750" stroke=line.clone() stroke-width="2" /> }.into_any());
        out.push(view! { <circle cx="700" cy="375" r="90" fill="none" stroke=line.clone() stroke-width="2" /> }.into_any());
        shapes(&mut out);
        let inner = {
            let mut v: Vec<AnyView> = Vec::new();
            shapes(&mut v);
            v
        };
        out.push(view! { <g transform="translate(1400,0) scale(-1,1)">{inner}</g> }.into_any());
    }
    out
}

pub(crate) fn zone_overlay_views(
    stats: &HashMap<String, ZoneStat>,
    side: Side,
    half: bool,
    show_labels: bool,
) -> Vec<AnyView> {
    let mut out: Vec<AnyView> = Vec::new();
    for (zone, x0, x1, z0, z1) in ZONE_RECTS {
        let Some(st) = stats.get(zone) else { continue };
        if st.attempted == 0 {
            continue;
        }
        let (rx, ry, rw, rh) = zone_rect_svg(x0, x1, z0, z1, side, half);
        let fill = zone_fill_color(st.pct);
        out.push(
            view! {
                <rect
                    x=format!("{:.1}", rx)
                    y=format!("{:.1}", ry)
                    width=format!("{:.1}", rw)
                    height=format!("{:.1}", rh)
                    fill=fill
                    fill-opacity="0.55"
                    stroke="none"
                />
            }
            .into_any(),
        );
    }
    if show_labels {
        for (zone, cx, cz) in ZONE_CENTERS {
            let Some(st) = stats.get(zone) else { continue };
            if st.attempted == 0 {
                continue;
            }
            let (sx, sy) = zone_center_svg(cx, cz, side, half);
            let fill = zone_fill_color(st.pct);
            let text_color = zone_text_color(st.pct);
            let label = fmt_pct(st.pct, 0);
            out.push(
                view! {
                    <g>
                        <rect x=format!("{:.1}", sx - 26.0) y=format!("{:.1}", sy - 13.0) width="52" height="26" rx="4" fill=fill fill-opacity="0.92" />
                        <text x=format!("{:.1}", sx) y=format!("{:.1}", sy + 4.0) text-anchor="middle" font-size="12" font-weight="700" fill=text_color>{label}</text>
                    </g>
                }
                .into_any(),
            );
        }
    }
    out
}

pub(crate) fn dot_views(
    shots: &[&MatchEvent],
    side_filter: Option<Side>,
    half: bool,
    selected: Option<&str>,
    active: Option<&str>,
    clickable: bool,
    s: AppState,
) -> Vec<AnyView> {
    let mut out: Vec<AnyView> = Vec::new();
    for sh in shots {
        let side = sh.team.unwrap_or(Side::Home);
        if let Some(f) = side_filter {
            if side != f {
                continue;
            }
        }
        let (sx, sy) = shot_svg_xy(sh.court_x(), sh.court_z(), side);
        if half && (sx < 0.0 || sx > 700.0) {
            continue;
        }
        let made = sh.is_made();
        let is_sel = selected.map(|id| id == sh.id).unwrap_or(false);
        let is_active = active.map(|id| id == sh.id).unwrap_or(false);
        let r = if is_sel || is_active { 10.0 } else { 7.0 };
        let fill = if made { "#4cc38a" } else { "none" };
        let stroke = if made { "#0b1a2b" } else { "#f0766c" };
        let sw = if is_sel || is_active { "3.5" } else { "2.5" };
        let id = sh.id.clone();
        let onclick = move |_: web_sys::MouseEvent| {
            s.map_selected.set(Some(id.clone()));
        };
        let circle = view! {
            <circle
                cx=format!("{:.1}", sx)
                cy=format!("{:.1}", sy)
                r=format!("{:.1}", r)
                fill=fill
                stroke=stroke
                stroke-width=sw
                style="cursor:pointer"
                on:click=onclick
            />
        };
        if clickable {
            out.push(circle.into_any());
        } else {
            out.push(
                view! {
                    <circle
                        cx=format!("{:.1}", sx)
                        cy=format!("{:.1}", sy)
                        r=format!("{:.1}", r)
                        fill=fill
                        stroke=stroke
                        stroke-width=sw
                    />
                }
                .into_any(),
            );
        }
    }
    out
}

pub(crate) fn court_svg(
    half: bool,
    side: Side,
    bg: &str,
    line: &str,
    zone_stats: Option<(&HashMap<String, ZoneStat>, &HashMap<String, ZoneStat>)>,
    shots: &[&MatchEvent],
    side_filter: Option<Side>,
    selected: Option<&str>,
    active: Option<&str>,
    show_dots: bool,
    show_labels: bool,
    clickable: bool,
    s: AppState,
) -> AnyView {
    let vb = if half { "0 0 700 750" } else { "0 0 1400 750" };
    let w = if half { "700" } else { "1400" };
    let mut children: Vec<AnyView> = Vec::new();
    children.push(view! { <rect x="0" y="0" width=w height="750" fill=bg.to_string() /> }.into_any());
    if let Some((home_stats, away_stats)) = zone_stats {
        if half {
            let st = if side == Side::Home { home_stats } else { away_stats };
            children.extend(zone_overlay_views(st, side, true, show_labels));
        } else {
            children.extend(zone_overlay_views(home_stats, Side::Home, false, show_labels));
            children.extend(zone_overlay_views(away_stats, Side::Away, false, show_labels));
        }
    }
    children.extend(court_lines_views(half, side, line));
    if show_dots {
        children.extend(dot_views(shots, side_filter, half, selected, active, clickable, s));
    }
    view! {
        <svg viewBox=vb width="100%" style="display:block;width:100%;height:auto" role="img" aria-label="Pista de baloncesto">
            {children}
        </svg>
    }
    .into_any()
}
