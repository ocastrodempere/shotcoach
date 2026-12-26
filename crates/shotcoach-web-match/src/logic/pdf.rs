//! Dependency-free PDF writer and match report builder, ported from
//! `src/match/pdf.ts` (same layout, palette, embedded Barlow fonts and logo).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use super::analytics::*;
use super::court::*;
use super::export::{compute_player_stats, PlayerStats};
use super::pdf_assets::*;

type Rgb = [f64; 3];

const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    [r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0]
}

const PAPER: Rgb = rgb(0xf1, 0xee, 0xe5);
const PAPER2: Rgb = rgb(0xe6, 0xe2, 0xd5);
const SURFACE: Rgb = rgb(0xfb, 0xfa, 0xf6);
const INK: Rgb = rgb(0x14, 0x19, 0x1f);
const INK2: Rgb = rgb(0x3b, 0x44, 0x4e);
const INK3: Rgb = rgb(0x5c, 0x66, 0x72);
const RULE: Rgb = rgb(0xcf, 0xc9, 0xb9);
const RULE2: Rgb = rgb(0xa9, 0xa2, 0x8f);
const BRAND: Rgb = rgb(0x00, 0x54, 0xa6);
const BRAND_INK: Rgb = rgb(0x00, 0x42, 0x7f);
const HOME: Rgb = rgb(0x00, 0x54, 0xa6);
const AWAY: Rgb = rgb(0x3f, 0x4a, 0x56);
const MADE: Rgb = rgb(0x1b, 0x7a, 0x44);
const MISS: Rgb = rgb(0xb3, 0x26, 0x1e);
const GOLD: Rgb = rgb(0x8a, 0x5a, 0x00);
const ARENA: Rgb = rgb(0x0b, 0x1a, 0x2b);
const ARENA_INK: Rgb = rgb(0xf0, 0xf3, 0xf6);
const ARENA2_INK: Rgb = rgb(0xb9, 0xc6, 0xd4);
const TEAM_HOME_ARENA: Rgb = rgb(0x5f, 0xa3, 0xe0);
const TEAM_AWAY_ARENA: Rgb = rgb(0xc3, 0xcc, 0xd6);
const WHITE: Rgb = [1.0, 1.0, 1.0];
const RIM: Rgb = rgb(0xc2, 0x41, 0x0c);

const PAGE_W: f64 = 595.28;
const PAGE_H: f64 = 841.89;
const MARGIN: f64 = 40.0;
const FOOTER_H: f64 = 28.0;
const CONTENT_TOP: f64 = 58.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Left,
    Right,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipTone {
    Made,
    Miss,
    Neutral,
    Gold,
    Brand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Font {
    Body,
    BodyMedium,
    BodySemi,
    BodyBold,
    DisplaySemi,
    Display,
    DisplayBold,
}

const FONT_ORDER: [Font; 7] = [
    Font::Body,
    Font::BodyMedium,
    Font::BodySemi,
    Font::BodyBold,
    Font::DisplaySemi,
    Font::Display,
    Font::DisplayBold,
];

impl Font {
    fn asset(self) -> &'static FontAsset {
        match self {
            Font::Body => &FONT_BODY,
            Font::BodyMedium => &FONT_BODYMEDIUM,
            Font::BodySemi => &FONT_BODYSEMI,
            Font::BodyBold => &FONT_BODYBOLD,
            Font::DisplaySemi => &FONT_DISPLAYSEMI,
            Font::Display => &FONT_DISPLAY,
            Font::DisplayBold => &FONT_DISPLAYBOLD,
        }
    }
    fn resource(self) -> &'static str {
        match self {
            Font::Body => "/F1",
            Font::BodyMedium => "/F2",
            Font::BodySemi => "/F3",
            Font::BodyBold => "/F4",
            Font::DisplaySemi => "/F5",
            Font::Display => "/F6",
            Font::DisplayBold => "/F7",
        }
    }
}

#[derive(Clone, Copy)]
struct Text {
    font: Font,
    size: f64,
    color: Rgb,
    align: Align,
    tracking: f64,
}

impl Text {
    fn new() -> Self {
        Text { font: Font::Body, size: 8.0, color: INK, align: Align::Left, tracking: 0.0 }
    }
    fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    fn size(mut self, s: f64) -> Self {
        self.size = s;
        self
    }
    fn color(mut self, c: Rgb) -> Self {
        self.color = c;
        self
    }
    fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    fn tracking(mut self, t: f64) -> Self {
        self.tracking = t;
        self
    }
}

#[derive(Clone, Copy)]
struct Para {
    font: Font,
    size: f64,
    color: Rgb,
    line_height: f64,
    tracking: f64,
}

impl Para {
    fn new() -> Self {
        Para { font: Font::BodyMedium, size: 7.2, color: INK3, line_height: 1.4, tracking: 0.0 }
    }
    fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    fn size(mut self, s: f64) -> Self {
        self.size = s;
        self
    }
    fn color(mut self, c: Rgb) -> Self {
        self.color = c;
        self
    }
    fn line_height(mut self, h: f64) -> Self {
        self.line_height = h;
        self
    }
}

fn clean(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

fn fx(v: f64, d: usize) -> String {
    format!("{:.*}", d, clean(v))
}

/// JS `Math.round` semantics for non-negative values.
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

fn hex(value: &str) -> Rgb {
    let v = value.trim_start_matches('#');
    if v.len() < 6 {
        return [0.0, 0.0, 0.0];
    }
    let parse = |s: &str| u8::from_str_radix(s, 16).unwrap_or(0) as f64 / 255.0;
    [parse(&v[0..2]), parse(&v[2..4]), parse(&v[4..6])]
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

const WINANSI_EXTRA: [(u32, u8); 27] = [
    (0x20ac, 0x80),
    (0x201a, 0x82),
    (0x0192, 0x83),
    (0x201e, 0x84),
    (0x2026, 0x85),
    (0x2020, 0x86),
    (0x2021, 0x87),
    (0x02c6, 0x88),
    (0x2030, 0x89),
    (0x0160, 0x8a),
    (0x2039, 0x8b),
    (0x0152, 0x8c),
    (0x017d, 0x8e),
    (0x2018, 0x91),
    (0x2019, 0x92),
    (0x201c, 0x93),
    (0x201d, 0x94),
    (0x2022, 0x95),
    (0x2013, 0x96),
    (0x2014, 0x97),
    (0x02dc, 0x98),
    (0x2122, 0x99),
    (0x0161, 0x9a),
    (0x203a, 0x9b),
    (0x0153, 0x9c),
    (0x017e, 0x9e),
    (0x0178, 0x9f),
];

fn win_ansi_codes(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in text.chars() {
        let code = ch as u32;
        if let Some((_, mapped)) = WINANSI_EXTRA.iter().find(|(c, _)| *c == code) {
            out.push(*mapped);
        } else if code <= 0xff {
            out.push(code as u8);
        } else {
            out.push(0x3f);
        }
    }
    out
}

fn measure_text(text: &str, size: f64, font: Font, tracking: f64) -> f64 {
    let widths = font.asset().widths;
    let codes = win_ansi_codes(text);
    let mut w = 0.0;
    for code in &codes {
        let idx = *code as i32 - 32;
        let gw = if idx >= 0 && (idx as usize) < widths.len() { widths[idx as usize] as f64 } else { 0.0 };
        w += (gw / 1000.0) * size;
    }
    if tracking != 0.0 && codes.len() > 1 {
        w += tracking * (codes.len() as f64 - 1.0);
    }
    w
}

fn fit_font_size(text: &str, max_width: f64, font: Font, start_size: f64, min_size: f64, tracking: f64) -> f64 {
    let mut size = start_size;
    while size > min_size && measure_text(text, size, font, tracking) > max_width {
        size -= 1.0;
    }
    size
}

fn chip_color(tone: ChipTone) -> Rgb {
    match tone {
        ChipTone::Made => MADE,
        ChipTone::Miss => MISS,
        ChipTone::Gold => GOLD,
        ChipTone::Brand => BRAND_INK,
        ChipTone::Neutral => INK2,
    }
}

fn draw_chip(doc: &mut PdfDoc, x: f64, y: f64, label: &str, tone: ChipTone, bg: Rgb, align: Align) -> f64 {
    let size = 6.2;
    let fg = chip_color(tone);
    let border = mix(bg, fg, 0.45);
    let tw = doc.measure(label, size, Font::BodySemi, 0.0);
    let w = tw + 6.0;
    let h = 10.0;
    let cx = match align {
        Align::Right => x - w,
        Align::Center => x - w / 2.0,
        Align::Left => x,
    };
    doc.rect(cx, y, w, h, Some(bg), Some(border), 0.6, 2.0);
    doc.text(cx + 3.0, y + (h - size) / 2.0, label, Text::new().font(Font::BodySemi).size(size).color(fg));
    w
}

struct PdfDoc {
    pages: Vec<Vec<u8>>,
    buf: Vec<u8>,
    started: bool,
    masthead_right: String,
    y: f64,
}

impl PdfDoc {
    fn new(masthead_right: &str) -> Self {
        let mut doc = PdfDoc {
            pages: Vec::new(),
            buf: Vec::new(),
            started: false,
            masthead_right: masthead_right.to_string(),
            y: CONTENT_TOP,
        };
        doc.start_page();
        doc
    }

    fn content_w(&self) -> f64 {
        PAGE_W - 2.0 * MARGIN
    }

    fn start_page(&mut self) {
        if self.started {
            let cur = std::mem::take(&mut self.buf);
            self.pages.push(cur);
        }
        self.started = true;
        self.y = CONTENT_TOP;
        self.rect(0.0, 0.0, PAGE_W, PAGE_H, Some(PAPER), None, 1.0, 0.0);
        self.image("Im1", MARGIN, 14.0, 19.0, 19.0);
        self.text(MARGIN + 25.0, 13.5, "ShotCoach", Text::new().font(Font::DisplayBold).size(15.0).color(INK).tracking(0.15));
        self.text(MARGIN + 25.0, 28.5, "Análisis de partido", Text::new().font(Font::BodyMedium).size(6.4).color(INK3));
        let right = self.masthead_right.clone();
        self.text(PAGE_W - MARGIN, 20.0, &right, Text::new().font(Font::BodyMedium).size(7.2).color(INK3).align(Align::Right));
        self.line(MARGIN, 43.0, PAGE_W - MARGIN, 43.0, INK, 2.0, None);
    }

    fn add_page(&mut self) {
        self.start_page();
    }

    fn ensure(&mut self, height: f64) {
        if self.y + height > PAGE_H - MARGIN - FOOTER_H {
            self.add_page();
        }
    }

    fn raw(&mut self, s: &str) {
        self.buf.extend_from_slice(s.as_bytes());
    }

    fn push_text(&mut self, text: &str) {
        self.buf.push(0x28);
        for b in win_ansi_codes(text) {
            if b == 0x28 || b == 0x29 || b == 0x5c {
                self.buf.push(0x5c);
            }
            self.buf.push(b);
        }
        self.buf.push(0x29);
    }

    fn set_fill(&mut self, c: Rgb) {
        let s = format!("{} {} {} rg\n", fx(c[0], 3), fx(c[1], 3), fx(c[2], 3));
        self.raw(&s);
    }

    fn set_stroke(&mut self, c: Rgb) {
        let s = format!("{} {} {} RG\n", fx(c[0], 3), fx(c[1], 3), fx(c[2], 3));
        self.raw(&s);
    }

    fn round_rect_path(&mut self, x: f64, y: f64, w: f64, h: f64, radius: f64) {
        let r = radius.min(w / 2.0).min(h / 2.0);
        let x0 = x;
        let x1 = x + w;
        let y_top = PAGE_H - y;
        let y_bot = PAGE_H - (y + h);
        let k = 0.5522847498 * r;
        let p = |v: f64| fx(v, 2);
        self.raw(&format!("{} {} m\n", p(x0 + r), p(y_top)));
        self.raw(&format!("{} {} l\n", p(x1 - r), p(y_top)));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            p(x1 - r + k),
            p(y_top),
            p(x1),
            p(y_top - r + k),
            p(x1),
            p(y_top - r)
        ));
        self.raw(&format!("{} {} l\n", p(x1), p(y_bot + r)));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            p(x1),
            p(y_bot + r - k),
            p(x1 - r + k),
            p(y_bot),
            p(x1 - r),
            p(y_bot)
        ));
        self.raw(&format!("{} {} l\n", p(x0 + r), p(y_bot)));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            p(x0 + r - k),
            p(y_bot),
            p(x0),
            p(y_bot + r - k),
            p(x0),
            p(y_bot + r)
        ));
        self.raw(&format!("{} {} l\n", p(x0), p(y_top - r)));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            p(x0),
            p(y_top - r + k),
            p(x0 + r - k),
            p(y_top),
            p(x0 + r),
            p(y_top)
        ));
        self.raw("h\n");
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Rgb>, lw: f64, radius: f64) {
        if fill.is_none() && stroke.is_none() {
            return;
        }
        if let Some(f) = fill {
            self.set_fill(f);
        }
        if let Some(s) = stroke {
            self.set_stroke(s);
            self.raw(&format!("{} w\n", fx(lw, 2)));
        }
        if radius > 0.0 {
            self.round_rect_path(x, y, w, h, radius);
        } else {
            self.raw(&format!("{} {} {} {} re\n", fx(x, 2), fx(PAGE_H - y - h, 2), fx(w, 2), fx(h, 2)));
        }
        match (fill.is_some(), stroke.is_some()) {
            (true, true) => self.raw("B\n"),
            (true, false) => self.raw("f\n"),
            _ => self.raw("S\n"),
        }
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: Rgb, lw: f64, dash: Option<&[f64]>) {
        self.set_stroke(color);
        self.raw(&format!("{} w\n", fx(lw, 2)));
        if let Some(d) = dash {
            let parts: Vec<String> = d.iter().map(|v| fx(*v, 1)).collect();
            self.raw(&format!("[{}] 0 d\n", parts.join(" ")));
        }
        self.raw(&format!(
            "{} {} m {} {} l S\n",
            fx(x1, 2),
            fx(PAGE_H - y1, 2),
            fx(x2, 2),
            fx(PAGE_H - y2, 2)
        ));
        if dash.is_some() {
            self.raw("[] 0 d\n");
        }
    }

    fn polyline(&mut self, points: &[(f64, f64)], color: Rgb, lw: f64, close: bool) {
        if points.len() < 2 {
            return;
        }
        self.set_stroke(color);
        self.raw(&format!("{} w\n", fx(lw, 2)));
        for (i, (x, y)) in points.iter().enumerate() {
            self.raw(&format!("{} {} {}\n", fx(*x, 2), fx(PAGE_H - y, 2), if i == 0 { "m" } else { "l" }));
        }
        if close {
            self.raw("h\n");
        }
        self.raw("S\n");
    }

    fn polygon(&mut self, points: &[(f64, f64)], fill: Option<Rgb>, stroke: Option<Rgb>, lw: f64) {
        if points.len() < 3 || (fill.is_none() && stroke.is_none()) {
            return;
        }
        if let Some(f) = fill {
            self.set_fill(f);
        }
        if let Some(s) = stroke {
            self.set_stroke(s);
            self.raw(&format!("{} w\n", fx(lw, 2)));
        }
        for (i, (x, y)) in points.iter().enumerate() {
            self.raw(&format!("{} {} {}\n", fx(*x, 2), fx(PAGE_H - y, 2), if i == 0 { "m" } else { "l" }));
        }
        self.raw("h\n");
        match (fill.is_some(), stroke.is_some()) {
            (true, true) => self.raw("B\n"),
            (true, false) => self.raw("f\n"),
            _ => self.raw("S\n"),
        }
    }

    fn circle(&mut self, cx: f64, cy: f64, r: f64, fill: Option<Rgb>, stroke: Option<Rgb>, lw: f64) {
        if fill.is_none() && stroke.is_none() {
            return;
        }
        let k = 0.5522847498 * r;
        let py = PAGE_H - cy;
        if let Some(f) = fill {
            self.set_fill(f);
        }
        if let Some(s) = stroke {
            self.set_stroke(s);
            self.raw(&format!("{} w\n", fx(lw, 2)));
        }
        self.raw(&format!("{} {} m\n", fx(cx + r, 2), fx(py, 2)));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            fx(cx + r, 2),
            fx(py + k, 2),
            fx(cx + k, 2),
            fx(py + r, 2),
            fx(cx, 2),
            fx(py + r, 2)
        ));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            fx(cx - k, 2),
            fx(py + r, 2),
            fx(cx - r, 2),
            fx(py + k, 2),
            fx(cx - r, 2),
            fx(py, 2)
        ));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            fx(cx - r, 2),
            fx(py - k, 2),
            fx(cx - k, 2),
            fx(py - r, 2),
            fx(cx, 2),
            fx(py - r, 2)
        ));
        self.raw(&format!(
            "{} {} {} {} {} {} c\n",
            fx(cx + k, 2),
            fx(py - r, 2),
            fx(cx + r, 2),
            fx(py - k, 2),
            fx(cx + r, 2),
            fx(py, 2)
        ));
        self.raw("h\n");
        match (fill.is_some(), stroke.is_some()) {
            (true, true) => self.raw("B\n"),
            (true, false) => self.raw("f\n"),
            _ => self.raw("S\n"),
        }
    }

    fn image(&mut self, name: &str, x: f64, y: f64, w: f64, h: f64) {
        self.raw(&format!(
            "q {} 0 0 {} {} {} cm /{} Do Q\n",
            fx(w, 2),
            fx(h, 2),
            fx(x, 2),
            fx(PAGE_H - y - h, 2),
            name
        ));
    }

    fn measure(&self, text: &str, size: f64, font: Font, tracking: f64) -> f64 {
        measure_text(text, size, font, tracking)
    }

    fn text(&mut self, x: f64, y: f64, text: &str, opts: Text) {
        let w = measure_text(text, opts.size, opts.font, opts.tracking);
        let tx = match opts.align {
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
            Align::Left => x,
        };
        self.set_fill(opts.color);
        let head = format!(
            "BT {} {} Tf {} Tc {} {} Td ",
            opts.font.resource(),
            fx(opts.size, 2),
            fx(opts.tracking, 2),
            fx(tx, 2),
            fx(PAGE_H - (y + opts.size * 0.8), 2)
        );
        self.raw(&head);
        self.push_text(text);
        self.raw(" Tj ET\n");
    }

    fn wrap_text(&self, text: &str, max_width: f64, size: f64, font: Font, tracking: f64) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{} {}", line, word) };
            if self.measure(&candidate, size, font, tracking) <= max_width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if self.measure(word, size, font, tracking) <= max_width {
                line = word.to_string();
                continue;
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if !chunk.is_empty() && self.measure(&next, size, font, tracking) > max_width {
                    lines.push(std::mem::take(&mut chunk));
                    chunk.push(ch);
                } else {
                    chunk = next;
                }
            }
            line = chunk;
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    fn ellipsize(&self, text: &str, max_width: f64, size: f64, font: Font, tracking: f64) -> String {
        if self.measure(text, size, font, tracking) <= max_width {
            return text.to_string();
        }
        let ell = '…';
        let chars: Vec<char> = text.chars().collect();
        let mut lo: usize = 0;
        let mut hi: usize = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let candidate: String = chars[..mid].iter().collect::<String>() + &ell.to_string();
            if self.measure(&candidate, size, font, tracking) <= max_width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let head: String = chars[..lo].iter().collect();
        format!("{}{}", head.trim_end(), ell)
    }

    fn paragraph(&mut self, x: f64, y: f64, text: &str, max_width: f64, opts: Para) -> f64 {
        let lines = self.wrap_text(text, max_width, opts.size, opts.font, opts.tracking);
        for (i, line) in lines.iter().enumerate() {
            self.text(
                x,
                y + i as f64 * opts.size * opts.line_height,
                line,
                Text::new().font(opts.font).size(opts.size).color(opts.color).tracking(opts.tracking),
            );
        }
        y + lines.len() as f64 * opts.size * opts.line_height
    }

    fn section_title(&mut self, title: &str, sub: Option<&str>) {
        self.ensure(34.0);
        let y = self.y;
        self.text(MARGIN, y, title, Text::new().font(Font::Display).size(16.0).color(INK).tracking(0.1));
        if let Some(s) = sub {
            self.text(PAGE_W - MARGIN, y + 5.0, s, Text::new().font(Font::BodyMedium).size(7.2).color(INK3).align(Align::Right));
        }
        self.y += 20.0;
        let ly = self.y;
        self.line(MARGIN, ly, PAGE_W - MARGIN, ly, INK, 1.5, None);
        self.y += 8.0;
    }

    fn sub_title(&mut self, x: f64, y: f64, w: f64, title: &str, sub: Option<&str>) -> f64 {
        let mut y = y;
        self.text(x, y, title, Text::new().font(Font::Display).size(12.5).color(INK).tracking(0.1));
        if let Some(s) = sub {
            self.text(x + w, y + 3.0, s, Text::new().font(Font::BodyMedium).size(6.6).color(INK3).align(Align::Right));
        }
        y += 16.0;
        self.line(x, y, x + w, y, INK, 1.5, None);
        y + 6.0
    }

    fn table_header(
        &mut self,
        headers: &[&str],
        widths: &[f64],
        aligns: &[Align],
        x0: f64,
        header_size: f64,
        header_h: f64,
        total_w: f64,
    ) {
        let y = self.y;
        let mut x = x0;
        for (i, h) in headers.iter().enumerate() {
            let w = widths.get(i).copied().unwrap_or(0.0);
            let align = aligns.get(i).copied().unwrap_or(Align::Left);
            let tx = match align {
                Align::Right => x + w - 2.0,
                Align::Center => x + w / 2.0,
                Align::Left => x + 2.0,
            };
            self.text(tx, y, h, Text::new().font(Font::BodySemi).size(header_size).color(INK3).align(align));
            x += w;
        }
        self.y += header_h;
        let ly = self.y;
        self.line(x0, ly, x0 + total_w, ly, INK, 1.5, None);
        self.y += 4.0;
    }

    fn table(&mut self, headers: &[&str], rows: &[TableRow], col_widths: &[f64], opts: &TableOptions) {
        let x0 = opts.x0;
        let max_width = opts.max_width.unwrap_or_else(|| self.content_w());
        let raw_total: f64 = col_widths.iter().sum();
        let scale = if raw_total > max_width { max_width / raw_total } else { 1.0 };
        let widths: Vec<f64> = col_widths.iter().map(|w| w * scale).collect();
        let total_w: f64 = widths.iter().sum();
        let aligns: Vec<Align> = match &opts.align {
            Some(a) => a.clone(),
            None => headers.iter().map(|_| Align::Left).collect(),
        };
        self.ensure(opts.header_h + opts.row_h + 6.0);
        self.table_header(headers, &widths, &aligns, x0, opts.header_size, opts.header_h, total_w);
        for row in rows {
            if self.y + opts.row_h > PAGE_H - MARGIN - FOOTER_H {
                self.add_page();
                self.table_header(headers, &widths, &aligns, x0, opts.header_size, opts.header_h, total_w);
            }
            let y = self.y;
            if row.total {
                self.rect(x0, y, total_w, opts.row_h, Some(PAPER2), None, 1.0, 0.0);
                self.line(x0, y, x0 + total_w, y, INK, 1.5, None);
            } else if row.group_start {
                self.line(x0, y, x0 + total_w, y, RULE2, 0.8, None);
            }
            let bg = if row.total { PAPER2 } else { PAPER };
            let mut x = x0;
            for (i, cell) in row.cells.iter().enumerate() {
                let w = widths.get(i).copied().unwrap_or(0.0);
                let align = cell.align.unwrap_or_else(|| aligns.get(i).copied().unwrap_or(Align::Left));
                let font = cell.font.unwrap_or(Font::Body);
                let size = cell.size.unwrap_or(opts.font_size);
                let color = cell.color.unwrap_or(INK);
                if let Some((label, tone)) = &cell.chip {
                    let cy = y + (opts.row_h - 10.0) / 2.0;
                    let cx = match align {
                        Align::Right => x + w - 2.0,
                        Align::Center => x + w / 2.0,
                        Align::Left => x + 2.0,
                    };
                    draw_chip(self, cx, cy, label, *tone, bg, align);
                } else if let Some(sub) = &cell.sub {
                    let mut tx = x + 2.0;
                    if let Some(jersey) = &cell.jersey {
                        self.text(tx, y + 3.5, jersey, Text::new().font(Font::Display).size(size - 0.5).color(INK3));
                        tx += self.measure(jersey, size - 0.5, Font::Display, 0.0) + 4.0;
                    }
                    let shown = self.ellipsize(&cell.text, x + w - 2.0 - tx, size, Font::BodySemi, 0.0);
                    self.text(tx, y + 3.0, &shown, Text::new().font(Font::BodySemi).size(size).color(INK));
                    let shown_sub = self.ellipsize(sub, x + w - 2.0 - tx, 5.8, Font::BodyMedium, 0.0);
                    self.text(tx, y + 11.5, &shown_sub, Text::new().font(Font::BodyMedium).size(5.8).color(INK3));
                } else {
                    let mut tx = x + 2.0;
                    let mut avail = w - 4.0;
                    let mut text_align = align;
                    if cell.prefix == Some(Prefix::Team) {
                        let c = if cell.team == Some(Side::Away) { AWAY } else { HOME };
                        self.circle(x + 4.5, y + opts.row_h / 2.0, 2.2, Some(c), None, 1.0);
                        tx = x + 10.0;
                        avail = w - 12.0;
                        text_align = Align::Left;
                    } else if cell.prefix == Some(Prefix::Zone) {
                        self.rect(x + 2.0, y + opts.row_h / 2.0 - 2.5, 5.0, 5.0, Some(cell.zone_color.unwrap_or(RULE2)), None, 0.0, 1.0);
                        tx = x + 11.0;
                        avail = w - 13.0;
                        text_align = Align::Left;
                    }
                    if let Some(jersey) = &cell.jersey {
                        self.text(tx, y + (opts.row_h - size) / 2.0, jersey, Text::new().font(Font::Display).size(size - 0.5).color(INK3));
                        let jw = self.measure(jersey, size - 0.5, Font::Display, 0.0) + 4.0;
                        tx += jw;
                        avail -= jw;
                    }
                    let shown = self.ellipsize(&cell.text, avail, size, font, 0.0);
                    let ax = match text_align {
                        Align::Right => tx + avail,
                        Align::Center => tx + avail / 2.0,
                        Align::Left => tx,
                    };
                    self.text(ax, y + (opts.row_h - size) / 2.0, &shown, Text::new().font(font).size(size).color(color).align(text_align));
                }
                x += w;
            }
            let ly = y + opts.row_h;
            self.line(x0, ly, x0 + total_w, ly, RULE, 0.6, None);
            self.y += opts.row_h;
        }
        self.y += opts.after;
    }

    fn finish(&mut self, footer_left: &str) -> Vec<u8> {
        let mut all = std::mem::take(&mut self.pages);
        if self.started {
            all.push(std::mem::take(&mut self.buf));
        }
        let total = all.len();
        for (i, page) in all.iter_mut().enumerate() {
            self.buf = std::mem::take(page);
            self.line(MARGIN, PAGE_H - 34.0, PAGE_W - MARGIN, PAGE_H - 34.0, RULE, 0.6, None);
            let left = self.ellipsize(footer_left, self.content_w() - 70.0, 7.0, Font::BodyMedium, 0.0);
            self.text(MARGIN, PAGE_H - 28.0, &left, Text::new().font(Font::BodyMedium).size(7.0).color(INK3));
            self.text(
                PAGE_W - MARGIN,
                PAGE_H - 28.0,
                &format!("Página {} / {}", i + 1, total),
                Text::new().font(Font::BodyMedium).size(7.0).color(INK3).align(Align::Right),
            );
            *page = std::mem::take(&mut self.buf);
        }
        build_pdf_bytes(&all)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prefix {
    Team,
    Zone,
}

#[derive(Clone, Default)]
struct Cell {
    text: String,
    font: Option<Font>,
    size: Option<f64>,
    color: Option<Rgb>,
    align: Option<Align>,
    prefix: Option<Prefix>,
    team: Option<Side>,
    zone_color: Option<Rgb>,
    jersey: Option<String>,
    sub: Option<String>,
    chip: Option<(String, ChipTone)>,
}

impl Cell {
    fn new(text: impl Into<String>) -> Self {
        Cell { text: text.into(), ..Default::default() }
    }
    fn font(mut self, f: Font) -> Self {
        self.font = Some(f);
        self
    }
    fn size(mut self, s: f64) -> Self {
        self.size = Some(s);
        self
    }
    fn color(mut self, c: Rgb) -> Self {
        self.color = Some(c);
        self
    }
    fn align(mut self, a: Align) -> Self {
        self.align = Some(a);
        self
    }
    fn right(self) -> Self {
        self.align(Align::Right)
    }
    fn prefix(mut self, p: Prefix) -> Self {
        self.prefix = Some(p);
        self
    }
    fn team(mut self, s: Side) -> Self {
        self.team = Some(s);
        self
    }
    fn zone_color(mut self, c: Rgb) -> Self {
        self.zone_color = Some(c);
        self
    }
    fn jersey(mut self, s: impl Into<String>) -> Self {
        self.jersey = Some(s.into());
        self
    }
    fn sub(mut self, s: impl Into<String>) -> Self {
        let s = s.into();
        if !s.is_empty() {
            self.sub = Some(s);
        }
        self
    }
    fn chip(label: impl Into<String>, tone: ChipTone) -> Self {
        Cell { chip: Some((label.into(), tone)), ..Default::default() }
    }
}

#[derive(Clone, Default)]
struct TableRow {
    cells: Vec<Cell>,
    total: bool,
    group_start: bool,
}

impl TableRow {
    fn new(cells: Vec<Cell>) -> Self {
        TableRow { cells, ..Default::default() }
    }
    fn total(mut self) -> Self {
        self.total = true;
        self
    }
    fn group_start(mut self) -> Self {
        self.group_start = true;
        self
    }
}

#[derive(Clone)]
struct TableOptions {
    align: Option<Vec<Align>>,
    font_size: f64,
    header_size: f64,
    row_h: f64,
    header_h: f64,
    x0: f64,
    max_width: Option<f64>,
    after: f64,
}

impl Default for TableOptions {
    fn default() -> Self {
        TableOptions {
            align: None,
            font_size: 7.5,
            header_size: 6.4,
            row_h: 15.0,
            header_h: 12.0,
            x0: MARGIN,
            max_width: None,
            after: 8.0,
        }
    }
}

fn build_pdf_bytes(pages: &[Vec<u8>]) -> Vec<u8> {
    struct Chunk {
        id: usize,
        data: Vec<u8>,
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut next_id = 3usize;
    let font_objs: Vec<(Font, usize, usize, usize)> = FONT_ORDER
        .iter()
        .map(|key| {
            let font_id = next_id;
            let desc_id = next_id + 1;
            let file_id = next_id + 2;
            next_id += 3;
            (*key, font_id, desc_id, file_id)
        })
        .collect();
    let image_id = next_id;
    next_id += 1;
    let smask_id = next_id;
    next_id += 1;
    let page_objs: Vec<(usize, usize, &Vec<u8>)> = pages
        .iter()
        .map(|content| {
            let page_id = next_id;
            let content_id = next_id + 1;
            next_id += 2;
            (page_id, content_id, content)
        })
        .collect();
    let kids = page_objs.iter().map(|(page_id, _, _)| format!("{} 0 R", page_id)).collect::<Vec<_>>().join(" ");
    chunks.push(Chunk { id: 1, data: b"<< /Type /Catalog /Pages 2 0 R >>".to_vec() });
    chunks.push(Chunk {
        id: 2,
        data: format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids, page_objs.len()).into_bytes(),
    });
    for (key, font_id, desc_id, file_id) in &font_objs {
        let asset = key.asset();
        let widths = asset.widths.iter().map(|w| w.to_string()).collect::<Vec<_>>().join(" ");
        chunks.push(Chunk {
            id: *font_id,
            data: format!(
                "<< /Type /Font /Subtype /TrueType /BaseFont /{} /FirstChar 32 /LastChar 255 /Widths [{}] /Encoding /WinAnsiEncoding /FontDescriptor {} 0 R >>",
                asset.ps_name, widths, desc_id
            )
            .into_bytes(),
        });
        chunks.push(Chunk {
            id: *desc_id,
            data: format!(
                "<< /Type /FontDescriptor /FontName /{} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>",
                asset.ps_name,
                asset.bbox[0],
                asset.bbox[1],
                asset.bbox[2],
                asset.bbox[3],
                asset.ascent,
                asset.descent,
                asset.cap_height,
                file_id
            )
            .into_bytes(),
        });
        let bytes = asset.bytes;
        let mut data = format!("<< /Length {} /Length1 {} >>\nstream\n", bytes.len(), bytes.len()).into_bytes();
        data.extend_from_slice(bytes);
        data.extend_from_slice(b"\nendstream");
        chunks.push(Chunk { id: *file_id, data });
    }
    let mut rgb_head = format!(
        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} /SMask {} 0 R >>\nstream\n",
        LOGO_WIDTH,
        LOGO_HEIGHT,
        LOGO_RGB.len(),
        smask_id
    )
    .into_bytes();
    rgb_head.extend_from_slice(LOGO_RGB);
    rgb_head.extend_from_slice(b"\nendstream");
    chunks.push(Chunk { id: image_id, data: rgb_head });
    let mut alpha_head = format!(
        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
        LOGO_WIDTH,
        LOGO_HEIGHT,
        LOGO_ALPHA.len()
    )
    .into_bytes();
    alpha_head.extend_from_slice(LOGO_ALPHA);
    alpha_head.extend_from_slice(b"\nendstream");
    chunks.push(Chunk { id: smask_id, data: alpha_head });
    let font_res = font_objs
        .iter()
        .enumerate()
        .map(|(i, (_, font_id, _, _))| format!("/F{} {} 0 R", i + 1, font_id))
        .collect::<Vec<_>>()
        .join(" ");
    for (page_id, content_id, content) in &page_objs {
        chunks.push(Chunk {
            id: *page_id,
            data: format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << {} >> /XObject << /Im1 {} 0 R >> >> /Contents {} 0 R >>",
                PAGE_W, PAGE_H, font_res, image_id, content_id
            )
            .into_bytes(),
        });
        let mut data = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        data.extend_from_slice(content);
        data.extend_from_slice(b"\nendstream");
        chunks.push(Chunk { id: *content_id, data });
    }
    chunks.sort_by_key(|c| c.id);
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    out.extend_from_slice(&[0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]);
    let mut offsets = vec![0usize; chunks.len() + 1];
    for c in &chunks {
        offsets[c.id] = out.len();
        out.extend_from_slice(format!("{} 0 obj\n", c.id).as_bytes());
        out.extend_from_slice(&c.data);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_pos = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", chunks.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for i in 1..=chunks.len() {
        out.extend_from_slice(format!("{:010} 00000 n \n", offsets[i]).as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", chunks.len() + 1, xref_pos).as_bytes(),
    );
    out
}

fn team_label(m: &Match, side: Side) -> String {
    let name = &m.teams.get(side).name;
    if !name.is_empty() {
        name.clone()
    } else if side == Side::Home {
        "Local".to_string()
    } else {
        "Visitante".to_string()
    }
}

fn signed(n: i64) -> String {
    if n > 0 { format!("+{}", n) } else { format!("{}", n) }
}

fn signed_1(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    let r = if r == 0.0 { 0.0 } else { r };
    if r > 0.0 { format!("+{}", r) } else { format!("{}", r) }
}

fn shot_display_point(shot: &MatchEvent) -> (f64, f64) {
    let raw = match (shot.court_x, shot.court_z) {
        (Some(x), Some(z)) => (x, z),
        _ => ((shot.u.unwrap_or(0.5) - 0.5) * 15.0, shot.v.unwrap_or(0.0) * 14.0),
    };
    if shot.team == Some(Side::Away) {
        (-raw.0, FULL_COURT_LENGTH - raw.1)
    } else {
        raw
    }
}

fn slug_for(m: &Match) -> String {
    let src = if m.id.is_empty() { "partido" } else { m.id.as_str() };
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in src.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    // Trailing separators are kept by the original regex replacement.
    if pending_dash {
        out.push('-');
    }
    out
}

fn date_label(m: &Match) -> String {
    let date = m.date.trim();
    let head = date.get(..10).unwrap_or(date);
    let parts: Vec<&str> = head.split('-').collect();
    if parts.len() == 3 {
        if let (Ok(y), Ok(mo), Ok(d)) = (parts[0].parse::<i64>(), parts[1].parse::<i64>(), parts[2].parse::<i64>()) {
            let months = [
                "enero",
                "febrero",
                "marzo",
                "abril",
                "mayo",
                "junio",
                "julio",
                "agosto",
                "septiembre",
                "octubre",
                "noviembre",
                "diciembre",
            ];
            if (1..=12).contains(&mo) {
                return format!("{} de {} de {}", d, months[(mo - 1) as usize], y);
            }
        }
    }
    m.date.clone()
}

fn event_line(ev: &MatchEvent, m: &Match, idx: &HashMap<String, (Player, Side)>) -> (String, String, &'static str) {
    let name = |id: Option<&str>| -> String {
        match id {
            Some(v) if !v.is_empty() => idx.get(v).map(|(p, _)| p.name.clone()).unwrap_or_else(|| v.to_string()),
            _ => String::new(),
        }
    };
    if ev.event_type == "shot" {
        let made = ev.outcome.as_deref() == Some("made");
        if ev.shot_type.as_deref() == Some("FT") {
            let sub = match ev.fouled_by.as_deref() {
                Some(f) if !f.is_empty() => format!("Falta de {}", name(Some(f))),
                _ => String::new(),
            };
            return (
                format!("{} {} el tiro libre", name(ev.player.as_deref()), if made { "anota" } else { "falla" }),
                sub,
                if made { "made" } else { "miss" },
            );
        }
        let kind = if ev.shot_type.as_deref() == Some("3P") { "triple" } else { "canasta de 2" };
        let mut extras: Vec<String> = vec![zone_label(ev.zone()).to_string(), ev.play_type().to_string()];
        if let Some(a) = ev.assisted_by.as_deref() {
            extras.push(format!("asist. {}", name(Some(a))));
        }
        if let Some(b) = ev.blocked_by.as_deref() {
            extras.push(format!("tapón de {}", name(Some(b))));
        }
        if !made {
            if let Some(mt) = ev.miss_type.as_deref() {
                extras.push(miss_label(mt).to_string());
            }
        }
        if ev.and_one == Some(true) {
            extras.push("y adicional".to_string());
        }
        return (
            format!(
                "{} {} {}",
                name(ev.player.as_deref()),
                if made { "anota" } else { "falla" },
                kind
            ),
            extras.join(", "),
            if made { "made" } else { "miss" },
        );
    }
    if ev.event_type == "rebound" {
        return (
            format!(
                "{} captura rebote {}",
                name(ev.player.as_deref()),
                if ev.off_def.as_deref() == Some("off") { "ofensivo" } else { "defensivo" }
            ),
            String::new(),
            "neutral",
        );
    }
    if ev.event_type == "turnover" {
        let kind = ev.kind.as_deref().unwrap_or("");
        return (
            format!("{}, {}", name(ev.player.as_deref()), turnover_label(kind)),
            match ev.stolen_by.as_deref() {
                Some(s) if !s.is_empty() => format!("Robo de {}", name(Some(s))),
                _ => String::new(),
            },
            "neutral",
        );
    }
    if ev.event_type == "foul" {
        let kind = ev.kind.as_deref().unwrap_or("");
        return (
            format!("{}, {}", name(ev.player.as_deref()), foul_label(kind)),
            match ev.on_player.as_deref() {
                Some(s) if !s.is_empty() => format!("Sobre {}", name(Some(s))),
                _ => String::new(),
            },
            "neutral",
        );
    }
    if ev.event_type == "timeout" {
        return (format!("Tiempo muerto {}", team_label(m, ev.team.unwrap_or(Side::Home))), String::new(), "neutral");
    }
    if ev.event_type == "sub" {
        let team = ev.team.unwrap_or(Side::Home);
        return (
            format!(
                "Cambio {}: entra {}",
                m.teams.get(team).short,
                name(ev.player_in.as_deref())
            ),
            format!("Sale {}", name(ev.player_out.as_deref())),
            "neutral",
        );
    }
    if ev.event_type == "action" {
        let kind = ev.kind.as_deref().unwrap_or("");
        let label = action_kind_label(kind).to_string();
        let team = team_label(m, ev.team.unwrap_or(Side::Home));
        let dur = match ev.t_end {
            Some(te) if te > ev.t => {
                let d = format!("{:.1}", te - ev.t).replace('.', ",");
                format!(" · {} s", d)
            }
            _ => String::new(),
        };
        let detail = if ev.detail().is_empty() { label.clone() } else { ev.detail().to_string() };
        if kind == "ataque" {
            return (format!("{}: {}", team, detail), format!("Posesión{}", dur), "neutral");
        }
        if kind == "rebote" {
            return (format!("{}: {}", team, detail), label, "neutral");
        }
        return (detail, format!("{} · {}{}", label, team, dur), "neutral");
    }
    (ev.label().to_string(), String::new(), "neutral")
}

fn draw_scoreboard(doc: &mut PdfDoc, m: &Match, home_name: &str, away_name: &str) {
    let x = MARGIN;
    let y = doc.y;
    let w = doc.content_w();
    let h = 68.0;
    let cx = x + w / 2.0;
    doc.rect(x, y, w, h, Some(ARENA), None, 0.0, 6.0);
    doc.circle(x + 16.0, y + 20.0, 3.2, Some(TEAM_HOME_ARENA), None, 1.0);
    doc.circle(x + w - 16.0, y + 20.0, 3.2, Some(TEAM_AWAY_ARENA), None, 1.0);
    let team_max_w = (w - 150.0) / 2.0;
    let hn = doc.ellipsize(home_name, team_max_w, 15.0, Font::Display, 0.0);
    doc.text(x + 24.0, y + 12.0, &hn, Text::new().font(Font::Display).size(15.0).color(ARENA_INK));
    let an = doc.ellipsize(away_name, team_max_w, 15.0, Font::Display, 0.0);
    doc.text(x + w - 24.0, y + 12.0, &an, Text::new().font(Font::Display).size(15.0).color(ARENA_INK).align(Align::Right));
    doc.text(x + 24.0, y + 29.0, &format!("Local, {}", m.teams.home.short), Text::new().font(Font::BodyMedium).size(6.5).color(ARENA2_INK));
    doc.text(
        x + w - 24.0,
        y + 29.0,
        &format!("Visitante, {}", m.teams.away.short),
        Text::new().font(Font::BodyMedium).size(6.5).color(ARENA2_INK).align(Align::Right),
    );
    doc.text(cx - 16.0, y + 8.0, &m.final_score.home.to_string(), Text::new().font(Font::DisplayBold).size(34.0).color(WHITE).align(Align::Right));
    doc.text(cx + 16.0, y + 8.0, &m.final_score.away.to_string(), Text::new().font(Font::DisplayBold).size(34.0).color(WHITE));
    doc.text(cx, y + 17.0, "–", Text::new().font(Font::DisplaySemi).size(22.0).color(ARENA2_INK).align(Align::Center));
    doc.text(cx, y + 48.0, "Final", Text::new().font(Font::BodySemi).size(7.0).color(ARENA2_INK).align(Align::Center));
    doc.y += h + 14.0;
}

struct DualKpi {
    label: String,
    home: String,
    away: String,
    home_pct: Option<f64>,
    away_pct: Option<f64>,
    sub: String,
}

fn draw_dual_kpi_grid(doc: &mut PdfDoc, items: &[DualKpi], y: f64) {
    let cols = items.len();
    if cols == 0 {
        return;
    }
    let w = doc.content_w() / cols as f64;
    let h = 62.0;
    doc.line(MARGIN, y, MARGIN + doc.content_w(), y, INK, 1.5, None);
    doc.line(MARGIN, y + h, MARGIN + doc.content_w(), y + h, RULE, 0.8, None);
    for i in 1..cols {
        let x = MARGIN + i as f64 * w;
        doc.line(x, y, x, y + h, RULE, 0.6, None);
    }
    for (i, k) in items.iter().enumerate() {
        let x = MARGIN + i as f64 * w + if i == 0 { 0.0 } else { 8.0 };
        let cw = w - if i == 0 { 8.0 } else { 14.0 };
        doc.text(x, y + 5.0, &k.label, Text::new().font(Font::BodySemi).size(6.4).color(INK3));
        doc.text(x, y + 15.0, &k.home, Text::new().font(Font::DisplayBold).size(17.0).color(HOME));
        doc.text(x + cw, y + 15.0, &k.away, Text::new().font(Font::DisplayBold).size(17.0).color(AWAY).align(Align::Right));
        doc.rect(x, y + 38.0, cw, 2.5, Some(PAPER2), None, 1.0, 0.0);
        if let Some(hp) = k.home_pct {
            doc.rect(x, y + 38.0, (hp.clamp(0.0, 100.0) / 100.0) * cw, 2.5, Some(HOME), None, 1.0, 0.0);
        }
        doc.rect(x, y + 42.0, cw, 2.5, Some(PAPER2), None, 1.0, 0.0);
        if let Some(ap) = k.away_pct {
            doc.rect(x, y + 42.0, (ap.clamp(0.0, 100.0) / 100.0) * cw, 2.5, Some(AWAY), None, 1.0, 0.0);
        }
        let sub = doc.ellipsize(&k.sub, cw, 5.6, Font::BodyMedium, 0.0);
        doc.text(x, y + 49.0, &sub, Text::new().font(Font::BodyMedium).size(5.6).color(INK3));
    }
}

struct Kpi {
    label: String,
    value: String,
    sub: Option<String>,
    accent: bool,
}

fn draw_kpi_grid(doc: &mut PdfDoc, items: &[Kpi], y: f64, height: f64, value_size: f64) {
    let cols = items.len();
    if cols == 0 {
        return;
    }
    let w = doc.content_w() / cols as f64;
    let h = height;
    doc.line(MARGIN, y, MARGIN + doc.content_w(), y, INK, 1.5, None);
    doc.line(MARGIN, y + h, MARGIN + doc.content_w(), y + h, RULE, 0.8, None);
    for i in 1..cols {
        let x = MARGIN + i as f64 * w;
        doc.line(x, y, x, y + h, RULE, 0.6, None);
    }
    for (i, k) in items.iter().enumerate() {
        let x = MARGIN + i as f64 * w + if i == 0 { 0.0 } else { 8.0 };
        let cw = w - if i == 0 { 8.0 } else { 14.0 };
        doc.text(x, y + 5.0, &k.label, Text::new().font(Font::BodySemi).size(6.2).color(INK3));
        doc.text(
            x,
            y + 14.0,
            &k.value,
            Text::new().font(Font::DisplayBold).size(value_size).color(if k.accent { BRAND_INK } else { INK }),
        );
        if let Some(sub) = &k.sub {
            let lines = doc.wrap_text(sub, cw, 5.6, Font::BodyMedium, 0.0);
            for (li, line) in lines.iter().take(2).enumerate() {
                doc.text(
                    x,
                    y + 14.0 + value_size + 2.0 + li as f64 * 7.0,
                    line,
                    Text::new().font(Font::BodyMedium).size(5.6).color(INK3),
                );
            }
        }
    }
}

fn draw_team_legend(doc: &mut PdfDoc, m: &Match, right_x: f64, y: f64) {
    let size = 7.0;
    let away_name = team_label(m, Side::Away);
    let home_name = team_label(m, Side::Home);
    let mut x = right_x;
    doc.text(x, y, &away_name, Text::new().font(Font::BodyMedium).size(size).color(INK2).align(Align::Right));
    x -= doc.measure(&away_name, size, Font::BodyMedium, 0.0) + 4.0;
    doc.circle(x, y + size * 0.55, 2.2, Some(AWAY), None, 1.0);
    x -= 12.0;
    doc.text(x, y, &home_name, Text::new().font(Font::BodyMedium).size(size).color(INK2).align(Align::Right));
    x -= doc.measure(&home_name, size, Font::BodyMedium, 0.0) + 4.0;
    doc.circle(x, y + size * 0.55, 2.2, Some(HOME), None, 1.0);
}

struct CmpRow {
    label: String,
    h: String,
    a: String,
    hn: f64,
    an: f64,
}

fn cmp_shooting(label: &str, h: &ShootingLine, a: &ShootingLine) -> CmpRow {
    CmpRow {
        label: label.to_string(),
        h: format!("{}/{} ({})", h.m, h.a, fmt_pct(h.pct, 1)),
        a: format!("{}/{} ({})", a.m, a.a, fmt_pct(a.pct, 1)),
        hn: h.pct.unwrap_or(0.0),
        an: a.pct.unwrap_or(0.0),
    }
}

fn comparison_rows(h: &TeamStats, a: &TeamStats) -> Vec<CmpRow> {
    vec![
        CmpRow { label: "Puntos".into(), h: h.points.to_string(), a: a.points.to_string(), hn: h.points as f64, an: a.points as f64 },
        cmp_shooting("Tiros de campo", &h.fg, &a.fg),
        cmp_shooting("T2", &h.two, &a.two),
        cmp_shooting("T3", &h.three, &a.three),
        cmp_shooting("TL", &h.ft, &a.ft),
        CmpRow { label: "eFG%".into(), h: fmt_pct(h.efg_pct, 1), a: fmt_pct(a.efg_pct, 1), hn: h.efg_pct.unwrap_or(0.0), an: a.efg_pct.unwrap_or(0.0) },
        CmpRow { label: "TS%".into(), h: fmt_pct(h.ts_pct, 1), a: fmt_pct(a.ts_pct, 1), hn: h.ts_pct.unwrap_or(0.0), an: a.ts_pct.unwrap_or(0.0) },
        CmpRow {
            label: "Rebotes (O+D)".into(),
            h: format!("{} ({}+{})", h.rebounds.total, h.rebounds.off, h.rebounds.def),
            a: format!("{} ({}+{})", a.rebounds.total, a.rebounds.off, a.rebounds.def),
            hn: h.rebounds.total as f64,
            an: a.rebounds.total as f64,
        },
        CmpRow { label: "Asistencias".into(), h: h.assists.to_string(), a: a.assists.to_string(), hn: h.assists as f64, an: a.assists as f64 },
        CmpRow { label: "Robos".into(), h: h.steals.to_string(), a: a.steals.to_string(), hn: h.steals as f64, an: a.steals as f64 },
        CmpRow { label: "Tapones".into(), h: h.blocks.to_string(), a: a.blocks.to_string(), hn: h.blocks as f64, an: a.blocks as f64 },
        CmpRow { label: "Pérdidas".into(), h: h.turnovers.to_string(), a: a.turnovers.to_string(), hn: h.turnovers as f64, an: a.turnovers as f64 },
        CmpRow { label: "Faltas".into(), h: h.fouls.to_string(), a: a.fouls.to_string(), hn: h.fouls as f64, an: a.fouls as f64 },
        CmpRow { label: "Posesiones".into(), h: fx(h.possessions, 1), a: fx(a.possessions, 1), hn: h.possessions, an: a.possessions },
        CmpRow { label: "Rating ofensivo".into(), h: fx(h.ortg, 1), a: fx(a.ortg, 1), hn: h.ortg, an: a.ortg },
        CmpRow {
            label: "Rating defensivo".into(),
            h: h.drtg.map(|v| fx(v, 1)).unwrap_or_else(|| "–".into()),
            a: a.drtg.map(|v| fx(v, 1)).unwrap_or_else(|| "–".into()),
            hn: h.drtg.unwrap_or(0.0),
            an: a.drtg.unwrap_or(0.0),
        },
        CmpRow { label: "PPP".into(), h: fx(h.ppp, 2), a: fx(a.ppp, 2), hn: h.ppp, an: a.ppp },
        CmpRow { label: "xFG%".into(), h: fmt_pct(h.xfg, 1), a: fmt_pct(a.xfg, 1), hn: h.xfg.unwrap_or(0.0), an: a.xfg.unwrap_or(0.0) },
        CmpRow {
            label: "Puntos sobre lo esperado".into(),
            h: signed_1(h.points_above_expected),
            a: signed_1(a.points_above_expected),
            hn: h.points_above_expected.abs(),
            an: a.points_above_expected.abs(),
        },
    ]
}

fn draw_comparison_table(doc: &mut PdfDoc, rows: &[CmpRow], home_short: &str, away_short: &str) {
    let x0 = MARGIN;
    let total_w = doc.content_w();
    let left_w = total_w * 0.38;
    let center_w = total_w * 0.24;
    let right_w = total_w - left_w - center_w;
    let draw_header = |doc: &mut PdfDoc| {
        let y = doc.y;
        doc.text(x0 + left_w - 2.0, y, home_short, Text::new().font(Font::BodySemi).size(6.8).color(INK3).align(Align::Right));
        doc.text(x0 + left_w + center_w / 2.0, y, "Métrica", Text::new().font(Font::BodySemi).size(6.8).color(INK3).align(Align::Center));
        doc.text(x0 + left_w + center_w + 2.0, y, away_short, Text::new().font(Font::BodySemi).size(6.8).color(INK3));
        doc.y += 12.0;
        let ly = doc.y;
        doc.line(x0, ly, x0 + total_w, ly, INK, 1.5, None);
        doc.y += 4.0;
    };
    draw_header(doc);
    let row_h = 19.0;
    for row in rows {
        if doc.y + row_h > PAGE_H - MARGIN - FOOTER_H {
            doc.add_page();
            draw_header(doc);
        }
        let y = doc.y;
        let max = row.hn.max(row.an).max(1e-6);
        doc.text(x0 + left_w - 2.0, y + 1.0, &row.h, Text::new().font(Font::BodySemi).size(8.0).color(INK).align(Align::Right));
        let home_track_w = left_w - 4.0;
        doc.rect(x0 + 2.0, y + 12.0, home_track_w, 2.5, Some(PAPER2), None, 1.0, 0.0);
        let home_fill_w = (row.hn / max).clamp(0.0, 1.0) * home_track_w;
        if home_fill_w > 0.0 {
            doc.rect(x0 + 2.0 + home_track_w - home_fill_w, y + 12.0, home_fill_w, 2.5, Some(HOME), None, 1.0, 0.0);
        }
        doc.text(
            x0 + left_w + center_w / 2.0,
            y + 1.0,
            &row.label,
            Text::new().font(Font::BodySemi).size(7.5).color(INK2).align(Align::Center),
        );
        doc.text(x0 + left_w + center_w + 2.0, y + 1.0, &row.a, Text::new().font(Font::BodySemi).size(8.0).color(INK));
        let away_track_x = x0 + left_w + center_w + 2.0;
        let away_track_w = right_w - 4.0;
        doc.rect(away_track_x, y + 12.0, away_track_w, 2.5, Some(PAPER2), None, 1.0, 0.0);
        let away_fill_w = (row.an / max).clamp(0.0, 1.0) * away_track_w;
        if away_fill_w > 0.0 {
            doc.rect(away_track_x, y + 12.0, away_fill_w, 2.5, Some(AWAY), None, 1.0, 0.0);
        }
        let ly = y + row_h;
        doc.line(x0, ly, x0 + total_w, ly, RULE, 0.6, None);
        doc.y += row_h;
    }
    doc.y += 8.0;
}

struct QuarterTotals {
    points: i64,
    fg: String,
    three: String,
    ft: String,
    rebounds: usize,
    assists: usize,
    turnovers: usize,
    fouls: usize,
}

fn quarter_totals(quarters: &[QuarterStats]) -> (QuarterTotals, QuarterTotals) {
    let sum = |side: Side| -> QuarterTotals {
        let rows: Vec<&QuarterTeamStats> = quarters
            .iter()
            .map(|q| if side == Side::Home { &q.home } else { &q.away })
            .collect();
        let fg_m: usize = rows.iter().map(|r| r.fg.m).sum();
        let fg_a: usize = rows.iter().map(|r| r.fg.a).sum();
        let t3_m: usize = rows.iter().map(|r| r.three.m).sum();
        let t3_a: usize = rows.iter().map(|r| r.three.a).sum();
        let ft_m: usize = rows.iter().map(|r| r.ft.m).sum();
        let ft_a: usize = rows.iter().map(|r| r.ft.a).sum();
        QuarterTotals {
            points: rows.iter().map(|r| r.points).sum(),
            fg: format!("{}/{}", fg_m, fg_a),
            three: format!("{}/{}", t3_m, t3_a),
            ft: format!("{}/{}", ft_m, ft_a),
            rebounds: rows.iter().map(|r| r.rebounds).sum(),
            assists: rows.iter().map(|r| r.assists).sum(),
            turnovers: rows.iter().map(|r| r.turnovers).sum(),
            fouls: rows.iter().map(|r| r.fouls).sum(),
        }
    };
    (sum(Side::Home), sum(Side::Away))
}

fn draw_quarter_table(doc: &mut PdfDoc, quarters: &[QuarterStats], m: &Match) {
    let (home_tot, away_tot) = quarter_totals(quarters);
    let mut rows: Vec<TableRow> = Vec::new();
    for q in quarters {
        for (i, side) in [Side::Home, Side::Away].iter().enumerate() {
            let r = if *side == Side::Home { &q.home } else { &q.away };
            let mut row = TableRow::new(vec![
                Cell::new(if i == 0 { format!("Q{}", q.q) } else { String::new() }).font(Font::Display).size(9.0).color(INK),
                Cell::new(m.teams.get(*side).short.clone()).prefix(Prefix::Team).team(*side).font(Font::BodySemi).size(7.5),
                Cell::new(r.points.to_string()).right().font(Font::BodyBold).size(7.5),
                Cell::new(format!("{}/{}", r.fg.m, r.fg.a)).right().font(Font::Body).size(7.5),
                Cell::new(format!("{}/{}", r.three.m, r.three.a)).right().font(Font::Body).size(7.5),
                Cell::new(format!("{}/{}", r.ft.m, r.ft.a)).right().font(Font::Body).size(7.5),
                Cell::new(r.rebounds.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(r.assists.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(r.turnovers.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(r.fouls.to_string()).right().font(Font::Body).size(7.5),
            ]);
            if i == 0 {
                row = row.group_start();
            }
            rows.push(row);
        }
    }
    for (i, side) in [Side::Home, Side::Away].iter().enumerate() {
        let t = if *side == Side::Home { &home_tot } else { &away_tot };
        rows.push(
            TableRow::new(vec![
                Cell::new(if i == 0 { "Total" } else { "" }).font(Font::Display).size(9.0).color(INK),
                Cell::new(m.teams.get(*side).short.clone()).prefix(Prefix::Team).team(*side).font(Font::BodySemi).size(7.5),
                Cell::new(t.points.to_string()).right().font(Font::BodyBold).size(7.5),
                Cell::new(t.fg.clone()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.three.clone()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.ft.clone()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.rebounds.to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.assists.to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.turnovers.to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(t.fouls.to_string()).right().font(Font::BodySemi).size(7.5),
            ])
            .total(),
        );
    }
    doc.table(
        &["Cuarto", "Equipo", "PTS", "TC", "T3", "TL", "REB", "AST", "PER", "FP"],
        &rows,
        &[46.0, 90.0, 42.0, 52.0, 52.0, 52.0, 42.0, 42.0, 42.0, 42.0],
        &TableOptions {
            align: Some(vec![
                Align::Left,
                Align::Left,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
            ]),
            font_size: 7.5,
            header_size: 6.2,
            row_h: 14.0,
            after: 8.0,
            ..Default::default()
        },
    );
}

fn draw_box_score(doc: &mut PdfDoc, m: &Match, players: &[PlayerStats], team_stats: (&TeamStats, &TeamStats)) {
    let headers = ["Jugador", "MIN", "PTS", "TC", "T3", "TL", "TC%", "REB", "AST", "ROB", "TAP", "PER", "FP", "±"];
    let widths = [138.0, 30.0, 26.0, 34.0, 34.0, 34.0, 30.0, 26.0, 26.0, 26.0, 26.0, 26.0, 26.0, 26.0];
    let aligns = vec![
        Align::Left,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
        Align::Right,
    ];
    for side in [Side::Home, Side::Away] {
        let mut team_players: Vec<&PlayerStats> = players.iter().filter(|p| p.team == side).collect();
        team_players.sort_by(|x, y| {
            y.points
                .cmp(&x.points)
                .then(y.rebounds.total.cmp(&x.rebounds.total))
                .then(x.name.cmp(&y.name))
        });
        doc.ensure(72.0);
        let y = doc.y;
        doc.circle(MARGIN + 3.0, y + 6.0, 3.0, Some(if side == Side::Home { HOME } else { AWAY }), None, 1.0);
        doc.text(
            MARGIN + 10.0,
            y,
            &team_label(m, side),
            Text::new().font(Font::Display).size(12.5).color(if side == Side::Home { HOME } else { AWAY }),
        );
        doc.text(
            PAGE_W - MARGIN,
            y + 3.0,
            if side == Side::Home { "Local" } else { "Visitante" },
            Text::new().font(Font::BodyMedium).size(6.5).color(INK3).align(Align::Right),
        );
        doc.y += 17.0;
        let mut rows: Vec<TableRow> = team_players
            .iter()
            .map(|p| {
                let sub_parts: Vec<&str> = [p.position.as_str(), if p.starter { "titular" } else { "" }]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect();
                let mut name_cell = Cell::new(p.name.clone()).font(Font::BodySemi).size(7.5).sub(sub_parts.join(", "));
                if p.number != 0 {
                    name_cell = name_cell.jersey(p.number.to_string());
                }
                TableRow::new(vec![
                    name_cell,
                    Cell::new(format_minutes(p.seconds)).right().font(Font::Body).size(7.5),
                    Cell::new(p.points.to_string()).right().font(Font::BodyBold).size(7.5),
                    Cell::new(format!("{}/{}", p.fg.m, p.fg.a)).right().font(Font::Body).size(7.5),
                    Cell::new(format!("{}/{}", p.three.m, p.three.a)).right().font(Font::Body).size(7.5),
                    Cell::new(format!("{}/{}", p.ft.m, p.ft.a)).right().font(Font::Body).size(7.5),
                    Cell::new(fmt_pct(p.fg.pct, 0)).right().font(Font::Body).size(7.5),
                    Cell::new(p.rebounds.total.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(p.assists.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(p.steals.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(p.blocks.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(p.turnovers.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(p.fouls.to_string()).right().font(Font::Body).size(7.5),
                    Cell::new(signed(p.plus_minus))
                        .right()
                        .font(Font::BodySemi)
                        .size(7.5)
                        .color(if p.plus_minus >= 0 { MADE } else { MISS }),
                ])
            })
            .collect();
        let sum = |f: fn(&PlayerStats) -> f64| -> f64 { team_players.iter().map(|p| f(p)).sum() };
        let sum_i = |f: fn(&PlayerStats) -> usize| -> usize { team_players.iter().map(|p| f(p)).sum() };
        let ts = if side == Side::Home { team_stats.0 } else { team_stats.1 };
        let other = side.other();
        rows.push(
            TableRow::new(vec![
                Cell::new("Total").font(Font::BodySemi).size(7.5),
                Cell::new("—").right().font(Font::BodySemi).size(7.5),
                Cell::new(format!("{}", sum(|p| p.points as f64))).right().font(Font::BodyBold).size(7.5),
                Cell::new(format!("{}/{}", sum_i(|p| p.fg.m), sum_i(|p| p.fg.a))).right().font(Font::BodySemi).size(7.5),
                Cell::new(format!("{}/{}", sum_i(|p| p.three.m), sum_i(|p| p.three.a))).right().font(Font::BodySemi).size(7.5),
                Cell::new(format!("{}/{}", sum_i(|p| p.ft.m), sum_i(|p| p.ft.a))).right().font(Font::BodySemi).size(7.5),
                Cell::new(fmt_pct(ts.fg.pct, 0)).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.rebounds.total).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.assists).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.steals).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.blocks).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.turnovers).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(sum_i(|p| p.fouls).to_string()).right().font(Font::BodySemi).size(7.5),
                Cell::new(signed(m.final_score.get(side) - m.final_score.get(other)))
                    .right()
                    .font(Font::BodySemi)
                    .size(7.5),
            ])
            .total(),
        );
        doc.table(
            &headers,
            &rows,
            &widths,
            &TableOptions {
                align: Some(aligns.clone()),
                font_size: 7.5,
                header_size: 6.2,
                row_h: 19.0,
                after: 10.0,
                ..Default::default()
            },
        );
    }
    let y = doc.y;
    let cw = doc.content_w();
    let ny = doc.paragraph(
        MARGIN,
        y,
        "± es el diferencial de puntos mientras el jugador está en pista.",
        cw,
        Para::new().font(Font::BodyMedium).size(6.5).color(INK3),
    );
    let _ = ny;
    doc.y += 10.0;
}

fn draw_shot_list(
    doc: &mut PdfDoc,
    m: &Match,
    shots: &[&MatchEvent],
    idx: &HashMap<String, (Player, Side)>,
    zones: &[ZoneStat],
) {
    let mut zone_pct: HashMap<&str, Option<f64>> = HashMap::new();
    for z in zones {
        zone_pct.insert(z.zone.as_str(), z.pct);
    }
    let rows: Vec<TableRow> = shots
        .iter()
        .map(|s| {
            let s = *s;
            let para = s.parabola();
            let side = s.team.unwrap_or(Side::Home);
            let pname = idx.get(s.player_id()).map(|(p, _)| p.name.clone()).unwrap_or_else(|| s.player_id().to_string());
            let zp = zone_pct.get(s.zone()).copied().flatten();
            let made = s.outcome.as_deref() == Some("made");
            TableRow::new(vec![
                Cell::new(format!("Q{}", s.q)).font(Font::Display).size(8.0).color(INK3),
                Cell::new(format_clock(s.clock)).font(Font::BodyMedium).size(7.0).color(INK3),
                Cell::new(m.teams.get(side).short.clone()).prefix(Prefix::Team).team(side).font(Font::BodySemi).size(7.0),
                Cell::new(pname).font(Font::BodySemi).size(7.0),
                Cell::new(s.shot_type().to_string()).font(Font::Body).size(7.0),
                Cell::new(zone_label(s.zone()).to_string())
                    .prefix(Prefix::Zone)
                    .zone_color(hex(zone_fill_color(zp)))
                    .font(Font::Body)
                    .size(7.0),
                Cell::chip(
                    if made { format!("+{}", s.points()) } else { "Fallo".to_string() },
                    if made { ChipTone::Made } else { ChipTone::Miss },
                ),
                Cell::new(format!("{} m", fx(s.distance_m(), 1))).right().font(Font::Body).size(7.0),
                Cell::new(format!("{}%", js_round(para.xfg * 100.0))).right().font(Font::Body).size(7.0).color(INK3),
                Cell::new(format!("{} m", fx(para.apex_height_m, 2))).right().font(Font::Body).size(7.0),
                Cell::new(format!("{}°", js_round(para.entry_angle_deg))).right().font(Font::Body).size(7.0),
            ])
        })
        .collect();
    doc.table(
        &["Q", "Reloj", "Eq.", "Jugador", "Tipo", "Zona", "Res.", "Dist.", "xFG", "Apex", "Ángulo"],
        &rows,
        &[22.0, 38.0, 28.0, 108.0, 28.0, 100.0, 38.0, 38.0, 32.0, 38.0, 36.0],
        &TableOptions {
            align: Some(vec![
                Align::Left,
                Align::Left,
                Align::Left,
                Align::Left,
                Align::Left,
                Align::Left,
                Align::Left,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
            ]),
            font_size: 7.0,
            header_size: 6.2,
            row_h: 15.0,
            after: 12.0,
            ..Default::default()
        },
    );
}

struct CourtView {
    x0: f64,
    y0: f64,
    scale: f64,
}

fn court_x(v: &CourtView, x: f64) -> f64 {
    v.x0 + (x + COURT_HALF_WIDTH) * v.scale
}

fn court_y(v: &CourtView, z: f64) -> f64 {
    v.y0 + z * v.scale
}

fn z_arc(x: f64) -> f64 {
    HOOP_Z + (THREE_RADIUS * THREE_RADIUS - x * x).max(0.0).sqrt()
}

fn arc_points(x0: f64, x1: f64, steps: usize) -> Vec<(f64, f64)> {
    (0..=steps)
        .map(|i| {
            let x = x0 + ((x1 - x0) * i as f64) / steps as f64;
            (x, z_arc(x))
        })
        .collect()
}

fn zone_polygon(zone: &str) -> Vec<(f64, f64)> {
    let diag = THREE_RADIUS / std::f64::consts::SQRT_2;
    match zone {
        "paint_center" => vec![(-PAINT_HALF, 0.0), (PAINT_HALF, 0.0), (PAINT_HALF, PAINT_LEN), (-PAINT_HALF, PAINT_LEN)],
        "mid_center" => {
            let mut pts = vec![(-PAINT_HALF, PAINT_LEN)];
            pts.extend(arc_points(-PAINT_HALF, PAINT_HALF, 36));
            pts.push((PAINT_HALF, PAINT_LEN));
            pts
        }
        "wing_l_top" => {
            let mut pts = vec![(-CORNER_X, 0.0)];
            pts.extend(arc_points(-CORNER_X, -diag, 36));
            pts.push((-PAINT_HALF, HOOP_Z + PAINT_HALF));
            pts.push((-PAINT_HALF, 0.0));
            pts
        }
        "wing_l_mid" => {
            let mut pts = vec![(-diag, HOOP_Z + diag)];
            pts.extend(arc_points(-diag, -PAINT_HALF, 36));
            pts.push((-PAINT_HALF, HOOP_Z + PAINT_HALF));
            pts
        }
        "corner_l" => vec![
            (-COURT_HALF_WIDTH, 0.0),
            (-CORNER_X, 0.0),
            (-CORNER_X, corner_z()),
            (-COURT_HALF_WIDTH, corner_z()),
        ],
        "three_l" => {
            let mut pts = vec![(-COURT_HALF_WIDTH, corner_z())];
            pts.extend(arc_points(-CORNER_X, -PAINT_HALF, 36));
            pts.push((-PAINT_HALF, COURT_LENGTH));
            pts.push((-COURT_HALF_WIDTH, COURT_LENGTH));
            pts
        }
        "three_c" => {
            let mut pts = arc_points(-PAINT_HALF, PAINT_HALF, 36);
            pts.push((PAINT_HALF, COURT_LENGTH));
            pts.push((-PAINT_HALF, COURT_LENGTH));
            pts
        }
        "three_r" => {
            let mut pts = arc_points(PAINT_HALF, CORNER_X, 36);
            pts.push((COURT_HALF_WIDTH, corner_z()));
            pts.push((COURT_HALF_WIDTH, COURT_LENGTH));
            pts.push((PAINT_HALF, COURT_LENGTH));
            pts
        }
        "wing_r_top" => {
            let mut pts = vec![(CORNER_X, 0.0)];
            pts.extend(arc_points(CORNER_X, diag, 36));
            pts.push((PAINT_HALF, HOOP_Z + PAINT_HALF));
            pts.push((PAINT_HALF, 0.0));
            pts
        }
        "wing_r_mid" => {
            let mut pts = vec![(diag, HOOP_Z + diag)];
            pts.extend(arc_points(diag, PAINT_HALF, 36));
            pts.push((PAINT_HALF, HOOP_Z + PAINT_HALF));
            pts
        }
        _ => Vec::new(),
    }
}

fn court_zone_labels() -> &'static HashMap<&'static str, (f64, f64)> {
    static LABELS: OnceLock<HashMap<&'static str, (f64, f64)>> = OnceLock::new();
    LABELS.get_or_init(|| {
        const ZONE_IDS: [&str; 11] = [
            "paint_center",
            "wing_l_top",
            "wing_r_top",
            "wing_l_mid",
            "wing_r_mid",
            "mid_center",
            "corner_l",
            "corner_r",
            "three_l",
            "three_c",
            "three_r",
        ];
        let mut samples: HashMap<&'static str, Vec<(f64, f64)>> = ZONE_IDS.iter().map(|z| (*z, Vec::new())).collect();
        let cols = 180usize;
        let rows = 168usize;
        for row in 0..rows {
            let z = ((row as f64 + 0.5) / rows as f64) * COURT_LENGTH;
            for col in 0..cols {
                let x = -COURT_HALF_WIDTH + ((col as f64 + 0.5) / cols as f64) * 2.0 * COURT_HALF_WIDTH;
                let id = zone_id_at_court(x, z);
                if let Some(list) = samples.get_mut(id) {
                    list.push((x, z));
                }
            }
        }
        let mut out = HashMap::new();
        for id in ZONE_IDS {
            let pts = &samples[id];
            let mut cx = 0.0;
            let mut cz = 0.0;
            for p in pts {
                cx += p.0;
                cz += p.1;
            }
            cx /= pts.len() as f64;
            cz /= pts.len() as f64;
            let mut best = pts[0];
            let mut best_d = f64::INFINITY;
            for p in pts {
                let d = (p.0 - cx).powi(2) + (p.1 - cz).powi(2);
                if d < best_d {
                    best_d = d;
                    best = *p;
                }
            }
            out.insert(id, best);
        }
        out
    })
}

fn draw_zone_heat(doc: &mut PdfDoc, view: &CourtView, stats: &[ZoneStat], side: Side) {
    for z in stats {
        if z.attempted == 0 || z.pct.is_none() {
            continue;
        }
        let poly = zone_polygon(&z.zone);
        if poly.is_empty() {
            continue;
        }
        let pts: Vec<(f64, f64)> = poly
            .iter()
            .map(|(x, zz)| {
                let tx = if side == Side::Away { -*x } else { *x };
                let tz = if side == Side::Away { FULL_COURT_LENGTH - *zz } else { *zz };
                (court_x(view, tx), court_y(view, tz))
            })
            .collect();
        doc.polygon(&pts, Some(mix(PAPER2, hex(zone_fill_color(z.pct)), 0.47)), None, 1.0);
    }
}

fn draw_zone_labels(doc: &mut PdfDoc, view: &CourtView, stats: &[ZoneStat], side: Side) {
    for z in stats {
        if z.attempted == 0 || z.pct.is_none() {
            continue;
        }
        let Some(&(lx, lz)) = court_zone_labels().get(z.zone.as_str()) else {
            continue;
        };
        let tx = if side == Side::Away { -lx } else { lx };
        let tz = if side == Side::Away { FULL_COURT_LENGTH - lz } else { lz };
        let px = court_x(view, tx);
        let py = court_y(view, tz);
        let pct = z.pct.unwrap_or(0.0);
        let pct_text = format!("{}%", js_round(pct));
        let sub_text = format!("{}/{}", z.made, z.attempted);
        let w1 = doc.measure(&pct_text, 8.5, Font::DisplayBold, 0.0);
        let w2 = doc.measure(&sub_text, 5.5, Font::BodySemi, 0.0);
        let bw = w1.max(w2) + 7.0;
        let bh = 17.0;
        let fill = hex(zone_fill_color(z.pct));
        let fg = hex(zone_text_color(z.pct));
        let bx = px.max(view.x0 + bw / 2.0 + 1.0).min(view.x0 + 2.0 * COURT_HALF_WIDTH * view.scale - bw / 2.0 - 1.0);
        let by = py
            .max(view.y0 + bh / 2.0 + 1.0)
            .min(view.y0 + FULL_COURT_LENGTH * view.scale - bh / 2.0 - 1.0);
        doc.rect(bx - bw / 2.0, by - bh / 2.0, bw, bh, Some(fill), None, 0.0, 3.0);
        doc.text(bx, by - 8.2, &pct_text, Text::new().font(Font::DisplayBold).size(8.5).color(fg).align(Align::Center));
        doc.text(bx, by + 0.6, &sub_text, Text::new().font(Font::BodySemi).size(5.5).color(fg).align(Align::Center));
    }
}

fn draw_shots(doc: &mut PdfDoc, view: &CourtView, shots: &[&MatchEvent]) {
    for s in shots {
        let pos = shot_display_point(s);
        let px = court_x(view, pos.0);
        let py = court_y(view, pos.1);
        if s.outcome.as_deref() == Some("made") {
            doc.circle(px, py, 2.6, Some(MADE), Some(WHITE), 0.6);
        } else {
            doc.circle(px, py, 2.6, Some(WHITE), Some(MISS), 0.9);
            doc.line(px - 1.3, py - 1.3, px + 1.3, py + 1.3, MISS, 0.8, None);
            doc.line(px + 1.3, py - 1.3, px - 1.3, py + 1.3, MISS, 0.8, None);
        }
    }
}

fn draw_court(doc: &mut PdfDoc, view: &CourtView, shots: &[&MatchEvent], home_zones: &[ZoneStat], away_zones: &[ZoneStat]) {
    let x0 = view.x0;
    let y0 = view.y0;
    let scale = view.scale;
    let x = |v: f64| x0 + (v + COURT_HALF_WIDTH) * scale;
    let y = |v: f64| y0 + v * scale;
    let floor = PAPER2;
    let paint = mix(floor, INK, 0.07);
    doc.rect(x(-COURT_HALF_WIDTH), y(0.0), 2.0 * COURT_HALF_WIDTH * scale, FULL_COURT_LENGTH * scale, Some(floor), None, 0.0, 0.0);
    for end in [0, 1] {
        let base_z = if end == 0 { 0.0 } else { FULL_COURT_LENGTH };
        let dir = if end == 0 { 1.0 } else { -1.0 };
        let za = base_z;
        let zb = base_z + dir * PAINT_LEN;
        doc.rect(
            x(-PAINT_HALF),
            y(za.min(zb)),
            2.0 * PAINT_HALF * scale,
            (zb - za).abs() * scale,
            Some(paint),
            None,
            0.0,
            0.0,
        );
    }
    draw_zone_heat(doc, view, home_zones, Side::Home);
    draw_zone_heat(doc, view, away_zones, Side::Away);
    let lw = 0.9;
    doc.rect(
        x(-COURT_HALF_WIDTH),
        y(0.0),
        2.0 * COURT_HALF_WIDTH * scale,
        FULL_COURT_LENGTH * scale,
        None,
        Some(INK),
        lw,
        0.0,
    );
    doc.line(x(-COURT_HALF_WIDTH), y(COURT_LENGTH), x(COURT_HALF_WIDTH), y(COURT_LENGTH), INK, lw, None);
    doc.circle(x(0.0), y(COURT_LENGTH), 1.8 * scale, None, Some(INK), lw);
    for end in [0, 1] {
        let base_z = if end == 0 { 0.0 } else { FULL_COURT_LENGTH };
        let dir = if end == 0 { 1.0 } else { -1.0 };
        let z_at = |o: f64| base_z + dir * o;
        doc.rect(
            x(-PAINT_HALF),
            y(z_at(0.0).min(z_at(PAINT_LEN))),
            2.0 * PAINT_HALF * scale,
            PAINT_LEN * scale,
            None,
            Some(INK),
            lw,
            0.0,
        );
        doc.circle(x(0.0), y(z_at(PAINT_LEN)), 1.8 * scale, None, Some(INK), lw);
        doc.line(x(-CORNER_X), y(z_at(0.0)), x(-CORNER_X), y(z_at(corner_z())), INK, lw, None);
        doc.line(x(CORNER_X), y(z_at(0.0)), x(CORNER_X), y(z_at(corner_z())), INK, lw, None);
        let arc: Vec<(f64, f64)> = (0..=48)
            .map(|i| {
                let xx = -CORNER_X + (2.0 * CORNER_X * i as f64) / 48.0;
                let zz = z_at(HOOP_Z + (THREE_RADIUS * THREE_RADIUS - xx * xx).max(0.0).sqrt());
                (x(xx), y(zz))
            })
            .collect();
        doc.polyline(&arc, INK, lw, false);
        let ra: Vec<(f64, f64)> = (0..=20)
            .map(|i| {
                let xx = -1.25 + (2.5 * i as f64) / 20.0;
                let zz = z_at(HOOP_Z + (1.25 * 1.25 - xx * xx).max(0.0).sqrt());
                (x(xx), y(zz))
            })
            .collect();
        doc.polyline(&ra, INK, 0.8, false);
        doc.line(x(-0.9), y(z_at(1.2)), x(0.9), y(z_at(1.2)), INK3, 1.1, None);
        doc.circle(x(HOOP_X), y(z_at(HOOP_Z)), RIM_RADIUS_M * scale, None, Some(RIM), 1.2);
    }
    draw_zone_labels(doc, view, home_zones, Side::Home);
    draw_zone_labels(doc, view, away_zones, Side::Away);
    draw_shots(doc, view, shots);
}

fn draw_court_card(
    doc: &mut PdfDoc,
    x: f64,
    y: f64,
    w: f64,
    shots: &[&MatchEvent],
    home_zones: &[ZoneStat],
    away_zones: &[ZoneStat],
) -> f64 {
    let pad = 8.0;
    let scale = (w - 2.0 * pad) / (2.0 * COURT_HALF_WIDTH);
    let court_h = FULL_COURT_LENGTH * scale;
    let card_h = court_h + 2.0 * pad;
    doc.rect(x, y, w, card_h, Some(SURFACE), Some(RULE), 0.8, 3.0);
    let view = CourtView { x0: x + pad, y0: y + pad, scale };
    draw_court(doc, &view, shots, home_zones, away_zones);
    card_h
}

fn draw_court_legend(doc: &mut PdfDoc, x: f64, y: f64, m: &Match) {
    let size = 6.5;
    let mut cx = x;
    doc.circle(cx + 2.5, y + 3.5, 2.5, Some(MADE), Some(WHITE), 0.5);
    doc.text(cx + 8.0, y, "Anotado", Text::new().font(Font::BodyMedium).size(size).color(INK2));
    cx += 8.0 + doc.measure("Anotado", size, Font::BodyMedium, 0.0) + 12.0;
    doc.circle(cx + 2.5, y + 3.5, 2.5, Some(WHITE), Some(MISS), 0.8);
    doc.line(cx + 1.2, y + 2.2, cx + 3.8, y + 4.8, MISS, 0.7, None);
    doc.line(cx + 3.8, y + 2.2, cx + 1.2, y + 4.8, MISS, 0.7, None);
    doc.text(cx + 8.0, y, "Fallado", Text::new().font(Font::BodyMedium).size(size).color(INK2));
    let y2 = y + 12.0;
    let mut cx2 = x;
    doc.circle(cx2 + 2.5, y2 + 3.5, 2.5, Some(HOME), None, 1.0);
    let home_label = format!("Aro {}", m.teams.home.short);
    doc.text(cx2 + 8.0, y2, &home_label, Text::new().font(Font::BodyMedium).size(size).color(INK2));
    cx2 += 8.0 + doc.measure(&home_label, size, Font::BodyMedium, 0.0) + 12.0;
    doc.circle(cx2 + 2.5, y2 + 3.5, 2.5, Some(AWAY), None, 1.0);
    doc.text(cx2 + 8.0, y2, &format!("Aro {}", m.teams.away.short), Text::new().font(Font::BodyMedium).size(size).color(INK2));
}

fn draw_profile(doc: &mut PdfDoc, x: f64, y: f64, w: f64, profile: &[ProfileRow]) -> f64 {
    let mut cy = y;
    for row in profile {
        doc.text(x, cy, &row.label, Text::new().font(Font::BodySemi).size(7.5).color(INK));
        doc.text(
            x + w,
            cy + 0.5,
            &format!("{}/{}, {}", row.made, row.attempts, fmt_pct(row.pct, 0)),
            Text::new().font(Font::BodyMedium).size(6.8).color(INK3).align(Align::Right),
        );
        let track_y = cy + 12.0;
        doc.rect(x, track_y, w, 4.0, Some(PAPER2), None, 1.0, 0.0);
        if let Some(p) = row.pct {
            if p > 0.0 {
                let fill_w = (p.clamp(0.0, 100.0) / 100.0) * w;
                doc.rect(x, track_y, fill_w, 4.0, Some(if p >= 50.0 { MADE } else { MISS }), None, 1.0, 0.0);
            }
        }
        if let Some(xfg) = row.xfg {
            let mx = x + (xfg.clamp(0.0, 100.0) / 100.0) * w;
            doc.line(mx, track_y - 3.0, mx, track_y + 7.0, INK2, 1.5, None);
        }
        cy += 26.0;
    }
    cy
}

fn draw_quarter_heading(doc: &mut PdfDoc, q: i64, count: usize, cont: bool) {
    doc.ensure(64.0);
    let y = doc.y;
    doc.text(
        MARGIN,
        y,
        &format!("{}º cuarto{}", q, if cont { " (cont.)" } else { "" }),
        Text::new().font(Font::Display).size(14.0).color(INK).tracking(0.1),
    );
    doc.text(
        PAGE_W - MARGIN,
        y + 4.0,
        &format!("{} acciones", count),
        Text::new().font(Font::BodyMedium).size(7.0).color(INK3).align(Align::Right),
    );
    doc.y += 17.0;
    let ly = doc.y;
    doc.line(MARGIN, ly, PAGE_W - MARGIN, ly, INK, 1.5, None);
    doc.y += 6.0;
}

#[allow(clippy::too_many_arguments)]
fn draw_play_row(
    doc: &mut PdfDoc,
    ev: &MatchEvent,
    d: &(String, String, &'static str),
    row_h: f64,
    title_lines: &[String],
    sub_lines: &[String],
) {
    let y = doc.y;
    doc.text(MARGIN, y + 2.0, &format_clock(ev.clock), Text::new().font(Font::BodyMedium).size(7.0).color(INK3));
    let mark_x = MARGIN + 38.0;
    let mark_y = y + 7.0;
    match d.2 {
        "made" => {
            doc.circle(mark_x, mark_y, 2.6, Some(MADE), None, 1.0);
        }
        "miss" => {
            doc.circle(mark_x, mark_y, 2.6, Some(WHITE), Some(MISS), 0.9);
            doc.line(mark_x - 1.3, mark_y - 1.3, mark_x + 1.3, mark_y + 1.3, MISS, 0.8, None);
            doc.line(mark_x + 1.3, mark_y - 1.3, mark_x - 1.3, mark_y + 1.3, MISS, 0.8, None);
        }
        _ => {
            doc.circle(mark_x, mark_y, 2.2, Some(RULE2), None, 1.0);
        }
    }
    if let Some(team) = ev.team {
        doc.circle(MARGIN + 48.0, mark_y, 2.2, Some(if team == Side::Home { HOME } else { AWAY }), None, 1.0);
    }
    let main_x = MARGIN + 56.0;
    for (i, line) in title_lines.iter().enumerate() {
        doc.text(main_x, y + 1.0 + i as f64 * 9.5, line, Text::new().font(Font::BodySemi).size(8.0).color(INK));
    }
    let sub_top = y + 1.0 + title_lines.len() as f64 * 9.5;
    for (i, line) in sub_lines.iter().enumerate() {
        doc.text(main_x, sub_top + i as f64 * 8.2, line, Text::new().font(Font::BodyMedium).size(6.8).color(INK3));
    }
    let chips_right = PAGE_W - MARGIN - 42.0;
    let mut chip_x = chips_right;
    if ev.event_type == "shot" {
        let made = ev.outcome.as_deref() == Some("made");
        let result_label = if made { format!("+{}", ev.points()) } else { "Fallo".to_string() };
        let result_tone = if made { ChipTone::Made } else { ChipTone::Miss };
        let w = draw_chip(doc, chip_x, y + 2.0, &result_label, result_tone, PAPER, Align::Right);
        chip_x -= w + 4.0;
        let flags = ev.flags();
        let flag: Option<(&str, ChipTone)> = if flags.clutch {
            Some(("Clutch", ChipTone::Brand))
        } else if flags.fast_break {
            Some(("Transición", ChipTone::Neutral))
        } else if flags.second_chance {
            Some(("2ª op.", ChipTone::Neutral))
        } else {
            None
        };
        if let Some((label, tone)) = flag {
            draw_chip(doc, chip_x, y + 2.0, label, tone, PAPER, Align::Right);
        }
    } else if ev.event_type == "action" {
        let kind = ev.kind.as_deref().unwrap_or("");
        let label = action_kind_label(kind);
        let tone = if kind == "bloqueo_directo" {
            ChipTone::Gold
        } else if kind == "ataque" {
            ChipTone::Brand
        } else {
            ChipTone::Neutral
        };
        draw_chip(doc, chip_x, y + 2.0, label, tone, PAPER, Align::Right);
    }
    let score = ev.score();
    doc.text(
        PAGE_W - MARGIN,
        y + 1.0,
        &format!("{}–{}", score.home, score.away),
        Text::new().font(Font::Display).size(10.0).color(INK).align(Align::Right),
    );
    let ly = y + row_h;
    doc.line(MARGIN, ly, PAGE_W - MARGIN, ly, RULE, 0.6, None);
}

pub struct PdfExport {
    pub filename: String,
    pub content: Vec<u8>,
}

pub fn build_match_report_pdf(m: &Match, events: &[MatchEvent], meta: Option<&Value>, today: &str) -> PdfExport {
    let mut doc = PdfDoc::new("Informe de partido");
    let shots: Vec<&MatchEvent> = events.iter().filter(|e| e.is_shot()).collect();
    let (hs, as_) = compute_both_team_stats(events);
    let h = &hs;
    let a = &as_;
    let players = compute_player_stats(events, m);
    let quarters = compute_quarter_stats(events, m.quarters);
    let zones = compute_zone_stats(&shots);
    let profile = compute_shot_profile(&shots);
    let streaks = compute_streaks(events, m);
    let idx = player_index(m);
    let home_name = team_label(m, Side::Home);
    let away_name = team_label(m, Side::Away);
    let date_str = date_label(m);

    // ── Page 1: cover, scoreboard, KPIs, quarters, keys, top players ─────────
    let report_title = format!("{} vs {}", home_name, away_name);
    let report_title_size = fit_font_size(&report_title, doc.content_w(), Font::DisplayBold, 26.0, 16.0, 0.2);
    let y = doc.y;
    doc.text(
        MARGIN,
        y,
        &report_title,
        Text::new().font(Font::DisplayBold).size(report_title_size).color(INK).tracking(0.2),
    );
    doc.y += report_title_size + 5.0;
    let meta_line = [m.competition.as_str(), date_str.as_str(), m.venue.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    let y = doc.y;
    let meta_shown = doc.ellipsize(&meta_line, doc.content_w(), 8.5, Font::BodyMedium, 0.0);
    doc.text(MARGIN, y, &meta_shown, Text::new().font(Font::BodyMedium).size(8.5).color(INK3));
    doc.y += 16.0;

    draw_scoreboard(&mut doc, m, &home_name, &away_name);

    let dual = vec![
        DualKpi {
            label: "TC%".into(),
            home: fmt_pct(h.fg.pct, 1),
            away: fmt_pct(a.fg.pct, 1),
            home_pct: h.fg.pct,
            away_pct: a.fg.pct,
            sub: format!("{}/{} y {}/{}", h.fg.m, h.fg.a, a.fg.m, a.fg.a),
        },
        DualKpi {
            label: "T2%".into(),
            home: fmt_pct(h.two.pct, 1),
            away: fmt_pct(a.two.pct, 1),
            home_pct: h.two.pct,
            away_pct: a.two.pct,
            sub: format!("{}/{} y {}/{}", h.two.m, h.two.a, a.two.m, a.two.a),
        },
        DualKpi {
            label: "T3%".into(),
            home: fmt_pct(h.three.pct, 1),
            away: fmt_pct(a.three.pct, 1),
            home_pct: h.three.pct,
            away_pct: a.three.pct,
            sub: format!("{}/{} y {}/{}", h.three.m, h.three.a, a.three.m, a.three.a),
        },
        DualKpi {
            label: "TL%".into(),
            home: fmt_pct(h.ft.pct, 1),
            away: fmt_pct(a.ft.pct, 1),
            home_pct: h.ft.pct,
            away_pct: a.ft.pct,
            sub: format!("{}/{} y {}/{}", h.ft.m, h.ft.a, a.ft.m, a.ft.a),
        },
        DualKpi {
            label: "eFG%".into(),
            home: fmt_pct(h.efg_pct, 1),
            away: fmt_pct(a.efg_pct, 1),
            home_pct: h.efg_pct,
            away_pct: a.efg_pct,
            sub: "Tiro de campo efectivo".into(),
        },
        DualKpi {
            label: "TS%".into(),
            home: fmt_pct(h.ts_pct, 1),
            away: fmt_pct(a.ts_pct, 1),
            home_pct: h.ts_pct,
            away_pct: a.ts_pct,
            sub: "Tiro verdadero".into(),
        },
    ];
    let y = doc.y;
    draw_dual_kpi_grid(&mut doc, &dual, y);
    doc.y += 62.0 + 12.0;

    doc.ensure(80.0);
    let sub = format!("{} tiros · {} eventos", shots.len(), events.len());
    doc.section_title("Parciales por cuarto", Some(&sub));
    let mut quarter_rows: Vec<TableRow> = quarters
        .iter()
        .map(|q| {
            TableRow::new(vec![
                Cell::new(format!("Q{}", q.q)).font(Font::Display).size(9.0).color(INK),
                Cell::new(q.home.points.to_string()).right().font(Font::BodySemi).size(8.0).color(HOME),
                Cell::new(q.away.points.to_string()).right().font(Font::BodySemi).size(8.0).color(AWAY),
            ])
        })
        .collect();
    quarter_rows.push(
        TableRow::new(vec![
            Cell::new("Total").font(Font::Display).size(9.0).color(INK),
            Cell::new(m.final_score.home.to_string()).right().font(Font::BodyBold).size(8.0).color(HOME),
            Cell::new(m.final_score.away.to_string()).right().font(Font::BodyBold).size(8.0).color(AWAY),
        ])
        .total(),
    );
    doc.table(
        &["Cuarto", &home_name, &away_name],
        &quarter_rows,
        &[140.0, 187.0, 188.0],
        &TableOptions {
            align: Some(vec![Align::Left, Align::Right, Align::Right]),
            font_size: 8.0,
            row_h: 15.0,
            after: 10.0,
            ..Default::default()
        },
    );

    doc.ensure(100.0);
    doc.section_title("Claves del partido", None);
    let max_run = streaks.max_run.as_ref();
    let mut best_streak: Option<(Side, TeamMakeStreak)> = None;
    for side in [Side::Home, Side::Away] {
        if let Some(Some(st)) = streaks.team_make_streaks.get(side.as_str()) {
            let take = match &best_streak {
                None => true,
                Some((_, b)) => st.count > b.count,
            };
            if take {
                best_streak = Some((side, st.clone()));
            }
        }
    }
    let longest_drought = streaks.droughts.first();
    let home_big = streaks.biggest_lead.get("home").cloned().unwrap_or_default();
    let away_big = streaks.biggest_lead.get("away").cloned().unwrap_or_default();
    let big_side = if home_big.lead >= away_big.lead { Side::Home } else { Side::Away };
    let big = if big_side == Side::Home { &home_big } else { &away_big };
    let clutch_home = streaks.clutch.get("home").cloned().unwrap_or_default();
    let clutch_away = streaks.clutch.get("away").cloned().unwrap_or_default();
    let keys = vec![
        Kpi {
            label: "Mayor racha (parcial)".into(),
            value: max_run.map(|r| format!("{}-0", r.points)).unwrap_or_else(|| "–".into()),
            sub: max_run.map(|r| {
                format!(
                    "{}, Q{}, {}–{}",
                    team_label(m, r.team),
                    r.q,
                    format_clock(r.start_clock),
                    format_clock(r.end_clock)
                )
            }),
            accent: true,
        },
        Kpi {
            label: "Mayor ventaja".into(),
            value: format!("+{}", big.lead),
            sub: Some(format!(
                "{}, Q{} ({}–{})",
                m.teams.get(big_side).short,
                big.q,
                big.score.home,
                big.score.away
            )),
            accent: false,
        },
        Kpi {
            label: "Cambios de liderato".into(),
            value: streaks.lead_changes.len().to_string(),
            sub: Some(format!("{} empates durante el partido", streaks.ties)),
            accent: false,
        },
        Kpi {
            label: "Mejor racha de aciertos".into(),
            value: best_streak
                .as_ref()
                .map(|(_, st)| format!("{} seguidos", st.count))
                .unwrap_or_else(|| "–".into()),
            sub: best_streak
                .as_ref()
                .map(|(side, st)| format!("{}, Q{}", m.teams.get(*side).short, st.q)),
            accent: false,
        },
        Kpi {
            label: "Sequía más larga".into(),
            value: longest_drought
                .map(|d| format_minutes(d.duration_s as f64))
                .unwrap_or_else(|| "–".into()),
            sub: longest_drought.map(|d| format!("{} sin anotar, Q{}", m.teams.get(d.team).short, d.q)),
            accent: false,
        },
        Kpi {
            label: "Clutch (últimos 5')".into(),
            value: format!(
                "{}/{} y {}/{}",
                clutch_home.fgm, clutch_home.fga, clutch_away.fgm, clutch_away.fga
            ),
            sub: Some(format!(
                "{} {}, {} {}",
                m.teams.home.short,
                fmt_pct(clutch_home.pct, 0),
                m.teams.away.short,
                fmt_pct(clutch_away.pct, 0)
            )),
            accent: false,
        },
    ];
    let y = doc.y;
    draw_kpi_grid(&mut doc, &keys, y, 56.0, 14.0);
    doc.y += 56.0 + 12.0;

    doc.ensure(80.0);
    doc.section_title("Mejores jugadores", Some("Top 5 por equipo según puntos"));
    let mut top_players: Vec<&PlayerStats> = Vec::new();
    for side in [Side::Home, Side::Away] {
        let mut ps: Vec<&PlayerStats> = players.iter().filter(|p| p.team == side).collect();
        ps.sort_by(|x, y| y.points.cmp(&x.points).then(y.rebounds.total.cmp(&x.rebounds.total)));
        top_players.extend(ps.into_iter().take(5));
    }
    let top_rows: Vec<TableRow> = top_players
        .iter()
        .map(|p| {
            let mut name_cell = Cell::new(p.name.clone()).font(Font::BodySemi).size(7.5);
            if p.number != 0 {
                name_cell = name_cell.jersey(p.number.to_string());
            }
            TableRow::new(vec![
                Cell::new(m.teams.get(p.team).short.clone()).prefix(Prefix::Team).team(p.team).font(Font::BodySemi).size(7.5),
                name_cell,
                Cell::new(p.points.to_string()).right().font(Font::BodyBold).size(7.5),
                Cell::new(format!("{}/{}", p.fg.m, p.fg.a)).right().font(Font::Body).size(7.5),
                Cell::new(format!("{}/{}", p.three.m, p.three.a)).right().font(Font::Body).size(7.5),
                Cell::new(format!("{}/{}", p.ft.m, p.ft.a)).right().font(Font::Body).size(7.5),
                Cell::new(p.rebounds.total.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(p.assists.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(p.steals.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(p.blocks.to_string()).right().font(Font::Body).size(7.5),
                Cell::new(signed(p.plus_minus))
                    .right()
                    .font(Font::BodySemi)
                    .size(7.5)
                    .color(if p.plus_minus >= 0 { MADE } else { MISS }),
            ])
        })
        .collect();
    doc.table(
        &["Equipo", "Jugador", "PTS", "TC", "T3", "TL", "REB", "AST", "ROB", "TAP", "±"],
        &top_rows,
        &[42.0, 150.0, 34.0, 40.0, 40.0, 40.0, 34.0, 34.0, 34.0, 34.0, 34.0],
        &TableOptions {
            align: Some(vec![
                Align::Left,
                Align::Left,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
            ]),
            font_size: 7.5,
            row_h: 15.0,
            after: 8.0,
            ..Default::default()
        },
    );

    // ── Page 2: team comparison + quarter breakdown ──────────────────────────
    doc.add_page();
    let cmp_title_y = doc.y;
    doc.section_title("Comparativa de equipos", None);
    draw_team_legend(&mut doc, m, PAGE_W - MARGIN, cmp_title_y + 5.0);
    draw_comparison_table(&mut doc, &comparison_rows(h, a), &m.teams.home.short, &m.teams.away.short);

    doc.ensure(80.0);
    doc.section_title("Por cuarto", Some("Parciales y estadísticas por periodo"));
    draw_quarter_table(&mut doc, &quarters, m);

    // ── Page 3: shot chart + zones + profile ─────────────────────────────────
    doc.add_page();
    doc.section_title("Mapa de tiro", Some("Pista completa 15 × 28 m · cada equipo en su aro"));
    let left_w = 250.0;
    let gap = 14.0;
    let right_x = MARGIN + left_w + gap;
    let right_w = doc.content_w() - left_w - gap;
    let map_top = doc.y;
    let home_shots: Vec<&MatchEvent> = shots.iter().copied().filter(|s| s.team == Some(Side::Home)).collect();
    let away_shots: Vec<&MatchEvent> = shots.iter().copied().filter(|s| s.team == Some(Side::Away)).collect();
    let home_zones = compute_zone_stats(&home_shots);
    let away_zones = compute_zone_stats(&away_shots);
    let card_h = draw_court_card(&mut doc, MARGIN, map_top, left_w, &shots, &home_zones, &away_zones);
    draw_court_legend(&mut doc, MARGIN, map_top + card_h + 6.0, m);
    let left_bottom = map_top + card_h + 6.0 + 24.0;

    let mut ry = doc.sub_title(right_x, map_top, right_w, "Porcentaje por zona", Some(&format!("{} tiros", shots.len())));
    doc.y = ry;
    let mut zone_stats_sorted: Vec<&ZoneStat> = zones.iter().filter(|z| z.attempted > 0).collect();
    zone_stats_sorted.sort_by(|x, y| y.attempted.cmp(&x.attempted));
    let zone_rows: Vec<TableRow> = zone_stats_sorted
        .iter()
        .map(|z| {
            TableRow::new(vec![
                Cell::new(z.label.clone())
                    .prefix(Prefix::Zone)
                    .zone_color(hex(zone_fill_color(z.pct)))
                    .font(Font::BodySemi)
                    .size(7.0),
                Cell::new(format!("{}/{}", z.made, z.attempted)).right().font(Font::Body).size(7.0),
                Cell::new(fmt_pct(z.pct, 0)).right().font(Font::BodyBold).size(7.0),
                Cell::new(fmt_pct(z.xfg, 0)).right().font(Font::Body).size(7.0).color(INK3),
                Cell::new(signed_1(z.above_expected))
                    .right()
                    .font(Font::BodySemi)
                    .size(7.0)
                    .color(if z.above_expected >= 0.0 { MADE } else { MISS }),
            ])
        })
        .collect();
    if !zone_rows.is_empty() {
        doc.table(
            &["Zona", "TCA", "TC%", "xFG%", "+/-"],
            &zone_rows,
            &[95.0, 38.0, 38.0, 38.0, 40.0],
            &TableOptions {
                x0: right_x,
                max_width: Some(right_w),
                align: Some(vec![Align::Left, Align::Right, Align::Right, Align::Right, Align::Right]),
                font_size: 7.0,
                header_size: 6.2,
                row_h: 14.0,
                after: 12.0,
                ..Default::default()
            },
        );
    } else {
        let yy = doc.y;
        doc.text(right_x, yy, "Sin tiros.", Text::new().font(Font::BodyMedium).size(7.0).color(INK3));
        doc.y += 16.0;
    }
    let yy = doc.y;
    ry = doc.sub_title(right_x, yy, right_w, "Perfil de tiro", Some("TC real vs esperado"));
    ry = draw_profile(&mut doc, right_x, ry, right_w, &profile);
    ry = doc.paragraph(
        right_x,
        ry + 2.0,
        "La marca vertical indica el porcentaje esperado (xFG) según zona y tipo de tiro.",
        right_w,
        Para::new().font(Font::BodyMedium).size(6.5).color(INK3).line_height(1.35),
    );
    let play_types = compute_play_type_stats(&shots);
    if !play_types.is_empty() {
        ry = doc.sub_title(right_x, ry + 8.0, right_w, "Tipo de jugada", Some("Tiros de campo"));
        doc.y = ry;
        let pt_rows: Vec<TableRow> = play_types
            .iter()
            .map(|pt| {
                TableRow::new(vec![
                    Cell::new(pt.play_type.clone()).font(Font::BodySemi).size(7.0),
                    Cell::new(format!("{}%", js_round(pt.frequency))).right().font(Font::Body).size(7.0),
                    Cell::new(format!("{}/{}", pt.made, pt.attempts)).right().font(Font::Body).size(7.0),
                    Cell::new(fmt_pct(pt.pct, 0)).right().font(Font::BodyBold).size(7.0),
                    Cell::new(pt.ppp.map(|v| fx(v, 2)).unwrap_or_else(|| "–".into())).right().font(Font::Body).size(7.0),
                ])
            })
            .collect();
        doc.table(
            &["Jugada", "Frec.", "TCA", "TC%", "PPP"],
            &pt_rows,
            &[95.0, 38.0, 38.0, 38.0, 40.0],
            &TableOptions {
                x0: right_x,
                max_width: Some(right_w),
                align: Some(vec![Align::Left, Align::Right, Align::Right, Align::Right, Align::Right]),
                font_size: 7.0,
                header_size: 6.2,
                row_h: 14.0,
                after: 8.0,
                ..Default::default()
            },
        );
        ry = doc.y;
    }
    doc.y = left_bottom.max(ry) + 8.0;

    // ── Page 4: box score ────────────────────────────────────────────────────
    doc.add_page();
    doc.section_title("Box score", Some("Minutos, anotación, rebotes y ±"));
    draw_box_score(&mut doc, m, &players, (h, a));

    // ── Page 5+: full shot list + notes ──────────────────────────────────────
    doc.add_page();
    doc.section_title("Listado completo de tiros", Some(&format!("{} tiros", shots.len())));
    draw_shot_list(&mut doc, m, &shots, &idx, &zones);

    doc.ensure(60.0);
    doc.section_title("Notas", None);
    let meta_notes: Vec<String> = meta
        .and_then(|v| v.get("notes"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let base_notes: Vec<String> = if !meta_notes.is_empty() {
        meta_notes
    } else {
        vec![
            "Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado.".to_string(),
            "El equipo, el jugador, el tipo de jugada y los tiros libres se asignan en la revisión.".to_string(),
        ]
    };
    let partial = meta.and_then(|v| v.get("partial")).and_then(|v| v.as_bool()).unwrap_or(false);
    let downscaled = meta.and_then(|v| v.get("downscaled")).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut notes = base_notes;
    if partial {
        notes.push("Datos parciales: el análisis del partido aún no ha terminado.".to_string());
    }
    if downscaled {
        if let Some(ws) = meta.and_then(|v| v.get("workSize")) {
            let ww = ws.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let wh = ws.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let video = meta.and_then(|v| v.get("video"));
            let vw = video.and_then(|v| v.get("width")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let vh = video.and_then(|v| v.get("height")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            notes.push(format!(
                "Vídeo original {}×{}; analizado a {}×{} para acelerar el proceso.",
                vw as i64, vh as i64, ww as i64, wh as i64
            ));
        }
    }
    notes.push(format!("Generado por ShotCoach el {}.", today));
    let notes: Vec<String> = notes.into_iter().filter(|n| !n.is_empty()).collect();
    for note in notes {
        doc.ensure(16.0);
        let y = doc.y;
        doc.circle(MARGIN + 2.0, y + 3.5, 1.2, Some(BRAND), None, 1.0);
        let cw = doc.content_w() - 8.0;
        doc.y = doc.paragraph(
            MARGIN + 8.0,
            y,
            &note,
            cw,
            Para::new().font(Font::BodyMedium).size(7.2).color(INK3).line_height(1.4),
        ) + 3.0;
    }

    let footer = format!("ShotCoach · {} vs {} · {}", home_name, away_name, date_str);
    PdfExport {
        filename: format!("{}-informe.pdf", slug_for(m)),
        content: doc.finish(&footer),
    }
}

pub fn build_actions_pdf(
    m: &Match,
    events: &[MatchEvent],
    title: Option<&str>,
    meta: Option<&Value>,
) -> PdfExport {
    let mut doc = PdfDoc::new("Play by play");
    let home_name = team_label(m, Side::Home);
    let away_name = team_label(m, Side::Away);
    let date_str = date_label(m);
    let actions_title = match title {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => format!("{} vs {}", home_name, away_name),
    };
    let actions_title_size = fit_font_size(&actions_title, doc.content_w(), Font::DisplayBold, 24.0, 15.0, 0.2);
    let y = doc.y;
    doc.text(
        MARGIN,
        y,
        &actions_title,
        Text::new().font(Font::DisplayBold).size(actions_title_size).color(INK).tracking(0.2),
    );
    doc.y += actions_title_size + 5.0;
    let meta_line = [m.competition.as_str(), date_str.as_str(), m.venue.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    let y = doc.y;
    let meta_shown = doc.ellipsize(&meta_line, doc.content_w(), 8.5, Font::BodyMedium, 0.0);
    doc.text(MARGIN, y, &meta_shown, Text::new().font(Font::BodyMedium).size(8.5).color(INK3));
    doc.y += 15.0;
    let y = doc.y;
    doc.text(MARGIN, y, &format!("{} acciones", events.len()), Text::new().font(Font::BodySemi).size(8.5).color(INK));
    let q_count: usize = {
        let mut qs: Vec<i64> = events.iter().map(|e| e.q).collect();
        qs.sort_unstable();
        qs.dedup();
        qs.len()
    };
    doc.text(
        PAGE_W - MARGIN,
        y + 0.5,
        &format!("{} {}", q_count, if q_count == 1 { "cuarto" } else { "cuartos" }),
        Text::new().font(Font::BodyMedium).size(7.2).color(INK3).align(Align::Right),
    );
    doc.y += 14.0;
    let y = doc.y;
    doc.line(MARGIN, y, PAGE_W - MARGIN, y, INK, 1.5, None);
    doc.y += 12.0;

    if events.is_empty() {
        let y = doc.y;
        doc.text(MARGIN, y, "Sin acciones con estos filtros.", Text::new().font(Font::BodyMedium).size(8.0).color(INK3));
        doc.y += 16.0;
    } else {
        let mut by_quarter: Vec<(i64, Vec<&MatchEvent>)> = Vec::new();
        for ev in events {
            if let Some((_, list)) = by_quarter.iter_mut().find(|(q, _)| *q == ev.q) {
                list.push(ev);
            } else {
                by_quarter.push((ev.q, vec![ev]));
            }
        }
        by_quarter.sort_by_key(|(q, _)| *q);
        let idx = player_index(m);
        for (q, list) in &by_quarter {
            draw_quarter_heading(&mut doc, *q, list.len(), false);
            for ev in list {
                let d = event_line(ev, m, &idx);
                let main_w = doc.content_w() - 56.0 - 110.0;
                let title_lines = doc.wrap_text(&d.0, main_w, 8.0, Font::BodySemi, 0.0);
                let sub_lines = if d.1.is_empty() {
                    Vec::new()
                } else {
                    doc.wrap_text(&d.1, main_w, 6.8, Font::BodyMedium, 0.0)
                };
                let row_h = 20.0f64
                    .max(6.0 + title_lines.len() as f64 * 9.5 + sub_lines.len() as f64 * 8.2 + 5.0);
                if doc.y + row_h > PAGE_H - MARGIN - FOOTER_H {
                    doc.add_page();
                    draw_quarter_heading(&mut doc, *q, list.len(), true);
                }
                draw_play_row(&mut doc, ev, &d, row_h, &title_lines, &sub_lines);
                doc.y += row_h;
            }
            doc.y += 8.0;
        }
    }

    let partial = meta.and_then(|v| v.get("partial")).and_then(|v| v.as_bool()).unwrap_or(false);
    if partial {
        doc.ensure(20.0);
        let y = doc.y;
        let cw = doc.content_w();
        let _ = doc.paragraph(
            MARGIN,
            y + 4.0,
            "Datos parciales: el análisis del partido aún no ha terminado.",
            cw,
            Para::new().font(Font::BodyMedium).size(7.2).color(INK3),
        );
        doc.y += 16.0;
    }

    let footer = format!("ShotCoach · {} vs {} · {}", home_name, away_name, date_str);
    PdfExport {
        filename: format!("{}-acciones.pdf", slug_for(m)),
        content: doc.finish(&footer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn make_match() -> Match {
        serde_json::from_value(json!({
            "id": "test-match",
            "date": "2026-12-14",
            "competition": "Liga EBA",
            "venue": "Pabellón de prueba",
            "quarterSeconds": 600,
            "quarters": 4,
            "status": "final",
            "teams": {
                "home": {
                    "id": "home", "name": "CB Prat", "short": "PRA", "color": "#0054a6", "coach": "",
                    "roster": [
                        {"id": "home-1", "number": 7, "name": "Juan Pérez", "position": "Base", "starter": true, "heightM": 1.85},
                        {"id": "home-2", "number": 10, "name": "Marc Soler", "position": "Alero", "starter": true, "heightM": 1.95}
                    ]
                },
                "away": {
                    "id": "away", "name": "CB L'Hospitalet", "short": "HOS", "color": "#3f4a56", "coach": "",
                    "roster": [
                        {"id": "away-1", "number": 4, "name": "Pau Vidal", "position": "Pívot", "starter": true, "heightM": 2.02}
                    ]
                }
            },
            "starters": {"home": ["home-1", "home-2"], "away": ["away-1"]},
            "finalScore": {"home": 3, "away": 0},
            "quarterScores": [{"q": 1, "home": 3, "away": 0}]
        }))
        .unwrap()
    }

    fn shot_json() -> Value {
        json!({
            "id": "s-001", "type": "shot", "t": 10, "tEnd": 11.2, "q": 1, "clock": 590,
            "team": "home", "player": "home-1", "outcome": "made", "points": 3,
            "shotType": "3P", "zone": "three_c", "u": 0.5, "v": 0.6, "distanceM": 7.1,
            "playType": "Transición",
            "parabola": {
                "releaseHeightM": 2.1, "apexHeightM": 4.6, "apexDistanceM": 3.9,
                "entryAngleDeg": 45, "releaseAngleDeg": 52, "flightTimeS": 1.2,
                "arcType": "normal", "targetDistanceM": 7.1, "xfg": 0.35
            },
            "flags": {"fastBreak": false, "secondChance": false, "offTurnover": false, "clutch": false},
            "shotClock": 10, "scoreAfter": {"home": 3, "away": 0},
            "courtX": 0, "courtZ": 8.6, "targetCourtX": 0, "targetCourtZ": 1.57
        })
    }

    fn make_shot(overrides: Value) -> MatchEvent {
        let mut base = shot_json();
        if let (Some(dst), Some(src)) = (base.as_object_mut(), overrides.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value(base).unwrap()
    }

    fn latin1(bytes: &[u8]) -> Vec<char> {
        bytes.iter().map(|&b| b as char).collect()
    }

    fn slice_chars(chars: &[char], start: usize, len: usize) -> String {
        chars.iter().skip(start).take(len).collect()
    }

    fn find_subslice(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
        if needle.is_empty() || hay.len() < needle.len() {
            return None;
        }
        (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
    }

    fn check_pdf(bytes: &[u8]) {
        let chars = latin1(bytes);
        let text: String = chars.iter().collect();
        assert!(text.starts_with("%PDF-1.4"), "missing PDF header");
        assert!(text.trim_end().ends_with("%%EOF"), "missing EOF");
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/Type /Pages"));
        let last = text.rfind("startxref").expect("startxref");
        let rest = text[last + 9..].trim();
        let tail: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
        let startxref: usize = tail.parse().unwrap();
        assert_eq!(slice_chars(&chars, startxref, 4), "xref");
        let xref: String = chars[startxref..].iter().collect();
        let entries: Vec<usize> = xref
            .lines()
            .filter(|l| l.len() == 19 && l.ends_with(" 00000 n ") && l.chars().take(10).all(|c| c.is_ascii_digit()))
            .map(|l| l[..10].parse::<usize>().unwrap())
            .collect();
        assert!(entries.len() > 5);
        for (i, offset) in entries.iter().enumerate() {
            let prefix = format!("{} 0 obj", i + 1);
            assert_eq!(slice_chars(&chars, *offset, prefix.chars().count()), prefix);
        }
        let marker = b" >>\nstream\n";
        let mut pos = 0;
        let mut streams = 0;
        while let Some(i) = find_subslice(bytes, b"<< /Length ", pos) {
            let mut j = i + 11;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if bytes.len() >= j + marker.len() && &bytes[j..j + marker.len()] == marker {
                let len: usize = std::str::from_utf8(&bytes[i + 11..j]).unwrap().parse().unwrap();
                let start = j + marker.len();
                let end = start + len;
                let check: String = latin1(&bytes[end..(end + 10).min(bytes.len())]).into_iter().collect();
                assert_eq!(check, "\nendstream");
                streams += 1;
                pos = end;
            } else {
                pos = i + 1;
            }
        }
        assert!(streams > 0);
        assert!(text.contains("/Subtype /TrueType"));
        assert!(text.contains("/BaseFont /Barlow-Regular"));
        assert!(text.contains("/BaseFont /BarlowCondensed-ExtraBold"));
        assert!(text.contains("/FontFile2"));
        assert!(text.contains("/Subtype /Image"));
        assert!(text.contains("/SMask"));
    }

    fn page_count(bytes: &[u8]) -> usize {
        let text: String = latin1(bytes).into_iter().collect();
        let pages_marker = "/Type /Pages /Kids [";
        let Some(i) = text.find(pages_marker) else { return 0 };
        let rest = &text[i + pages_marker.len()..];
        let Some(close) = rest.find(']') else { return 0 };
        let after = &rest[close..];
        let count_marker = "/Count ";
        let Some(ci) = after.find(count_marker) else { return 0 };
        after[ci + count_marker.len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .unwrap_or(0)
    }

    #[test]
    fn builds_valid_match_report_with_both_hoops_and_both_teams() {
        let m = make_match();
        let events = vec![
            make_shot(json!({"id": "s-001", "team": "home", "player": "home-1"})),
            make_shot(json!({
                "id": "s-002", "t": 30, "q": 1, "clock": 570, "team": "away", "player": "away-1",
                "outcome": "miss", "points": 2, "shotType": "2P", "zone": "paint_center",
                "courtX": 1.2, "courtZ": 3.1, "scoreAfter": {"home": 3, "away": 0}
            })),
        ];
        let report = build_match_report_pdf(&m, &events, None, "26/12/2026");
        assert_eq!(report.filename, "test-match-informe.pdf");
        check_pdf(&report.content);
        let text: String = latin1(&report.content).into_iter().collect();
        for needle in [
            "CB Prat",
            "Mapa de tiro",
            "Box score",
            "Listado completo de tiros",
            "Mejores jugadores",
            "Parciales por cuarto",
            "Claves del partido",
            "Comparativa de equipos",
            "Por cuarto",
            "Perfil de tiro",
            "Tipo de jugada",
            "Notas",
            "Ángulo",
            "Página 1 /",
            "0.945 0.933 0.898 rg",
        ] {
            assert!(text.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn builds_filtered_actions_pdf() {
        let m = make_match();
        let events = vec![make_shot(json!({"id": "s-001", "team": "home", "player": "home-1"}))];
        let report = build_actions_pdf(&m, &events, Some("Acciones filtradas"), None);
        assert_eq!(report.filename, "test-match-acciones.pdf");
        check_pdf(&report.content);
        let text: String = latin1(&report.content).into_iter().collect();
        for needle in ["Play by play", "Acciones filtradas", "1º cuarto", "Página 1 /"] {
            assert!(text.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn paginates_long_play_by_play_lists_and_keeps_quarter_heading() {
        let m = make_match();
        let events: Vec<MatchEvent> = (0..90)
            .map(|i| {
                let q = 4i64.min(i / 23 + 1);
                make_shot(json!({
                    "id": format!("s-{}", i),
                    "t": i * 5,
                    "q": q,
                    "clock": 600 - (i % 23) * 20,
                    "outcome": if i % 2 == 0 { "made" } else { "miss" },
                    "scoreAfter": {"home": i / 2, "away": 0}
                }))
            })
            .collect();
        let report = build_actions_pdf(&m, &events, Some("Acciones filtradas"), None);
        check_pdf(&report.content);
        let text: String = latin1(&report.content).into_iter().collect();
        assert!(page_count(&report.content) > 1);
        assert!(text.contains("cont."));
        assert!(text.contains("Página 2 /"));
    }
}



