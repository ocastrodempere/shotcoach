use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::court::*;
use crate::logic::court3d::*;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot3DSource {
    Partido,
    Map,
}

fn ctx2d(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    canvas
        .get_context("2d")
        .ok()
        .flatten()?
        .dyn_into::<CanvasRenderingContext2d>()
        .ok()
}

fn team_color(m: &Match, side: Side) -> String {
    let c = m.teams.get(side).color.trim();
    if c.is_empty() {
        if side == Side::Home {
            "#0054a6".to_string()
        } else {
            "#3f4a56".to_string()
        }
    } else {
        c.to_string()
    }
}

fn current_shot_for(s: &AppState, source: Shot3DSource) -> Option<MatchEvent> {
    let ds = s.dataset.get_untracked()?;
    match source {
        Shot3DSource::Partido => {
            let events = replay_events(&ds);
            let cursor = s.cursor.get_untracked();
            let anim = s.anim.get_untracked();
            let anim_shot = anim.and_then(|a| events.get(a.index as usize).filter(|e| e.is_shot()).cloned());
            if let Some(sh) = anim_shot {
                return Some(sh);
            }
            if cursor >= 0 {
                events[..((cursor as usize + 1).min(events.len()))]
                    .iter()
                    .rev()
                    .find(|e| e.is_shot())
                    .cloned()
            } else {
                None
            }
        }
        Shot3DSource::Map => {
            let sel = s.map_selected.get_untracked()?;
            ds.events.iter().find(|e| e.id == sel && e.is_shot()).cloned()
        }
    }
}

enum Fill<'a> {
    Color(&'a str),
    Gradient(&'a CanvasGradient),
}

fn fill_poly_3d(ctx: &CanvasRenderingContext2d, view: &View3D, pts: &[Vec3], fill: Fill) {
    let cam: Vec<CamPoint> = pts.iter().map(|p| view.to_cam(*p)).collect();
    let near = 0.1;
    let mut out: Vec<CamPoint> = Vec::new();
    let n = cam.len();
    if n == 0 {
        return;
    }
    for i in 0..n {
        let a = cam[i];
        let b = cam[(i + 1) % n];
        let ain = a.z > near;
        let bin = b.z > near;
        if ain {
            out.push(a);
        }
        if ain != bin {
            let t = (near - a.z) / (b.z - a.z);
            out.push(CamPoint {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                z: near,
            });
        }
    }
    if out.len() < 3 {
        return;
    }
    ctx.begin_path();
    for (i, c) in out.iter().enumerate() {
        let p = view.proj_cam(*c);
        if i == 0 {
            ctx.move_to(p.x, p.y);
        } else {
            ctx.line_to(p.x, p.y);
        }
    }
    ctx.close_path();
    match fill {
        Fill::Color(c) => ctx.set_fill_style_str(c),
        Fill::Gradient(g) => ctx.set_fill_style_canvas_gradient(g),
    }
    ctx.fill();
}

fn stroke_3d(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    pts: &[Vec3],
    stroke: &str,
    width: f64,
    closed: bool,
    dash: Option<&[f64]>,
    alpha: f64,
) {
    let cam: Vec<CamPoint> = pts.iter().map(|p| view.to_cam(*p)).collect();
    let n = cam.len();
    if n < 2 {
        return;
    }
    let near = 0.1;
    let count = if closed { n } else { n - 1 };
    ctx.save();
    ctx.set_stroke_style_str(stroke);
    ctx.set_line_width(width);
    ctx.set_global_alpha(alpha);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    if let Some(d) = dash {
        let arr = js_sys::Array::new();
        for v in d {
            arr.push(&JsValue::from_f64(*v));
        }
        let _ = ctx.set_line_dash(arr.as_ref());
    }
    ctx.begin_path();
    for i in 0..count {
        let mut a = cam[i];
        let mut b = cam[(i + 1) % n];
        if a.z <= near && b.z <= near {
            continue;
        }
        if a.z <= near {
            let t = (near - a.z) / (b.z - a.z);
            a = CamPoint {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                z: near,
            };
        }
        if b.z <= near {
            let t = (near - b.z) / (a.z - b.z);
            b = CamPoint {
                x: b.x + (a.x - b.x) * t,
                y: b.y + (a.y - b.y) * t,
                z: near,
            };
        }
        let pa = view.proj_cam(a);
        let pb = view.proj_cam(b);
        ctx.move_to(pa.x, pa.y);
        ctx.line_to(pb.x, pb.y);
    }
    ctx.stroke();
    ctx.restore();
}

fn floor_disc(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    x: f64,
    z: f64,
    r: f64,
    fill: Option<&str>,
    stroke: Option<&str>,
    line_width: f64,
) {
    let Some(c) = view.project(Vec3::new(x, 0.02, z)) else {
        return;
    };
    let Some(px) = view.project(Vec3::new(x + r, 0.02, z)) else {
        return;
    };
    let Some(pz) = view.project(Vec3::new(x, 0.02, z + r)) else {
        return;
    };
    let ax = px.x - c.x;
    let ay = px.y - c.y;
    let bx = pz.x - c.x;
    let by = pz.y - c.y;
    ctx.save();
    let _ = ctx.transform(ax, ay, bx, by, c.x, c.y);
    ctx.begin_path();
    let _ = ctx.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::PI * 2.0);
    ctx.restore();
    if let Some(f) = fill {
        ctx.set_fill_style_str(f);
        ctx.fill();
    }
    if let Some(s) = stroke {
        ctx.set_stroke_style_str(s);
        ctx.set_line_width(line_width);
        ctx.stroke();
    }
}

fn draw_ball_3d(ctx: &CanvasRenderingContext2d, p: Proj, r: f64, alpha: f64) {
    ctx.save();
    ctx.set_global_alpha(alpha);
    if let Ok(g) = ctx.create_radial_gradient(p.x - r * 0.35, p.y - r * 0.4, r * 0.15, p.x, p.y, r * 1.05) {
        let _ = g.add_color_stop(0.0, "#ffc078");
        let _ = g.add_color_stop(0.45, "#f97316");
        let _ = g.add_color_stop(1.0, "#b45309");
        ctx.begin_path();
        let _ = ctx.arc(p.x, p.y, r, 0.0, std::f64::consts::PI * 2.0);
        ctx.set_fill_style_canvas_gradient(&g);
        ctx.fill();
        ctx.set_line_width((r * 0.12).max(1.0));
        ctx.set_stroke_style_str("#7c2d12");
        ctx.stroke();
    }
    ctx.save();
    ctx.begin_path();
    let _ = ctx.arc(p.x, p.y, r, 0.0, std::f64::consts::PI * 2.0);
    ctx.clip();
    ctx.set_line_width((r * 0.11).max(0.8));
    ctx.set_stroke_style_str("rgba(124,45,18,0.85)");
    ctx.begin_path();
    ctx.move_to(p.x - r, p.y);
    ctx.line_to(p.x + r, p.y);
    ctx.stroke();
    ctx.begin_path();
    ctx.move_to(p.x, p.y - r);
    ctx.line_to(p.x, p.y + r);
    ctx.stroke();
    ctx.begin_path();
    let _ = ctx.ellipse(p.x - r * 0.95, p.y, r * 0.7, r * 1.05, 0.0, 0.0, std::f64::consts::PI * 2.0);
    ctx.stroke();
    ctx.begin_path();
    let _ = ctx.ellipse(p.x + r * 0.95, p.y, r * 0.7, r * 1.05, 0.0, 0.0, std::f64::consts::PI * 2.0);
    ctx.stroke();
    ctx.restore();
    ctx.begin_path();
    let _ = ctx.arc(p.x - r * 0.32, p.y - r * 0.36, r * 0.22, 0.0, std::f64::consts::PI * 2.0);
    ctx.set_fill_style_str("rgba(255,255,255,0.5)");
    ctx.fill();
    ctx.restore();
}

fn pill_label(
    ctx: &CanvasRenderingContext2d,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
    text: &str,
    bg: Option<&str>,
    color: Option<&str>,
    size: Option<f64>,
) {
    let size = size.unwrap_or_else(|| clamp(w / 60.0, 10.5, 11.5));
    ctx.save();
    ctx.set_font(&format!(
        "700 {}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif",
        size
    ));
    let tw = ctx.measure_text(text).map(|m| m.width()).unwrap_or(0.0);
    let pw = tw + size * 1.2;
    let ph = size + 8.0;
    let bx = clamp(x - pw / 2.0, 4.0, w - pw - 4.0);
    let by = clamp(y - ph / 2.0, 4.0, h - ph - 4.0);
    ctx.begin_path();
    ctx.rect(bx, by, pw, ph);
    ctx.set_fill_style_str(bg.unwrap_or("rgba(8, 14, 22, 0.86)"));
    ctx.fill();
    ctx.set_line_width(1.0);
    ctx.set_stroke_style_str("rgba(255, 255, 255, 0.16)");
    ctx.stroke();
    ctx.set_fill_style_str(color.unwrap_or("#f0f3f6"));
    ctx.set_text_align("center");
    ctx.set_text_baseline("middle");
    let _ = ctx.fill_text(text, bx + pw / 2.0, by + ph / 2.0 + 0.5);
    ctx.restore();
}

fn draw_court(ctx: &CanvasRenderingContext2d, view: &View3D, w: f64, h: f64) {
    let bg = ctx.create_linear_gradient(0.0, 0.0, 0.0, h);
    let _ = bg.add_color_stop(0.0, "#0e2136");
    let _ = bg.add_color_stop(1.0, "#081422");
    ctx.set_fill_style_canvas_gradient(&bg);
    ctx.fill_rect(0.0, 0.0, w, h);

    let far = view.project(Vec3::new(0.0, 0.0, LEN));
    let near = view.project(Vec3::new(0.0, 0.0, 0.0));
    let wood = ctx.create_linear_gradient(
        0.0,
        far.map(|p| p.y).unwrap_or(0.0),
        0.0,
        near.map(|p| p.y).unwrap_or(h),
    );
    let _ = wood.add_color_stop(0.0, "#e7d2a8");
    let _ = wood.add_color_stop(0.5, "#f2e2c2");
    let _ = wood.add_color_stop(1.0, "#f8ecd2");
    fill_poly_3d(
        ctx,
        view,
        &[
            Vec3::new(-HALF_W, 0.0, 0.0),
            Vec3::new(HALF_W, 0.0, 0.0),
            Vec3::new(HALF_W, 0.0, LEN),
            Vec3::new(-HALF_W, 0.0, LEN),
        ],
        Fill::Gradient(&wood),
    );
    let mut z = 0.5;
    while z < LEN {
        stroke_3d(
            ctx,
            view,
            &[Vec3::new(-HALF_W, 0.005, z), Vec3::new(HALF_W, 0.005, z)],
            "rgba(120, 80, 30, 0.09)",
            1.0,
            false,
            None,
            1.0,
        );
        z += 0.5;
    }
    for end in 0..2 {
        let base_z = if end == 0 { 0.0 } else { LEN };
        let dir = if end == 0 { 1.0 } else { -1.0 };
        fill_poly_3d(
            ctx,
            view,
            &[
                Vec3::new(-PAINT_HALF, 0.01, base_z),
                Vec3::new(PAINT_HALF, 0.01, base_z),
                Vec3::new(PAINT_HALF, 0.01, base_z + dir * PAINT_LEN),
                Vec3::new(-PAINT_HALF, 0.01, base_z + dir * PAINT_LEN),
            ],
            Fill::Color("rgba(0, 84, 166, 0.12)"),
        );
    }

    let line = "#1c3d63";
    let lw = (w / 420.0).max(1.6);
    stroke_3d(
        ctx,
        view,
        &[
            Vec3::new(-HALF_W, 0.02, 0.0),
            Vec3::new(HALF_W, 0.02, 0.0),
            Vec3::new(HALF_W, 0.02, LEN),
            Vec3::new(-HALF_W, 0.02, LEN),
        ],
        line,
        lw,
        true,
        None,
        0.9,
    );
    stroke_3d(
        ctx,
        view,
        &[Vec3::new(-HALF_W, 0.02, HALF_LEN), Vec3::new(HALF_W, 0.02, HALF_LEN)],
        line,
        lw,
        false,
        None,
        0.9,
    );
    let mut centre: Vec<Vec3> = Vec::with_capacity(41);
    for i in 0..=40 {
        let a = (i as f64 / 40.0) * std::f64::consts::PI * 2.0;
        centre.push(Vec3::new(FT_R * a.sin(), 0.02, HALF_LEN + FT_R * a.cos()));
    }
    stroke_3d(ctx, view, &centre, line, lw, false, None, 0.85);

    for end in 0..2 {
        let base_z = if end == 0 { 0.0 } else { LEN };
        let dir = if end == 0 { 1.0 } else { -1.0 };
        let z_at = |offset: f64| base_z + dir * offset;
        stroke_3d(
            ctx,
            view,
            &[
                Vec3::new(-PAINT_HALF, 0.02, z_at(0.0)),
                Vec3::new(-PAINT_HALF, 0.02, z_at(PAINT_LEN)),
                Vec3::new(PAINT_HALF, 0.02, z_at(PAINT_LEN)),
                Vec3::new(PAINT_HALF, 0.02, z_at(0.0)),
            ],
            line,
            lw,
            false,
            None,
            0.9,
        );
        let mut ft_solid: Vec<Vec3> = Vec::with_capacity(25);
        let mut ft_dash: Vec<Vec3> = Vec::with_capacity(25);
        for i in 0..=24 {
            let phi = -std::f64::consts::FRAC_PI_2 + (i as f64 / 24.0) * std::f64::consts::PI;
            ft_solid.push(Vec3::new(FT_R * phi.sin(), 0.02, z_at(PAINT_LEN + FT_R * phi.cos())));
            ft_dash.push(Vec3::new(FT_R * phi.sin(), 0.02, z_at(PAINT_LEN - FT_R * phi.cos())));
        }
        stroke_3d(ctx, view, &ft_solid, line, lw, false, None, 0.85);
        stroke_3d(ctx, view, &ft_dash, line, lw, false, Some(&[5.0, 5.0]), 0.7);
        let mut arc: Vec<Vec3> = Vec::with_capacity(49);
        let corner_phi = CORNER_X.atan2(corner_z() - HOOP_Z);
        for i in 0..=48 {
            let phi = -corner_phi + (i as f64 / 48.0) * (2.0 * corner_phi);
            arc.push(Vec3::new(THREE_R * phi.sin(), 0.02, z_at(HOOP_Z + THREE_R * phi.cos())));
        }
        let mut three: Vec<Vec3> = Vec::with_capacity(53);
        three.push(Vec3::new(-CORNER_X, 0.02, z_at(0.0)));
        three.push(Vec3::new(-CORNER_X, 0.02, z_at(corner_z())));
        three.extend(arc);
        three.push(Vec3::new(CORNER_X, 0.02, z_at(corner_z())));
        three.push(Vec3::new(CORNER_X, 0.02, z_at(0.0)));
        stroke_3d(ctx, view, &three, line, lw, false, None, 0.9);
        let mut ra: Vec<Vec3> = Vec::with_capacity(21);
        for i in 0..=20 {
            let phi = -std::f64::consts::FRAC_PI_2 + (i as f64 / 20.0) * std::f64::consts::PI;
            ra.push(Vec3::new(1.25 * phi.sin(), 0.02, z_at(HOOP_Z + 1.25 * phi.cos())));
        }
        stroke_3d(ctx, view, &ra, line, lw * 0.85, false, None, 0.75);
        for zz in [1.75, 2.65, 3.55, 4.45] {
            for sgn in [-1.0, 1.0] {
                stroke_3d(
                    ctx,
                    view,
                    &[
                        Vec3::new(sgn * PAINT_HALF, 0.02, z_at(zz)),
                        Vec3::new(sgn * (PAINT_HALF + 0.18), 0.02, z_at(zz)),
                    ],
                    line,
                    lw * 0.9,
                    false,
                    None,
                    0.8,
                );
            }
        }
    }
}

fn draw_hoop(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    hoop_z: f64,
    active_color: Option<&str>,
    pulse: f64,
) {
    let base_z = if hoop_z < HALF_LEN { 0.0 } else { LEN };
    let dir = if hoop_z < HALF_LEN { 1.0 } else { -1.0 };
    let z_at = |offset: f64| base_z + dir * offset;
    stroke_3d(
        ctx,
        view,
        &[
            Vec3::new(0.0, 0.0, z_at(0.28)),
            Vec3::new(0.0, 3.35, z_at(0.28)),
            Vec3::new(0.0, 3.35, z_at(1.2)),
        ],
        "#2b3648",
        5.0,
        false,
        None,
        1.0,
    );
    let board = [
        Vec3::new(-0.9, 2.9, z_at(1.2)),
        Vec3::new(0.9, 2.9, z_at(1.2)),
        Vec3::new(0.9, 3.95, z_at(1.2)),
        Vec3::new(-0.9, 3.95, z_at(1.2)),
    ];
    fill_poly_3d(ctx, view, &board, Fill::Color("rgba(255, 255, 255, 0.88)"));
    stroke_3d(ctx, view, &board, "#1c3d63", 2.0, true, None, 1.0);
    stroke_3d(
        ctx,
        view,
        &[
            Vec3::new(-0.295, 3.05, z_at(1.2)),
            Vec3::new(0.295, 3.05, z_at(1.2)),
            Vec3::new(0.295, 3.5, z_at(1.2)),
            Vec3::new(-0.295, 3.5, z_at(1.2)),
        ],
        "#c2410c",
        2.0,
        true,
        None,
        1.0,
    );
    let n = 12;
    let mut top: Vec<Vec3> = Vec::with_capacity(n);
    let mut mid: Vec<Vec3> = Vec::with_capacity(n);
    let mut bot: Vec<Vec3> = Vec::with_capacity(n);
    for i in 0..n {
        let a = (i as f64 / n as f64) * std::f64::consts::PI * 2.0;
        top.push(Vec3::new(RIM_R * a.sin(), HOOP_Y, hoop_z + RIM_R * a.cos()));
        mid.push(Vec3::new(
            0.17 * (a + 0.26).sin(),
            2.84,
            hoop_z + 0.17 * (a + 0.26).cos(),
        ));
        bot.push(Vec3::new(0.12 * a.sin(), 2.62, hoop_z + 0.12 * a.cos()));
    }
    for i in 0..n {
        stroke_3d(
            ctx,
            view,
            &[top[i], mid[i], bot[i]],
            "rgba(255,255,255,0.8)",
            1.2,
            false,
            None,
            1.0,
        );
        stroke_3d(
            ctx,
            view,
            &[top[i], mid[(i + n - 1) % n], bot[i]],
            "rgba(255,255,255,0.55)",
            1.0,
            false,
            None,
            1.0,
        );
    }
    stroke_3d(ctx, view, &mid, "rgba(255,255,255,0.7)", 1.1, true, None, 1.0);
    stroke_3d(ctx, view, &bot, "rgba(255,255,255,0.65)", 1.1, true, None, 1.0);
    let mut rim: Vec<Vec3> = Vec::with_capacity(33);
    for i in 0..=32 {
        let a = (i as f64 / 32.0) * std::f64::consts::PI * 2.0;
        rim.push(Vec3::new(RIM_R * a.sin(), HOOP_Y, hoop_z + RIM_R * a.cos()));
    }
    stroke_3d(ctx, view, &rim, "#9a3412", 5.0, false, None, 1.0);
    stroke_3d(ctx, view, &rim, "#fb923c", 2.8, false, None, 1.0);
    if let Some(color) = active_color {
        let mut ring: Vec<Vec3> = Vec::with_capacity(33);
        for i in 0..=32 {
            let a = (i as f64 / 32.0) * std::f64::consts::PI * 2.0;
            ring.push(Vec3::new(0.42 * a.sin(), HOOP_Y + 0.01, hoop_z + 0.42 * a.cos()));
        }
        stroke_3d(ctx, view, &ring, color, 2.4, false, None, 0.25 + 0.5 * pulse);
    }
}

fn draw_dots(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    dots: &[&MatchEvent],
    dot_appear: Option<&HashMap<String, f64>>,
    now: f64,
    active_shot: Option<&MatchEvent>,
    anim_start: Option<f64>,
    anim_duration: Option<f64>,
) {
    for s in dots {
        if let Some(a) = active_shot {
            if a.id == s.id {
                let p = match (anim_start, anim_duration) {
                    (Some(st), Some(dur)) if dur > 0.0 => (now - st) / dur,
                    _ => 1.0,
                };
                if p < 1.0 {
                    continue;
                }
            }
        }
        let mut pop = 1.0;
        if let Some(map) = dot_appear {
            if let Some(appear) = map.get(&s.id) {
                let k = clamp((now - appear) / 260.0, 0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                pop = 1.0 + 0.35 * (k * std::f64::consts::PI).sin() * (1.0 - k);
            }
        }
        let pos = shot_court_3d(s);
        let Some(c) = view.project(Vec3::new(pos.0, 0.02, pos.1)) else {
            continue;
        };
        let r = clamp(0.16 * c.s, 3.2, 9.0) * pop;
        let made = s.is_made();
        ctx.save();
        ctx.begin_path();
        let _ = ctx.arc(c.x, c.y, r, 0.0, std::f64::consts::PI * 2.0);
        if made {
            ctx.set_fill_style_str("#2fa968");
            ctx.fill();
            ctx.set_line_width(1.5);
            ctx.set_stroke_style_str("#ffffff");
            ctx.stroke();
        } else {
            ctx.set_fill_style_str("rgba(255,255,255,0.92)");
            ctx.fill();
            ctx.set_line_width(2.1);
            ctx.set_stroke_style_str("#e5484d");
            ctx.stroke();
            let k = r * 0.42;
            ctx.begin_path();
            ctx.move_to(c.x - k, c.y - k);
            ctx.line_to(c.x + k, c.y + k);
            ctx.move_to(c.x + k, c.y - k);
            ctx.line_to(c.x - k, c.y + k);
            ctx.set_line_width(1.6);
            ctx.set_stroke_style_str("#e5484d");
            ctx.stroke();
        }
        ctx.restore();
    }
}

fn round_rect_path(ctx: &CanvasRenderingContext2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let radius = r.min(w / 2.0).min(h / 2.0);
    ctx.begin_path();
    ctx.move_to(x + radius, y);
    ctx.line_to(x + w - radius, y);
    ctx.quadratic_curve_to(x + w, y, x + w, y + radius);
    ctx.line_to(x + w, y + h - radius);
    ctx.quadratic_curve_to(x + w, y + h, x + w - radius, y + h);
    ctx.line_to(x + radius, y + h);
    ctx.quadratic_curve_to(x, y + h, x, y + h - radius);
    ctx.line_to(x, y + radius);
    ctx.quadratic_curve_to(x, y, x + radius, y);
    ctx.close_path();
}

struct PlayerOpts<'a> {
    jump: f64,
    crouch: f64,
    arm_lift: f64,
    number: &'a str,
    alpha: f64,
}

fn draw_player(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    pos: (f64, f64),
    team_color: &str,
    opts: &PlayerOpts,
) {
    let base = if team_color.is_empty() { "#0054a6" } else { team_color };
    let jersey = base.to_string();
    let jersey_hi = shade_hex(base, 0.3);
    let jersey_lo = shade_hex(base, -0.25);
    let shorts = shade_hex(base, -0.12);
    let skin = "#c98d5f";
    let skin_hi = "#e2ad7d";
    let hair = "#2a1d16";
    let height = 1.9;
    let jump = opts.jump.max(0.0);
    let crouch = clamp(opts.crouch, 0.0, 1.0);
    let Some(feet) = view.project(Vec3::new(pos.0, jump, pos.1)) else {
        return;
    };
    let Some(head) = view.project(Vec3::new(pos.0, height + jump, pos.1)) else {
        return;
    };
    let h = feet.y - head.y;
    if h < 9.0 {
        return;
    }
    let cx = (feet.x + head.x) / 2.0;
    let foot_y = feet.y;
    let top_y = head.y;
    ctx.save();
    ctx.set_global_alpha(opts.alpha);
    floor_disc(ctx, view, pos.0, pos.1, 0.42, Some("rgba(8, 14, 22, 0.3)"), None, 1.5);
    let head_r = h * 0.085;
    let head_cy = top_y + head_r * 1.15;
    let shoulder_y = head_cy + head_r * 1.15;
    let crouch_drop = crouch * h * 0.07;
    let hip_y = foot_y - h * 0.47 + crouch_drop;
    let knee_y = foot_y - h * 0.24 + crouch_drop * 0.45;
    let torso_w = h * 0.2;
    let leg_w = h * 0.075;
    let arm_w = h * 0.055;
    let stance = torso_w * (0.42 + crouch * 0.12);
    ctx.set_line_cap("round");
    ctx.set_stroke_style_str(skin);
    ctx.set_line_width(leg_w);
    for s in [-1.0, 1.0] {
        let hip_x = cx + s * torso_w * 0.32;
        let foot_x = cx + s * stance;
        ctx.begin_path();
        ctx.move_to(hip_x, hip_y);
        ctx.line_to(hip_x + s * torso_w * (0.08 + crouch * 0.1), knee_y);
        ctx.line_to(foot_x, foot_y - h * 0.02);
        ctx.stroke();
    }
    ctx.set_fill_style_str("#f4f4f2");
    for s in [-1.0, 1.0] {
        let foot_x = cx + s * stance;
        ctx.begin_path();
        let _ = ctx.ellipse(
            foot_x + s * h * 0.015,
            foot_y - h * 0.012,
            h * 0.055,
            h * 0.026,
            0.0,
            0.0,
            std::f64::consts::PI * 2.0,
        );
        ctx.fill();
    }
    ctx.set_fill_style_str(&shorts);
    round_rect_path(ctx, cx - torso_w * 0.56, hip_y - h * 0.05, torso_w * 1.12, h * 0.17, h * 0.03);
    ctx.fill();
    ctx.set_stroke_style_str("rgba(255,255,255,0.28)");
    ctx.set_line_width((h * 0.008).max(1.0));
    ctx.stroke();
    let torso_top = shoulder_y;
    let torso_bottom = hip_y + h * 0.02;
    let grad = ctx.create_linear_gradient(cx - torso_w, torso_top, cx + torso_w, torso_bottom);
    let _ = grad.add_color_stop(0.0, &jersey_hi);
    let _ = grad.add_color_stop(0.45, &jersey);
    let _ = grad.add_color_stop(1.0, &jersey_lo);
    ctx.set_fill_style_canvas_gradient(&grad);
    round_rect_path(
        ctx,
        cx - torso_w * 0.52,
        torso_top,
        torso_w * 1.04,
        torso_bottom - torso_top,
        h * 0.035,
    );
    ctx.fill();
    ctx.set_stroke_style_str("rgba(255,255,255,0.35)");
    ctx.set_line_width((h * 0.008).max(1.0));
    ctx.stroke();
    ctx.set_stroke_style_str("rgba(255,255,255,0.55)");
    ctx.set_line_width((h * 0.012).max(1.0));
    ctx.begin_path();
    ctx.move_to(cx - torso_w * 0.3, torso_top + h * 0.015);
    ctx.quadratic_curve_to(cx, torso_top + h * 0.06, cx + torso_w * 0.3, torso_top + h * 0.015);
    ctx.stroke();
    if !opts.number.is_empty() {
        ctx.set_fill_style_str("rgba(255,255,255,0.92)");
        ctx.set_font(&format!(
            "800 {}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif",
            (h * 0.16).max(7.0)
        ));
        ctx.set_text_align("center");
        ctx.set_text_baseline("middle");
        let _ = ctx.fill_text(opts.number, cx, (torso_top + torso_bottom) / 2.0 + h * 0.01);
    }
    let lift = clamp(opts.arm_lift, 0.0, 1.0);
    let shoulder_l = (cx - torso_w * 0.5, torso_top + h * 0.04);
    let shoulder_r = (cx + torso_w * 0.5, torso_top + h * 0.04);
    let hand_up_y = top_y - h * 0.02;
    let hand_up_lx = cx - torso_w * 0.34;
    let hand_up_rx = cx + torso_w * 0.34;
    let hand_chest_y = torso_top + h * 0.14;
    let hand_lx = shoulder_l.0 - torso_w * 0.18;
    let hand_rx = shoulder_r.0 + torso_w * 0.18;
    let hand_y = hand_chest_y + (hand_up_y - hand_chest_y) * lift;
    let hand_lx2 = hand_lx + (hand_up_lx - hand_lx) * lift;
    let hand_rx2 = hand_rx + (hand_up_rx - hand_rx) * lift;
    ctx.set_stroke_style_str(skin);
    ctx.set_line_width(arm_w);
    ctx.set_line_cap("round");
    for (sh, hx) in [(shoulder_l, hand_lx2), (shoulder_r, hand_rx2)] {
        let elbow_x = (sh.0 + hx) / 2.0 + if hx < cx { -h * 0.035 } else { h * 0.035 };
        let elbow_y = (sh.1 + hand_y) / 2.0 + h * 0.02 * (1.0 - lift);
        ctx.begin_path();
        ctx.move_to(sh.0, sh.1);
        ctx.quadratic_curve_to(elbow_x, elbow_y, hx, hand_y);
        ctx.stroke();
    }
    ctx.set_fill_style_str(skin_hi);
    for hx in [hand_lx2, hand_rx2] {
        ctx.begin_path();
        let _ = ctx.arc(hx, hand_y, arm_w * 0.62, 0.0, std::f64::consts::PI * 2.0);
        ctx.fill();
    }
    ctx.begin_path();
    let _ = ctx.arc(cx, head_cy, head_r, 0.0, std::f64::consts::PI * 2.0);
    ctx.fill();
    ctx.set_fill_style_str(hair);
    ctx.begin_path();
    let _ = ctx.arc(
        cx,
        head_cy - head_r * 0.18,
        head_r * 0.98,
        std::f64::consts::PI * 1.05,
        std::f64::consts::PI * 1.95,
    );
    ctx.fill();
    ctx.set_stroke_style_str(skin);
    ctx.set_line_width(head_r * 0.7);
    ctx.begin_path();
    ctx.move_to(cx, head_cy + head_r * 0.75);
    ctx.line_to(cx, shoulder_y + h * 0.01);
    ctx.stroke();
    ctx.restore();
}

#[allow(clippy::too_many_arguments)]
fn draw_shot_3d(
    ctx: &CanvasRenderingContext2d,
    view: &View3D,
    w: f64,
    h: f64,
    shot: &MatchEvent,
    anim_start: Option<f64>,
    anim_duration: Option<f64>,
    now: f64,
    show_labels: bool,
    team_color: &str,
    number: &str,
) {
    let rel = shot_court_3d(shot);
    let tgt = shot_target_3d(shot, rel);
    let hoop = hoop_for_shot(shot);
    let arc = shot_arc(shot, rel, tgt);
    let h0 = arc.p0.y;
    let dur = match anim_duration {
        Some(d) if d > 0.0 => d,
        _ => 800.0,
    };
    let elapsed = match anim_start {
        Some(st) => now - st,
        None => dur + 5000.0,
    };
    let p = clamp(elapsed / dur, 0.0, 1.0);
    let q = clamp((elapsed - dur) / (dur * 0.38), 0.0, 1.0);
    let color = if shot.is_made() { "#4cc38a" } else { "#f0766c" };
    let release_p = 0.28;
    let flight_p = clamp((p - release_p) / (1.0 - release_p), 0.0, 1.0);
    let jump_phase = clamp((p - 0.1) / 0.8, 0.0, 1.0);
    let jump = 0.38 * (std::f64::consts::PI * jump_phase).sin();
    let crouch = if p < 0.14 {
        (std::f64::consts::PI * clamp(p / 0.14, 0.0, 1.0)).sin()
    } else {
        0.0
    };
    let arm_lift = clamp((p - 0.02) / 0.24, 0.0, 1.0);
    draw_player(
        ctx,
        view,
        rel,
        team_color,
        &PlayerOpts {
            jump,
            crouch,
            arm_lift,
            number,
            alpha: 1.0,
        },
    );
    let mut full: Vec<Vec3> = Vec::with_capacity(41);
    for i in 0..=40 {
        full.push(arc.at(i as f64 / 40.0));
    }
    stroke_3d(ctx, view, &full, color, 1.6, false, Some(&[5.0, 5.0]), 0.4);
    if flight_p > 0.0 {
        let steps = ((40.0 * flight_p).round() as usize).max(2);
        let mut trail: Vec<Vec3> = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            trail.push(arc.at((i as f64 / steps as f64) * flight_p));
        }
        ctx.save();
        ctx.set_shadow_color(color);
        ctx.set_shadow_blur(12.0);
        stroke_3d(ctx, view, &trail, color, 3.4, false, None, 0.95);
        ctx.restore();
    }
    stroke_3d(
        ctx,
        view,
        &[
            Vec3::new(hoop.0, 0.02, hoop.1),
            Vec3::new(hoop.0, HOOP_Y, hoop.1),
        ],
        "rgba(255,255,255,0.45)",
        1.2,
        false,
        Some(&[4.0, 4.0]),
        1.0,
    );
    let rp = view.project(arc.p0);
    if let Some(rp) = rp {
        ctx.save();
        ctx.begin_path();
        let _ = ctx.arc(rp.x, rp.y, 4.0, 0.0, std::f64::consts::PI * 2.0);
        ctx.set_fill_style_str("#ffffff");
        ctx.fill();
        ctx.set_line_width(2.0);
        ctx.set_stroke_style_str(color);
        ctx.stroke();
        ctx.restore();
    }
    let apex_s = arc.apex_s();
    let apex = arc.at(apex_s);
    let ap = view.project(apex);
    if let Some(ap) = ap {
        ctx.save();
        ctx.begin_path();
        let _ = ctx.arc(ap.x, ap.y, 3.2, 0.0, std::f64::consts::PI * 2.0);
        ctx.set_fill_style_str(color);
        ctx.fill();
        ctx.restore();
    }
    let cur = if p < release_p {
        Vec3::new(rel.0, h0 - (1.0 - arm_lift) * 0.55, rel.1)
    } else {
        arc.at(flight_p)
    };
    let ground = view.project(Vec3::new(cur.x, 0.02, cur.z));
    let bp = view.project(cur);
    let ball_r = bp.map(|b| clamp(0.12 * b.s, 5.0, 15.0)).unwrap_or(8.0);
    if ground.is_some() && p < 1.0 {
        let shrink = 1.0 - 0.3 * (cur.y / 5.0).min(1.0);
        let alpha = 0.4 * (1.0 - 0.35 * (cur.y / 5.0).min(1.0));
        let fill = format!("rgba(15, 23, 42, {})", alpha);
        floor_disc(ctx, view, cur.x, cur.z, 0.2 * shrink, Some(&fill), None, 1.5);
    }
    if let Some(bp) = bp {
        if p < 1.0 || q < 1.0 {
            let mut draw_p = bp;
            let mut alpha = 1.0;
            let mut r = ball_r;
            if p >= 1.0 {
                if shot.is_made() {
                    if let Some(drop) = view.project(Vec3::new(hoop.0, HOOP_Y - q * 0.55, hoop.1)) {
                        draw_p = drop;
                    }
                    r = ball_r * (1.0 - 0.45 * q);
                    alpha = 1.0 - 0.8 * q;
                } else {
                    let dx = arc.p1.x - arc.p0.x;
                    let dz = arc.p1.z - arc.p0.z;
                    let len = (dx * dx + dz * dz).sqrt();
                    let len = if len == 0.0 { 1.0 } else { len };
                    let air = shot.miss_type.as_deref() == Some("airball");
                    let by = if air {
                        HOOP_Y - q * 1.1
                    } else {
                        HOOP_Y + (std::f64::consts::PI * q).sin() * 0.32
                    };
                    if let Some(bounce) = view.project(Vec3::new(
                        arc.p1.x + (dx / len) * 0.55 * q,
                        by,
                        arc.p1.z + (dz / len) * 0.55 * q,
                    )) {
                        draw_p = bounce;
                    }
                    alpha = 1.0 - 0.6 * q;
                }
            }
            draw_ball_3d(ctx, draw_p, r, alpha);
        }
    }
    if let Some(rim_p) = view.project(Vec3::new(hoop.0, HOOP_Y + 0.9, hoop.1)) {
        if p >= 1.0 && q < 1.0 {
            ctx.save();
            ctx.set_global_alpha(1.0 - q);
            ctx.set_font(&format!(
                "800 {}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif",
                (w / 28.0).clamp(18.0, 26.0)
            ));
            ctx.set_text_align("center");
            ctx.set_text_baseline("middle");
            let text = if shot.is_made() {
                format!("+{}", shot.points())
            } else {
                "Fallo".to_string()
            };
            let mut tx = rim_p.x;
            if let Some(ap) = ap {
                if ((ap.x - rim_p.x).powi(2) + (ap.y - rim_p.y).powi(2)).sqrt() < 52.0 {
                    tx = if rim_p.x + 52.0 < w - 36.0 {
                        rim_p.x + 52.0
                    } else {
                        rim_p.x - 52.0
                    };
                }
            }
            let ty = rim_p.y - q * 22.0;
            ctx.set_line_width(4.0);
            ctx.set_stroke_style_str("rgba(8, 14, 22, 0.9)");
            let _ = ctx.stroke_text(&text, tx, ty);
            ctx.set_fill_style_str(color);
            let _ = ctx.fill_text(&text, tx, ty);
            ctx.restore();
        }
    }
    if show_labels {
        let lh = clamp(w / 62.0, 9.0, 10.5) + 12.0;
        let rel_x = rp.map(|p| p.x).unwrap_or(0.0);
        let rel_y = rp
            .map(|p| if p.y < lh + 16.0 { p.y + lh } else { p.y - lh })
            .unwrap_or(0.0);
        let mut apex_x: f64 = 0.0;
        let mut apex_y: f64 = 0.0;
        if let Some(ap) = ap {
            apex_x = ap.x;
            apex_y = ap.y - lh;
            if apex_y < 48.0 && ap.x < w * 0.66 {
                apex_x = ap.x + 46.0;
                apex_y = ap.y + 2.0;
            }
            if rp.is_some() && ((apex_x - rel_x).powi(2) + (apex_y - rel_y).powi(2)).sqrt() < 78.0 {
                apex_x = ap.x + if ap.x >= rel_x { 64.0 } else { -64.0 };
                apex_y = ap.y - lh * 0.1;
            }
        }
        if rp.is_some() {
            pill_label(ctx, w, h, rel_x, rel_y, &format!("Salida {} m", fmt_f(h0, 2)), None, None, None);
        }
        if ap.is_some() {
            pill_label(ctx, w, h, apex_x, apex_y, &format!("Apex {} m", fmt_f(apex.y, 2)), None, None, None);
        }
        if let Some(rim_label) = view.project(Vec3::new(hoop.0, HOOP_Y, hoop.1)) {
            let below = rim_label.y + lh + 8.0 < h - 44.0;
            let mut rx = rim_label.x;
            let ry = if below {
                rim_label.y + lh + 8.0
            } else {
                rim_label.y - lh - 8.0
            };
            let hits = |x: f64| -> bool {
                (rp.is_some() && ((x - rel_x).powi(2) + (ry - rel_y).powi(2)).sqrt() < 62.0)
                    || (ap.is_some() && ((x - apex_x).powi(2) + (ry - apex_y).powi(2)).sqrt() < 62.0)
            };
            if hits(rx) {
                let right = if rim_label.x + 64.0 < w - 44.0 {
                    rim_label.x + 64.0
                } else {
                    rim_label.x - 64.0
                };
                let left = if rim_label.x - 64.0 > 44.0 {
                    rim_label.x - 64.0
                } else {
                    rim_label.x + 64.0
                };
                rx = if hits(right) { left } else { right };
            }
            pill_label(
                ctx,
                w,
                h,
                rx,
                ry,
                &format!("{}°, 3,05 m", fmt_f(shot.parabola().entry_angle_deg, 0)),
                None,
                None,
                None,
            );
        }
    }
}

fn resize_canvas(canvas: &HtmlCanvasElement) -> Option<(CanvasRenderingContext2d, f64, f64)> {
    let rect = canvas.get_bounding_client_rect();
    let w = rect.width().max(1.0).round();
    let h = rect.height().max(1.0).round();
    let dpr = win().device_pixel_ratio().min(2.0).max(1.0);
    let cw = (w * dpr).round() as u32;
    let ch = (h * dpr).round() as u32;
    if canvas.width() != cw || canvas.height() != ch {
        canvas.set_width(cw);
        canvas.set_height(ch);
    }
    let ctx = ctx2d(canvas)?;
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, w, h);
    Some((ctx, w, h))
}

#[component]
pub fn Court3D(s: AppState) -> impl IntoView {
    let canvas_ref = NodeRef::<html::Canvas>::new();
    let focus0 = s.focus.get_untracked();
    let presets0 = presets_for(&focus0);
    let cam = RwSignal::new(presets0[0].cam);
    let preset = RwSignal::new(presets0[0].id.to_string());
    let drag = RwSignal::new(None::<(f64, f64)>);
    let last_focus = RwSignal::new(focus0);
    let seen = RwSignal::new(HashMap::<String, f64>::new());
    let alive = Arc::new(AtomicBool::new(true));
    let alive_cleanup = alive.clone();
    on_cleanup(move || alive_cleanup.store(false, Ordering::Relaxed));
    let handle_slot: Rc<RefCell<Option<RafHandle>>> = Rc::new(RefCell::new(None));
    {
        let slot = handle_slot.clone();
        let alive = alive.clone();
        Effect::new(move |_| {
            let alive = alive.clone();
            let handle = RafHandle::spawn(move |now| {
                if !alive.load(Ordering::Relaxed) {
                    return;
                }
                let Some(canvas) = canvas_ref.get_untracked() else {
                    return;
                };
                let Some((ctx, w, h)) = resize_canvas(&canvas) else {
                    return;
                };
                let focus = s.focus.get_untracked();
                if last_focus.get_untracked() != focus {
                    last_focus.set(focus.clone());
                    let presets = presets_for(&focus);
                    cam.set(presets[0].cam);
                    preset.set(presets[0].id.to_string());
                }
                let cam_state = cam.get_untracked();
                let view = build_view(&cam_state, w, h, 42.0);
                draw_court(&ctx, &view, w, h);
                let Some(ds) = s.dataset.get_untracked() else {
                    return;
                };
                let events = replay_events(&ds);
                let cursor = s.cursor.get_untracked();
                let anim = s.anim.get_untracked();
                let active_shot = anim.and_then(|a| events.get(a.index as usize).filter(|e| e.is_shot()).cloned());
                let dots: Vec<MatchEvent> = if cursor >= 0 {
                    events[..((cursor as usize + 1).min(events.len()))]
                        .iter()
                        .filter(|e| e.is_shot())
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                let visible: Vec<&MatchEvent> = if focus == "all" {
                    dots.iter().collect()
                } else {
                    let side = if focus == "away" { Side::Away } else { Side::Home };
                    dots.iter().filter(|e| e.team == Some(side)).collect()
                };
                if dots.is_empty() {
                    seen.update(|m| m.clear());
                } else {
                    seen.update(|m| {
                        for d in &dots {
                            m.entry(d.id.clone()).or_insert(now);
                        }
                    });
                }
                let seen_map = seen.get_untracked();
                let anim_start = active_shot.as_ref().and(anim.map(|a| a.start_wall));
                let anim_duration = active_shot.as_ref().and(anim.map(|a| a.duration_ms));
                draw_dots(
                    &ctx,
                    &view,
                    &visible,
                    Some(&seen_map),
                    now,
                    active_shot.as_ref(),
                    anim_start,
                    anim_duration,
                );
                let mut pulse = 0.5;
                if active_shot.is_some() {
                    let dur = anim_duration.filter(|d| *d > 0.0).unwrap_or(800.0);
                    let elapsed = anim_start.map(|st| now - st).unwrap_or(dur + 5000.0);
                    let p = clamp(elapsed / dur, 0.0, 1.0);
                    let q = clamp((elapsed - dur) / (dur * 0.38), 0.0, 1.0);
                    pulse = if p >= 1.0 { 1.0 - q } else { 0.5 + 0.5 * (now / 180.0).sin() };
                }
                let active_color = active_shot
                    .as_ref()
                    .map(|a| if a.is_made() { "#4cc38a" } else { "#f0766c" });
                let home_color = team_color(&ds.match_data, Side::Home);
                let away_color = team_color(&ds.match_data, Side::Away);
                let home_active = active_shot.as_ref().map(|a| a.team == Some(Side::Home)).unwrap_or(false);
                let away_active = active_shot.as_ref().map(|a| a.team == Some(Side::Away)).unwrap_or(false);
                draw_hoop(
                    &ctx,
                    &view,
                    HOME_HOOP_Z,
                    if home_active { active_color } else { None },
                    pulse,
                );
                draw_hoop(
                    &ctx,
                    &view,
                    AWAY_HOOP_Z,
                    if away_active { active_color } else { None },
                    pulse,
                );
                if let Some(active) = active_shot.as_ref() {
                    let idx = player_index(&ds.match_data);
                    let number = idx
                        .get(active.player_id())
                        .map(|(p, _)| p.number.to_string())
                        .unwrap_or_default();
                    let tc = if active.team == Some(Side::Away) { &away_color } else { &home_color };
                    draw_shot_3d(
                        &ctx,
                        &view,
                        w,
                        h,
                        active,
                        anim_start,
                        anim_duration,
                        now,
                        true,
                        tc,
                        &number,
                    );
                }
            });
            *slot.borrow_mut() = Some(handle);
        });
    }

    let presets_view = move || {
        let focus = s.focus.get();
        presets_for(&focus)
            .into_iter()
            .map(|p| {
                let id = p.id.to_string();
                let label = p.label.to_string();
                let id2 = id.clone();
                let cam_p = p.cam;
                view! {
                    <button
                        type="button"
                        aria-pressed=move || if preset.get() == id { "true" } else { "false" }
                        on:click=move |_| {
                            cam.set(cam_p);
                            preset.set(id2.clone());
                        }
                    >{label}</button>
                }
            })
            .collect_view()
    };

    let reset = move |_| {
        let focus = s.focus.get_untracked();
        let presets = presets_for(&focus);
        cam.set(presets[0].cam);
        preset.set(presets[0].id.to_string());
    };

    let on_down = move |ev: PointerEvent| {
        if let Some(t) = ev.current_target() {
            if let Ok(el) = t.dyn_into::<Element>() {
                let _ = el.set_pointer_capture(ev.pointer_id());
            }
        }
        drag.set(Some((ev.client_x() as f64, ev.client_y() as f64)));
    };
    let on_move = move |ev: PointerEvent| {
        let Some((lx, ly)) = drag.get_untracked() else {
            return;
        };
        let x = ev.client_x() as f64;
        let y = ev.client_y() as f64;
        let dx = x - lx;
        let dy = y - ly;
        drag.set(Some((x, y)));
        cam.update(|c| {
            c.yaw -= dx * 0.008;
            c.pitch = clamp(c.pitch + dy * 0.006, 0.06, 1.48);
        });
        preset.set(String::new());
    };
    let on_up = move |ev: PointerEvent| {
        drag.set(None);
        if let Some(t) = ev.current_target() {
            if let Ok(el) = t.dyn_into::<Element>() {
                let _ = el.release_pointer_capture(ev.pointer_id());
            }
        }
    };
    let on_cancel = move |_| {
        drag.set(None);
    };
    let on_wheel = move |ev: WheelEvent| {
        ev.prevent_default();
        cam.update(|c| {
            c.dist = clamp(c.dist * (1.0 + ev.delta_y() * 0.0012), 5.0, 60.0);
        });
    };
    let aria_label = move || {
        let focus = s.focus.get();
        if focus == "all" {
            "Replay 3D del partido: pista completa, dos aros y parábola de cada tiro".to_string()
        } else {
            let Some(ds) = s.dataset.get() else {
                return "Replay 3D del partido".to_string();
            };
            let side = if focus == "away" { Side::Away } else { Side::Home };
            format!(
                "Replay 3D del partido: medio campo de {}, aro y parábola de cada tiro",
                team_short(&ds.match_data, side)
            )
        }
    };

    view! {
        <div class="court-stage">
            <canvas
                node_ref=canvas_ref
                class="court3d-canvas"
                aria-label=aria_label
                on:pointerdown=on_down
                on:pointermove=on_move
                on:pointerup=on_up
                on:pointercancel=on_cancel
                on:wheel=on_wheel
            ></canvas>
            <div class="cam-bar" role="group" aria-label="Cámara 3D">
                {presets_view}
                <button type="button" class="cam-reset" aria-label="Centrar cámara" title="Centrar cámara" on:click=reset>
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M3 12a9 9 0 1 0 3-6.7L3 8"></path>
                        <path d="M3 3v5h5"></path>
                    </svg>
                </button>
            </div>
            <div class="cam-hint">"Arrastra para girar, rueda para zoom"</div>
        </div>
    }
}

#[component]
pub fn Shot3DView(s: AppState, source: Shot3DSource) -> impl IntoView {
    let canvas_ref = NodeRef::<html::Canvas>::new();
    let cam = RwSignal::new(CamState {
        yaw: 1.5,
        pitch: 0.16,
        dist: 11.0,
        tx: 0.0,
        ty: 2.7,
        tz: 4.0,
    });
    let preset = RwSignal::new("lateral".to_string());
    let last_mode = RwSignal::new(DetailMode::Lateral);
    let last_shot_id = RwSignal::new(String::new());
    let drag = RwSignal::new(None::<(f64, f64)>);
    let alive = Arc::new(AtomicBool::new(true));
    let alive_cleanup = alive.clone();
    on_cleanup(move || alive_cleanup.store(false, Ordering::Relaxed));
    let handle_slot: Rc<RefCell<Option<RafHandle>>> = Rc::new(RefCell::new(None));
    {
        let slot = handle_slot.clone();
        let alive = alive.clone();
        Effect::new(move |_| {
            let alive = alive.clone();
            let handle = RafHandle::spawn(move |now| {
                if !alive.load(Ordering::Relaxed) {
                    return;
                }
                let Some(canvas) = canvas_ref.get_untracked() else {
                    return;
                };
                let Some((ctx, w, h)) = resize_canvas(&canvas) else {
                    return;
                };
                let ds_opt = s.dataset.get_untracked();
                let shot_opt = current_shot_for(&s, source);
                let (Some(ds), Some(shot)) = (ds_opt, shot_opt) else {
                    ctx.set_fill_style_str("#0b1a2b");
                    ctx.fill_rect(0.0, 0.0, w, h);
                    ctx.set_fill_style_str("rgba(240,243,246,0.7)");
                    ctx.set_font("600 12px 'Barlow', system-ui, sans-serif");
                    ctx.set_text_align("center");
                    ctx.set_text_baseline("middle");
                    let _ = ctx.fill_text("Selecciona un tiro para verlo en 3D", w / 2.0, h / 2.0);
                    return;
                };
                if last_shot_id.get_untracked() != shot.id {
                    last_shot_id.set(shot.id.clone());
                    cam.set(detail_cam(&shot, last_mode.get_untracked()));
                }
                let cam_state = cam.get_untracked();
                let view = build_view(&cam_state, w, h, 40.0);
                draw_court(&ctx, &view, w, h);
                let (anim_start, anim_duration) = match source {
                    Shot3DSource::Partido => {
                        let anim = s.anim.get_untracked();
                        let is_shot = anim
                            .and_then(|a| {
                                let events = replay_events(&ds);
                                events.get(a.index as usize).filter(|e| e.is_shot()).map(|_| ())
                            })
                            .is_some();
                        if is_shot {
                            (anim.map(|a| a.start_wall), anim.map(|a| a.duration_ms))
                        } else {
                            (None, None)
                        }
                    }
                    Shot3DSource::Map => (None, None),
                };
                let dur = anim_duration.filter(|d| *d > 0.0).unwrap_or(800.0);
                let elapsed = anim_start.map(|st| now - st).unwrap_or(dur + 5000.0);
                let p = clamp(elapsed / dur, 0.0, 1.0);
                let q = clamp((elapsed - dur) / (dur * 0.38), 0.0, 1.0);
                let pulse = if p >= 1.0 { 1.0 - q } else { 0.5 + 0.5 * (now / 180.0).sin() };
                let color = if shot.is_made() { "#4cc38a" } else { "#f0766c" };
                let home_color = team_color(&ds.match_data, Side::Home);
                let away_color = team_color(&ds.match_data, Side::Away);
                let shot_side = shot.team.unwrap_or(Side::Home);
                draw_hoop(
                    &ctx,
                    &view,
                    HOME_HOOP_Z,
                    if shot_side == Side::Home { Some(color) } else { None },
                    pulse,
                );
                draw_hoop(
                    &ctx,
                    &view,
                    AWAY_HOOP_Z,
                    if shot_side == Side::Away { Some(color) } else { None },
                    pulse,
                );
                let idx = player_index(&ds.match_data);
                let number = idx
                    .get(shot.player_id())
                    .map(|(p, _)| p.number.to_string())
                    .unwrap_or_default();
                let tc = if shot_side == Side::Away { &away_color } else { &home_color };
                draw_shot_3d(
                    &ctx,
                    &view,
                    w,
                    h,
                    &shot,
                    anim_start,
                    anim_duration,
                    now,
                    true,
                    tc,
                    &number,
                );
            });
            *slot.borrow_mut() = Some(handle);
        });
    }

    let mode_buttons = [DetailMode::Lateral, DetailMode::Aro, DetailMode::Tv]
        .into_iter()
        .map(|m| {
            let id = m.id().to_string();
            let label = m.label().to_string();
            view! {
                <button
                    type="button"
                    aria-pressed=move || if preset.get() == id { "true" } else { "false" }
                    on:click=move |_| {
                        if let Some(sh) = current_shot_for(&s, source) {
                            cam.set(detail_cam(&sh, m));
                            last_mode.set(m);
                            preset.set(m.id().to_string());
                        }
                    }
                >{label}</button>
            }
        })
        .collect_view();

    let reset = move |_| {
        let mode = last_mode.get_untracked();
        if let Some(sh) = current_shot_for(&s, source) {
            cam.set(detail_cam(&sh, mode));
            preset.set(mode.id().to_string());
        }
    };

    let on_down = move |ev: PointerEvent| {
        if let Some(t) = ev.current_target() {
            if let Ok(el) = t.dyn_into::<Element>() {
                let _ = el.set_pointer_capture(ev.pointer_id());
            }
        }
        drag.set(Some((ev.client_x() as f64, ev.client_y() as f64)));
    };
    let on_move = move |ev: PointerEvent| {
        let Some((lx, ly)) = drag.get_untracked() else {
            return;
        };
        let x = ev.client_x() as f64;
        let y = ev.client_y() as f64;
        let dx = x - lx;
        let dy = y - ly;
        drag.set(Some((x, y)));
        cam.update(|c| {
            c.yaw -= dx * 0.008;
            c.pitch = clamp(c.pitch + dy * 0.006, 0.06, 1.48);
        });
        preset.set(String::new());
    };
    let on_up = move |ev: PointerEvent| {
        drag.set(None);
        if let Some(t) = ev.current_target() {
            if let Ok(el) = t.dyn_into::<Element>() {
                let _ = el.release_pointer_capture(ev.pointer_id());
            }
        }
    };
    let on_cancel = move |_| {
        drag.set(None);
    };
    let on_wheel = move |ev: WheelEvent| {
        ev.prevent_default();
        cam.update(|c| {
            c.dist = clamp(c.dist * (1.0 + ev.delta_y() * 0.0012), 5.0, 60.0);
        });
    };

    view! {
        <div class="shot3d">
            <canvas
                node_ref=canvas_ref
                class="shot3d-canvas"
                aria-label="Vista 3D de la parábola del tiro"
                on:pointerdown=on_down
                on:pointermove=on_move
                on:pointerup=on_up
                on:pointercancel=on_cancel
                on:wheel=on_wheel
            ></canvas>
            <div class="cam-bar compact" role="group" aria-label="Cámara 3D del tiro">
                {mode_buttons}
                <button type="button" class="cam-reset" aria-label="Centrar cámara" title="Centrar cámara" on:click=reset>
                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <path d="M3 12a9 9 0 1 0 3-6.7L3 8"></path>
                        <path d="M3 3v5h5"></path>
                    </svg>
                </button>
            </div>
        </div>
    }
}
