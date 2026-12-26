use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlVideoElement};

use crate::logic::guidance::RgbaFrame;
use crate::logic::overlay::VideoHudContext;
use crate::logic::trail::TrailCanvas;

pub fn context_2d(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok())
}

pub fn ensure_size(canvas: &HtmlCanvasElement, width: u32, height: u32) {
    if canvas.width() != width {
        canvas.set_width(width);
    }
    if canvas.height() != height {
        canvas.set_height(height);
    }
}

pub fn draw_video_region(
    video: &HtmlVideoElement,
    canvas: &HtmlCanvasElement,
    ctx: &CanvasRenderingContext2d,
    src_x: f64,
    src_w: f64,
    dst_w: u32,
    dst_h: u32,
) -> Option<RgbaFrame> {
    ensure_size(canvas, dst_w, dst_h);
    ctx.draw_image_with_html_video_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
        video,
        src_x,
        0.0,
        src_w,
        video.video_height() as f64,
        0.0,
        0.0,
        dst_w as f64,
        dst_h as f64,
    )
    .ok()?;
    let image = ctx
        .get_image_data(0.0, 0.0, dst_w as f64, dst_h as f64)
        .ok()?;
    let data = image.data().to_vec();
    Some(RgbaFrame {
        width: dst_w as usize,
        height: dst_h as usize,
        data,
    })
}

pub fn draw_video_full(
    video: &HtmlVideoElement,
    canvas: &HtmlCanvasElement,
    ctx: &CanvasRenderingContext2d,
    dst_w: u32,
    dst_h: u32,
) -> Option<RgbaFrame> {
    ensure_size(canvas, dst_w, dst_h);
    ctx.draw_image_with_html_video_element_and_dw_and_dh(
        video,
        0.0,
        0.0,
        dst_w as f64,
        dst_h as f64,
    )
    .ok()?;
    let image = ctx
        .get_image_data(0.0, 0.0, dst_w as f64, dst_h as f64)
        .ok()?;
    let data = image.data().to_vec();
    Some(RgbaFrame {
        width: dst_w as usize,
        height: dst_h as usize,
        data,
    })
}

pub struct Ctx2d(pub CanvasRenderingContext2d);

impl TrailCanvas for Ctx2d {
    fn set_stroke_style(&mut self, style: &str) {
        self.0.set_stroke_style_str(style);
    }
    fn set_line_width(&mut self, width: f64) {
        self.0.set_line_width(width);
    }
    fn set_line_cap(&mut self, cap: &str) {
        self.0.set_line_cap(cap);
    }
    fn set_line_join(&mut self, join: &str) {
        self.0.set_line_join(join);
    }
    fn begin_path(&mut self) {
        self.0.begin_path();
    }
    fn move_to(&mut self, x: f64, y: f64) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f64, y: f64) {
        self.0.line_to(x, y);
    }
    fn stroke(&mut self) {
        self.0.stroke();
    }
}

impl VideoHudContext for Ctx2d {
    fn set_fill_style(&mut self, style: &str) {
        self.0.set_fill_style_str(style);
    }
    fn set_font(&mut self, font: &str) {
        self.0.set_font(font);
    }
    fn set_text_align(&mut self, align: &str) {
        self.0.set_text_align(align);
    }
    fn set_text_baseline(&mut self, baseline: &str) {
        self.0.set_text_baseline(baseline);
    }
    fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.0.fill_rect(x, y, w, h);
    }
    fn round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let _ = self.0.round_rect_with_f64(x, y, w, h, r);
    }
    fn begin_path(&mut self) {
        self.0.begin_path();
    }
    fn arc(&mut self, x: f64, y: f64, radius: f64, start: f64, end: f64) {
        let _ = self.0.arc(x, y, radius, start, end);
    }
    fn fill(&mut self) {
        self.0.fill();
    }
    fn fill_text(&mut self, text: &str, x: f64, y: f64) {
        let _ = self.0.fill_text(text, x, y);
    }
    fn measure_text_width(&mut self, text: &str) -> f64 {
        self.0.measure_text(text).map(|m| m.width()).unwrap_or(0.0)
    }
}
