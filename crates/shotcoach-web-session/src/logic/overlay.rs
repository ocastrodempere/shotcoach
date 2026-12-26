use super::session::{format_duration, tally_shots, SessionTally, ShotEvent};

pub fn tally_at(events: &[ShotEvent], elapsed_ms: f64) -> SessionTally {
    let filtered: Vec<ShotEvent> = events
        .iter()
        .filter(|e| e.elapsed_ms <= elapsed_ms)
        .cloned()
        .collect();
    tally_shots(&filtered)
}

pub trait VideoHudContext {
    fn set_fill_style(&mut self, style: &str);
    fn set_font(&mut self, font: &str);
    fn set_text_align(&mut self, align: &str);
    fn set_text_baseline(&mut self, baseline: &str);
    fn fill_rect(&mut self, x: f64, y: f64, w: f64, h: f64);
    fn round_rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64);
    fn begin_path(&mut self);
    fn arc(&mut self, x: f64, y: f64, radius: f64, start: f64, end: f64);
    fn fill(&mut self);
    fn fill_text(&mut self, text: &str, x: f64, y: f64);
    fn measure_text_width(&mut self, text: &str) -> f64;
}

pub fn draw_video_hud(
    ctx: &mut dyn VideoHudContext,
    width: f64,
    height: f64,
    elapsed_ms: f64,
    events: &[ShotEvent],
) {
    let tally = tally_at(events, elapsed_ms);
    let pad = 8.0f64.max(width * 0.02);
    let bar_h = 34.0f64.max(height * 0.09);
    let bar_w = width - pad * 2.0;
    let cy = pad + bar_h / 2.0;

    ctx.set_fill_style("rgba(5,8,15,0.72)");
    ctx.begin_path();
    ctx.round_rect(pad, pad, bar_w, bar_h, bar_h * 0.25);
    ctx.fill();

    ctx.set_fill_style("#f04438");
    ctx.begin_path();
    ctx.arc(pad + bar_h * 0.45, cy, bar_h * 0.09, 0.0, std::f64::consts::PI * 2.0);
    ctx.fill();
    ctx.set_text_baseline("middle");
    ctx.set_text_align("left");
    ctx.set_font(&format!(
        "600 {}px system-ui, sans-serif",
        (bar_h * 0.36).round()
    ));
    ctx.set_fill_style("#ffffff");
    ctx.fill_text(&format!("REC {}", format_duration(elapsed_ms)), pad + bar_h * 0.75, cy + 1.0);

    let score_text = format!("{} / {}", tally.shots, tally.makes);
    let pct_text = format!("{}%", tally.percentage);
    let label_text = "Tirs · Encistellats";
    let score_font = format!("800 {}px system-ui, sans-serif", (bar_h * 0.55).round());
    let small_font = format!("600 {}px system-ui, sans-serif", (bar_h * 0.3).round());
    let gap = bar_h * 0.35;
    ctx.set_font(&small_font);
    let pct_w = ctx.measure_text_width(&pct_text);
    ctx.set_font(&score_font);
    let score_w = ctx.measure_text_width(&score_text);
    let right = width - pad - bar_h * 0.35;

    ctx.set_text_align("right");
    ctx.set_fill_style("#99c3eb");
    ctx.fill_text(&pct_text, right, cy + 1.0);
    ctx.set_font(&score_font);
    ctx.set_fill_style("#ffffff");
    ctx.fill_text(&score_text, right - pct_w - gap, cy + 1.0);
    ctx.set_font(&small_font);
    ctx.set_fill_style("rgba(255,255,255,0.75)");
    ctx.fill_text(&label_text, right - pct_w - gap - score_w - gap, cy + 1.0);
}
