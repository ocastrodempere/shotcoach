use std::cell::RefCell;
use std::collections::HashMap;

use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement};

use super::canvas::context_2d;
use crate::logic::shotmap::{
    shooting_zones, zone_fill_color, zone_id_at_court_display, MappedShot, ShootingZoneId,
    ZoneStats, MITJA_BASELINE_V, MITJA_HALFCOURT_V, MITJA_SIDELINE_LEFT, MITJA_SIDELINE_RIGHT,
};

pub struct ShotMapRenderInput<'a> {
    pub shots: &'a [MappedShot],
    pub stats: &'a HashMap<ShootingZoneId, ZoneStats>,
    pub highlight_zone: Option<ShootingZoneId>,
    pub active_shot_id: Option<&'a str>,
    pub calibration_text: &'a str,
    pub subtitle: Option<&'a str>,
    pub export: bool,
}

const FONT_STACK: &str = "Montserrat, Arial, Helvetica, sans-serif";

struct MaskCanvas {
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    width: u32,
    height: u32,
}

thread_local! {
    static MASK_CACHE: RefCell<Option<MaskCanvas>> = RefCell::new(None);
}

fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let value = hex.trim_start_matches('#');
    let parse = |range: std::ops::Range<usize>| {
        u8::from_str_radix(value.get(range).unwrap_or("00"), 16).unwrap_or(0)
    };
    (parse(0..2), parse(2..4), parse(4..6))
}

fn draw_zone_overlay(
    ctx: &CanvasRenderingContext2d,
    width: f64,
    height: f64,
    stats: &HashMap<ShootingZoneId, ZoneStats>,
) {
    let mask_w = 180u32;
    let mask_h = 135u32;
    MASK_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.is_none() {
            let Some(canvas) = super::dom::document()
                .create_element("canvas")
                .ok()
                .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
            else {
                return;
            };
            let Some(mask_ctx) = context_2d(&canvas) else {
                return;
            };
            *cache = Some(MaskCanvas {
                canvas,
                ctx: mask_ctx,
                width: 0,
                height: 0,
            });
        }
        let mask = cache.as_mut().unwrap();
        if mask.width != mask_w || mask.height != mask_h {
            mask.canvas.set_width(mask_w);
            mask.canvas.set_height(mask_h);
            mask.width = mask_w;
            mask.height = mask_h;
        }
        let mut data = vec![0u8; (mask_w * mask_h * 4) as usize];
        let mut rgb_by_zone: HashMap<ShootingZoneId, (u8, u8, u8)> = HashMap::new();
        for zone in shooting_zones() {
            if let Some(st) = stats.get(&zone.id) {
                if st.attempted > 0 {
                    if let Some(pct) = st.pct {
                        rgb_by_zone.insert(zone.id, hex_to_rgb(zone_fill_color(Some(pct))));
                    }
                }
            }
        }
        for y in 0..mask_h {
            let v = (y as f64 + 0.5) / mask_h as f64;
            for x in 0..mask_w {
                let u = (x as f64 + 0.5) / mask_w as f64;
                let idx = ((y * mask_w + x) * 4) as usize;
                if u < MITJA_SIDELINE_LEFT
                    || u > MITJA_SIDELINE_RIGHT
                    || v < MITJA_BASELINE_V
                    || v > MITJA_HALFCOURT_V
                {
                    continue;
                }
                if let Some(rgb) = rgb_by_zone.get(&zone_id_at_court_display(u, v)) {
                    data[idx] = rgb.0;
                    data[idx + 1] = rgb.1;
                    data[idx + 2] = rgb.2;
                    data[idx + 3] = 165;
                }
            }
        }
        let Ok(image) = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
            wasm_bindgen::Clamped(&data[..]),
            mask_w,
            mask_h,
        ) else {
            return;
        };
        let _ = mask.ctx.put_image_data(&image, 0.0, 0.0);
        ctx.set_image_smoothing_enabled(true);
        let _ = ctx.draw_image_with_html_canvas_element_and_dw_and_dh(
            &mask.canvas,
            0.0,
            0.0,
            width,
            height,
        );
    });
}

fn rounded_rect(ctx: &CanvasRenderingContext2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let radius = r.min(w / 2.0).min(h / 2.0);
    ctx.begin_path();
    ctx.move_to(x + radius, y);
    ctx.line_to(x + w - radius, y);
    let _ = ctx.quadratic_curve_to(x + w, y, x + w, y + radius);
    ctx.line_to(x + w, y + h - radius);
    let _ = ctx.quadratic_curve_to(x + w, y + h, x + w - radius, y + h);
    ctx.line_to(x + radius, y + h);
    let _ = ctx.quadratic_curve_to(x, y + h, x, y + h - radius);
    ctx.line_to(x, y + radius);
    let _ = ctx.quadratic_curve_to(x, y, x + radius, y);
    ctx.close_path();
}

fn draw_centered_text(ctx: &CanvasRenderingContext2d, text: &str, x: f64, y: f64) {
    ctx.set_text_align("center");
    ctx.set_text_baseline("middle");
    let _ = ctx.fill_text(text, x, y);
}

pub fn draw_shot_map(
    ctx: &CanvasRenderingContext2d,
    width: f64,
    height: f64,
    image: Option<&HtmlImageElement>,
    input: &ShotMapRenderInput,
) {
    ctx.save();
    ctx.clear_rect(0.0, 0.0, width, height);
    let mut drew_image = false;
    if let Some(img) = image {
        if img.complete() && img.natural_width() > 0 {
            let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, width, height);
            drew_image = true;
        }
    }
    if !drew_image {
        ctx.set_fill_style_str("#e8edf3");
        ctx.fill_rect(0.0, 0.0, width, height);
    }

    draw_zone_overlay(ctx, width, height, input.stats);

    let dot_radius = 4.0f64.max(width * 0.0115);
    for shot in input.shots {
        let dimmed = input.highlight_zone.is_some() && Some(shot.zone_id) != input.highlight_zone;
        let active = input.active_shot_id == Some(shot.event.id.as_str());
        ctx.set_global_alpha(if dimmed { 0.28 } else { 0.96 });
        ctx.begin_path();
        let _ = ctx.arc(
            shot.u * width,
            shot.v * height,
            if active { dot_radius * 1.3 } else { dot_radius },
            0.0,
            std::f64::consts::PI * 2.0,
        );
        ctx.set_fill_style_str(if shot.outcome == crate::logic::session::ShotOutcome::Made {
            "#16a34a"
        } else {
            "#dc2626"
        });
        ctx.fill();
        ctx.set_line_width(1.5f64.max(width * 0.0025));
        ctx.set_stroke_style_str(if active { "#99c3eb" } else { "#ffffff" });
        ctx.stroke();
        if active {
            ctx.begin_path();
            let _ = ctx.arc(
                shot.u * width,
                shot.v * height,
                dot_radius * 1.9,
                0.0,
                std::f64::consts::PI * 2.0,
            );
            ctx.set_line_width(2.0f64.max(width * 0.004));
            ctx.set_stroke_style_str("#99c3eb");
            ctx.stroke();
        }
    }
    ctx.set_global_alpha(1.0);

    let main_size = 11.0f64.max((width * 0.032).round());
    let sub_size = 8.0f64.max((width * 0.019).round());
    for zone in shooting_zones() {
        let Some(st) = input.stats.get(&zone.id) else {
            continue;
        };
        if st.attempted == 0 {
            continue;
        }
        let Some(pct) = st.pct else {
            continue;
        };
        let cx = zone.label_pos.u * width;
        let cy = zone.label_pos.v * height;
        let pct_text = format!("{}%", pct.round());
        let sub_text = format!("{}/{}", st.made, st.attempted);
        ctx.set_font(&format!("800 {}px {}", main_size, FONT_STACK));
        let pct_width = ctx.measure_text(&pct_text).map(|m| m.width()).unwrap_or(0.0);
        ctx.set_font(&format!("600 {}px {}", sub_size, FONT_STACK));
        let sub_width = ctx.measure_text(&sub_text).map(|m| m.width()).unwrap_or(0.0);
        let padding_x = 5.0f64.max(main_size * 0.38);
        let padding_y = 3.0f64.max(main_size * 0.22);
        let line_gap = 1.0f64.max(main_size * 0.08);
        let box_w = pct_width.max(sub_width) + padding_x * 2.0;
        let box_h = main_size + sub_size + line_gap + padding_y * 2.0;
        let highlighted = input.highlight_zone == Some(zone.id);
        ctx.set_fill_style_str("rgba(5, 8, 15, 0.62)");
        rounded_rect(ctx, cx - box_w / 2.0, cy - box_h / 2.0, box_w, box_h, box_h * 0.28);
        ctx.fill();
        if highlighted {
            ctx.set_line_width(2.0f64.max(width * 0.0035));
            ctx.set_stroke_style_str("#99c3eb");
            rounded_rect(ctx, cx - box_w / 2.0, cy - box_h / 2.0, box_w, box_h, box_h * 0.28);
            ctx.stroke();
        }
        ctx.set_fill_style_str("#ffffff");
        ctx.set_font(&format!("800 {}px {}", main_size, FONT_STACK));
        draw_centered_text(
            ctx,
            &pct_text,
            cx,
            cy - box_h / 2.0 + padding_y + main_size / 2.0,
        );
        ctx.set_fill_style_str("rgba(255, 255, 255, 0.86)");
        ctx.set_font(&format!("600 {}px {}", sub_size, FONT_STACK));
        draw_centered_text(
            ctx,
            &sub_text,
            cx,
            cy - box_h / 2.0 + padding_y + main_size + line_gap + sub_size / 2.0,
        );
    }

    if input.export {
        draw_export_chrome(ctx, width, height, input);
    }
    ctx.restore();
}

fn draw_export_chrome(
    ctx: &CanvasRenderingContext2d,
    width: f64,
    height: f64,
    input: &ShotMapRenderInput,
) {
    let mut made = 0usize;
    let mut attempted = 0usize;
    for st in input.stats.values() {
        made += st.made;
        attempted += st.attempted;
    }
    let pct = if attempted > 0 {
        ((made as f64 / attempted as f64) * 100.0).round() as i64
    } else {
        0
    };

    let header_h = height * 0.106;
    ctx.set_fill_style_str("rgba(5, 8, 15, 0.86)");
    ctx.fill_rect(0.0, 0.0, width, header_h);
    let margin_x = width * 0.035;

    ctx.set_text_align("left");
    ctx.set_text_baseline("middle");
    ctx.set_fill_style_str("#ffffff");
    ctx.set_font(&format!("800 {}px {}", (width * 0.041).round(), FONT_STACK));
    let _ = ctx.fill_text("Mapa de tirs", margin_x, header_h * 0.42);
    ctx.set_fill_style_str("rgba(255, 255, 255, 0.72)");
    ctx.set_font(&format!("500 {}px {}", (width * 0.018).round(), FONT_STACK));
    let subtitle = match input.subtitle {
        Some(s) => format!("ShotCoach · {}", s),
        None => "ShotCoach".to_string(),
    };
    let _ = ctx.fill_text(&subtitle, margin_x, header_h * 0.78);

    ctx.set_text_align("right");
    ctx.set_fill_style_str("#ffffff");
    ctx.set_font(&format!("800 {}px {}", (width * 0.038).round(), FONT_STACK));
    let _ = ctx.fill_text(&format!("{}/{} · {}%", made, attempted, pct), width - margin_x, header_h * 0.42);
    ctx.set_fill_style_str("rgba(255, 255, 255, 0.72)");
    ctx.set_font(&format!("500 {}px {}", (width * 0.017).round(), FONT_STACK));
    let _ = ctx.fill_text("Encistellats / tirs", width - margin_x, header_h * 0.78);

    let footer_y = height * 0.928;
    let footer_h = height - footer_y;
    ctx.set_fill_style_str("rgba(5, 8, 15, 0.86)");
    ctx.fill_rect(0.0, footer_y, width, footer_h);
    let center_y = footer_y + footer_h * 0.5;
    let legend_size = (width * 0.019).round();
    let dot_r = footer_h * 0.11;
    let mut x = margin_x + dot_r;
    ctx.set_text_align("left");
    ctx.set_font(&format!("600 {}px {}", legend_size, FONT_STACK));
    ctx.set_fill_style_str("#16a34a");
    ctx.begin_path();
    let _ = ctx.arc(x, center_y, dot_r, 0.0, std::f64::consts::PI * 2.0);
    ctx.fill();
    ctx.set_fill_style_str("#ffffff");
    let _ = ctx.fill_text("Encistellat", x + dot_r * 1.7, center_y);
    let w1 = ctx.measure_text("Encistellat").map(|m| m.width()).unwrap_or(0.0);
    x += dot_r * 1.7 + w1 + dot_r * 2.4;
    ctx.begin_path();
    let _ = ctx.arc(x, center_y, dot_r, 0.0, std::f64::consts::PI * 2.0);
    ctx.set_fill_style_str("#dc2626");
    ctx.fill();
    ctx.set_fill_style_str("#ffffff");
    let _ = ctx.fill_text("Fallat", x + dot_r * 1.7, center_y);

    ctx.set_text_align("right");
    ctx.set_fill_style_str("rgba(255, 255, 255, 0.72)");
    ctx.set_font(&format!("500 {}px {}", (width * 0.017).round(), FONT_STACK));
    let _ = ctx.fill_text(input.calibration_text, width - margin_x, center_y);
}
