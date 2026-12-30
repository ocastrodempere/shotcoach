//! PTZ match fusion pipeline: adaptive BallNet scan, scorebug OCR, backboard
//! verification and 2D flight arcs.
//!
//! The calibration assets (scorebug glyphs and backboard templates in
//! `assets/fusion_boards.bin`) belong to the Prat MyAutomatic Program Feed.
//! On a different venue both reads fail soft: board verification yields no
//! arcs and made shots come from the scorebug only, everything flagged for
//! review.

use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::OnceLock;

use crate::detect::{resolve_model_path, BallNetDetector};
use crate::img::Frame;
use crate::video::{probe, VideoSampler};

/// Ball observation: (time s, x, y) in 1280x720 frame coordinates.
pub type BallPoint = (f64, f64, f64);

#[derive(Clone, Debug, Default)]
pub struct Arc {
    pub apex: f64,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub quality: f64,
    pub distance: Option<f64>,
    pub contact: Option<f64>,
    pub scale: Option<f64>,
    pub rim_offset: Option<f64>,
    pub through: bool,
    pub side: Option<i32>,
    pub height: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct MadeEvent {
    pub team: String,
    pub t: f64,
    pub shot_type: String,
    pub points: i64,
    pub score_change: f64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------
// Flights: parabolic arcs over ball observations.
// ---------------------------------------------------------------------------

fn polyfit2(dt: &[f64], dy: &[f64]) -> Option<(f64, f64, f64)> {
    let n = dt.len() as f64;
    let (mut s1, mut s2, mut s3, mut s4) = (0.0, 0.0, 0.0, 0.0);
    let (mut t0, mut t1, mut t2) = (0.0, 0.0, 0.0);
    for i in 0..dt.len() {
        let (d, y) = (dt[i], dy[i]);
        let d2 = d * d;
        s1 += d;
        s2 += d2;
        s3 += d2 * d;
        s4 += d2 * d2;
        t0 += y;
        t1 += d * y;
        t2 += d2 * y;
    }
    // Normal equations for [a b c] with rows ordered by power 2, 1, 0.
    let mut m = [[s4, s3, s2, t2], [s3, s2, s1, t1], [s2, s1, n, t0]];
    for col in 0..3 {
        let pivot = (col..3).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let diag = m[col][col];
        for row in 0..3 {
            if row != col {
                let f = m[row][col] / diag;
                for k in col..4 {
                    let v = m[col][k] * f;
                    m[row][k] -= v;
                }
            }
        }
    }
    Some((m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]))
}

fn slope(dt: &[f64], dx: &[f64]) -> Option<f64> {
    let n = dt.len() as f64;
    let (mut sd, mut sx, mut sdx, mut sd2) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..dt.len() {
        sd += dt[i];
        sx += dx[i];
        sdx += dt[i] * dx[i];
        sd2 += dt[i] * dt[i];
    }
    let denom = n * sd2 - sd * sd;
    if denom.abs() < 1e-12 {
        return None;
    }
    Some((n * sdx - sd * sx) / denom)
}

pub fn flights(points: &[BallPoint]) -> Vec<Arc> {
    let times: Vec<f64> = points.iter().map(|p| p.0).collect();
    let mut result: Vec<Arc> = Vec::new();
    for &(t, x, y) in points {
        if y > 240.0 || x < 160.0 || x > 1120.0 {
            continue;
        }
        let lo = times.partition_point(|&u| u < t - 0.55);
        let hi = times.partition_point(|&u| u < t + 0.56);
        let window = &points[lo..hi];
        let mut vdt = Vec::new();
        let mut vdx = Vec::new();
        let mut vdy = Vec::new();
        for &(wt, wx, wy) in window {
            let (dt, dx, dy) = (wt - t, wx - x, wy - y);
            if dx.abs() < 40.0 + 550.0 * dt.abs() && dy >= -6.0 && dy < 30.0 + 900.0 * dt * dt {
                vdt.push(dt);
                vdx.push(dx);
                vdy.push(dy);
            }
        }
        if vdt.len() < 5 || !vdt.iter().any(|&d| d < -0.1) || !vdt.iter().any(|&d| d > 0.1) {
            continue;
        }
        let Some((a, b, c)) = polyfit2(&vdt, &vdy) else {
            continue;
        };
        if !(140.0 < a && a < 900.0) || (b / (2.0 * a)).abs() > 0.25 {
            continue;
        }
        let rms = (vdy
            .iter()
            .zip(&vdt)
            .map(|(&dy, &dt)| (a * dt * dt + b * dt + c - dy).powi(2))
            .sum::<f64>()
            / vdy.len() as f64)
            .sqrt();
        if rms > 12.0 {
            continue;
        }
        let Some(vx) = slope(&vdt, &vdx) else {
            continue;
        };
        let dy_max = vdy.iter().cloned().fold(f64::MIN, f64::max);
        if vx.abs() > 550.0 || (vx.abs() < 30.0 && dy_max < 40.0) {
            continue;
        }
        let candidate = Arc {
            apex: t - b / (2.0 * a),
            x,
            y: y + c - b * b / (4.0 * a),
            vx,
            quality: vdt.len() as f64 - rms / 4.0,
            ..Arc::default()
        };
        if let Some(last) = result.last_mut() {
            if candidate.apex - last.apex < 0.45 {
                if candidate.quality > last.quality {
                    *last = candidate;
                }
                continue;
            }
        }
        result.push(candidate);
    }
    result
}

// ---------------------------------------------------------------------------
// Scorebug OCR over 160x24 score crops sampled at 2 Hz.
// ---------------------------------------------------------------------------

const GLYPHS: [&str; 10] = [
    "1f83fc79e79e79e79e7fe3fc",
    "1e01f81fe1ee1e01e01e01e0",
    "3fc7fe79e3c01f007c7fe7fe",
    "3fc7fe78c3e07e078079e3fc",
    "3c03e03f83bc39e7ff7ff380",
    "7fc7fc01c3fe79e7807be3fc",
    "3f87fc01e3fe7fe71e7bc7fc",
    "7ff7ff3c01e00f0070078078",
    "3fc7fe79e3fc7be79e7fe3fc",
    "1fc3fe78f7de7fc7807de3fc",
];

fn glyph_templates() -> &'static [[[bool; 11]; 8]; 10] {
    static T: OnceLock<[[[bool; 11]; 8]; 10]> = OnceLock::new();
    T.get_or_init(|| {
        let mut out = [[[false; 11]; 8]; 10];
        for (g, glyph) in GLYPHS.iter().enumerate() {
            for row in 0..8 {
                let v = u32::from_str_radix(&glyph[row * 3..row * 3 + 3], 16).unwrap_or(0);
                for bit in 0..11 {
                    out[g][row][bit] = (v >> bit) & 1 == 1;
                }
            }
        }
        out
    })
}

pub const SCORE_W: usize = 160;
pub const SCORE_H: usize = 24;
pub type ScoreFrame = [u8; SCORE_W * SCORE_H];

fn digit(frame: &ScoreFrame, x: usize) -> i32 {
    let x0 = x / 2;
    let off = x % 2;
    // Replicated crop (rows 9..21, cols x0..(x+23)/2) at 2x, sliced [off..off+22).
    let mut cells = [[false; 11]; 8];
    for cr in 0..8 {
        for cc in 0..11 {
            let mut count = 0u32;
            for r in cr * 3..cr * 3 + 3 {
                for c in cc * 2..cc * 2 + 2 {
                    let src_r = 9 + r / 2;
                    let src_c = x0 + (off + c) / 2;
                    if frame[src_r * SCORE_W + src_c] > 155 {
                        count += 1;
                    }
                }
            }
            cells[cr][cc] = count >= 3;
        }
    }
    let templates = glyph_templates();
    let (mut best, mut best_err) = (0i32, usize::MAX);
    for (g, template) in templates.iter().enumerate() {
        let mut err = 0usize;
        for r in 0..8 {
            for c in 0..11 {
                if cells[r][c] != template[r][c] {
                    err += 1;
                }
            }
        }
        if err < best_err {
            best_err = err;
            best = g as i32;
        }
    }
    if best_err > 14 {
        -1
    } else {
        best
    }
}

pub fn score_readings(frames: &[ScoreFrame]) -> (Vec<i32>, Vec<i32>) {
    let mut home = Vec::with_capacity(frames.len());
    let mut away = Vec::with_capacity(frames.len());
    for frame in frames {
        let left = digit(frame, 51);
        let h = digit(frame, 74);
        let a = digit(frame, 257);
        let right = digit(frame, 280);
        home.push(if h < 0 { -1 } else { left.max(0) * 10 + h });
        away.push(if a < 0 {
            -1
        } else if right < 0 {
            a
        } else {
            a * 10 + right
        });
    }
    (home, away)
}

pub fn final_scores(frames: &[ScoreFrame]) -> (i64, i64) {
    let (home, away) = score_readings(frames);
    for i in (0..home.len()).rev() {
        if home[i] >= 0 && away[i] >= 0 {
            return (home[i] as i64, away[i] as i64);
        }
    }
    (0, 0)
}

fn score_changes(values: &[i32]) -> Vec<(f64, i32)> {
    let mut out = Vec::new();
    let mut previous: Option<i32> = None;
    for i in 0..values.len() {
        let value = values[i];
        if value < 0 || Some(value) == previous || i + 2 >= values.len() {
            continue;
        }
        if value != values[i + 1] || value != values[i + 2] {
            continue;
        }
        if let Some(prev) = previous {
            out.push((i as f64 / 2.0, value - prev));
        }
        previous = Some(value);
    }
    out
}

pub fn made_events(frames: &[ScoreFrame], delay: f64) -> Vec<MadeEvent> {
    let (home, away) = score_readings(frames);
    let mut events = Vec::new();
    for (team, readings) in [("home", &home), ("away", &away)] {
        for (t, delta) in score_changes(readings) {
            if !(1..=3).contains(&delta) {
                continue;
            }
            events.push(MadeEvent {
                team: team.to_string(),
                t: (t - delay).max(0.0),
                shot_type: ["FT", "2P", "3P"][(delta - 1) as usize].to_string(),
                points: delta as i64,
                score_change: t,
            });
        }
    }
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    events
}

fn made_json(event: &MadeEvent, review_reason: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("type".into(), json!("shot"));
    m.insert("team".into(), json!(event.team));
    m.insert("t".into(), json!(round2(event.t)));
    m.insert("outcome".into(), json!("made"));
    m.insert("shotType".into(), json!(event.shot_type));
    m.insert("points".into(), json!(event.points));
    m.insert("scoreChangeTime".into(), json!(event.score_change));
    m.insert("needsReview".into(), json!(true));
    if review_reason {
        m.insert("reviewReason".into(), json!("scoreboard_only"));
    }
    m
}

// ---------------------------------------------------------------------------
// Backboards: multi-scale NCC template matching (TM_CCOEFF_NORMED).
// ---------------------------------------------------------------------------

pub const BOARD_W: usize = 160;
pub const BOARD_H: usize = 48;
pub type BoardFrame = [u8; BOARD_W * BOARD_H];

pub(crate) struct Template {
    side: i32,
    scale: f64,
    dx: f64,
    dy: f64,
    w: usize,
    h: usize,
    centered: Vec<f32>,
    denom: f64,
}

fn board_templates() -> &'static [Template] {
    static TEMPLATES: OnceLock<Vec<Template>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let data: &[u8] = include_bytes!("../assets/fusion_boards.bin");
        let mut pos = 5usize;
        let count = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let side = data[pos] as i32;
            pos += 1;
            let read_f64 = |p: &mut usize| {
                let v = f64::from_le_bytes(data[*p..*p + 8].try_into().unwrap());
                *p += 8;
                v
            };
            let scale = read_f64(&mut pos);
            let dx = read_f64(&mut pos);
            let dy = read_f64(&mut pos);
            let w = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as usize;
            pos += 2;
            let h = u16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as usize;
            pos += 2;
            let pixels = &data[pos..pos + w * h];
            pos += w * h;
            let mean = pixels.iter().map(|&p| p as f64).sum::<f64>() / pixels.len() as f64;
            let centered: Vec<f32> = pixels.iter().map(|&p| p as f32 - mean as f32).collect();
            let denom = centered.iter().map(|&c| (c as f64) * (c as f64)).sum();
            out.push(Template {
                side,
                scale,
                dx,
                dy,
                w,
                h,
                centered,
                denom,
            });
        }
        out
    })
}

#[derive(Clone, Debug)]
pub struct BoardHit {
    pub score: f64,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub side: i32,
}

pub(crate) fn locate_board(frame: &[u8], templates: &[Template]) -> Option<BoardHit> {
    // Integral images for patch sums and squared sums.
    let iw = BOARD_W + 1;
    let mut sum = vec![0f64; iw * (BOARD_H + 1)];
    let mut sums = vec![0f64; iw * (BOARD_H + 1)];
    for y in 0..BOARD_H {
        let (mut row_s, mut row_q) = (0f64, 0f64);
        for x in 0..BOARD_W {
            let v = frame[y * BOARD_W + x] as f64;
            row_s += v;
            row_q += v * v;
            sum[(y + 1) * iw + x + 1] = sum[y * iw + x + 1] + row_s;
            sums[(y + 1) * iw + x + 1] = sums[y * iw + x + 1] + row_q;
        }
    }
    let patch = |ii: &[f64], x: usize, y: usize, w: usize, h: usize| {
        ii[(y + h) * iw + x + w] - ii[y * iw + x + w] - ii[(y + h) * iw + x] + ii[y * iw + x]
    };
    let mut best: Option<BoardHit> = None;
    for template in templates {
        let (w, h) = (template.w, template.h);
        if w > BOARD_W || h > BOARD_H || template.denom <= 0.0 {
            continue;
        }
        let n = (w * h) as f64;
        for y in 0..=BOARD_H - h {
            for x in 0..=BOARD_W - w {
                let ps = patch(&sum, x, y, w, h);
                let pq = patch(&sums, x, y, w, h);
                let denom_i = pq - ps * ps / n;
                if denom_i <= 0.0 {
                    continue;
                }
                let mut num = 0f32;
                for ty in 0..h {
                    let frow = &frame[(y + ty) * BOARD_W + x..(y + ty) * BOARD_W + x + w];
                    let trow = &template.centered[ty * w..(ty + 1) * w];
                    for k in 0..w {
                        num += frow[k] as f32 * trow[k];
                    }
                }
                let score = num as f64 / (denom_i * template.denom).sqrt();
                if best.as_ref().is_none_or(|b| score > b.score) {
                    best = Some(BoardHit {
                        score,
                        x: (x as f64 + template.dx) * 8.0,
                        y: (y as f64 + template.dy) * 8.0,
                        scale: template.scale,
                        side: template.side,
                    });
                }
            }
        }
    }
    best
}

pub fn verify_arcs(
    arcs: &[Arc],
    points: &[BallPoint],
    hits: &HashMap<usize, BoardHit>,
) -> Vec<Arc> {
    let times: Vec<f64> = points.iter().map(|p| p.0).collect();
    let mut verified = Vec::new();
    for arc in arcs {
        let t = arc.apex;
        let lo = times.partition_point(|&u| u < t + 0.1);
        let hi = times.partition_point(|&u| u < t + 1.5);
        let mut distances: Vec<(f64, f64, f64, i32, f64, f64)> = Vec::new();
        let mut below: Vec<(f64, i32)> = Vec::new();
        let mut apex_board: Option<(i32, f64)> = None;
        let start = (4.0 * t) as i64;
        for index in start..start + 7 {
            if index < 0 {
                continue;
            }
            let Some(hit) = hits.get(&(index as usize)) else {
                continue;
            };
            if hit.score < 0.65 {
                continue;
            }
            if index == start {
                apex_board = Some((hit.side, (arc.x - hit.x) / hit.scale));
            }
            let ft = (index as f64 + 0.5) / 4.0;
            for &(time, bx, by) in &points[lo..hi] {
                if (time - ft).abs() > 0.13 {
                    continue;
                }
                if time < t + 1.0 {
                    distances.push((
                        ((hit.x - bx).powi(2) + (hit.y - by).powi(2)).sqrt() / hit.scale,
                        time,
                        hit.scale,
                        hit.side,
                        hit.y,
                        hit.x,
                    ));
                }
                let dy = by - hit.y;
                if (hit.x - bx).abs() < 30.0 * hit.scale
                    && dy > 30.0 * hit.scale
                    && dy < 100.0 * hit.scale
                {
                    below.push((time, hit.side));
                }
            }
        }
        if distances.is_empty() {
            continue;
        }
        let best = distances
            .iter()
            .min_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then(a.1.total_cmp(&b.1))
                    .then(a.2.total_cmp(&b.2))
                    .then(a.3.cmp(&b.3))
                    .then(a.4.total_cmp(&b.4))
                    .then(a.5.total_cmp(&b.5))
            })
            .unwrap();
        let (distance, contact, scale, side, rim_y, rim_x) = *best;
        let rim_offset = match apex_board {
            Some((apex_side, offset)) if apex_side == side => offset,
            _ => (arc.x - rim_x) / scale,
        };
        let through = below.iter().any(|&(bt, bs)| bs == side && bt > contact);
        verified.push(Arc {
            distance: Some(distance),
            contact: Some(contact),
            scale: Some(scale),
            rim_offset: Some(rim_offset),
            through,
            side: Some(side),
            height: Some((rim_y - arc.y) / scale),
            ..arc.clone()
        });
    }
    verified
}

// ---------------------------------------------------------------------------
// Combine arcs with scorebug makes into shot events.
// ---------------------------------------------------------------------------

fn repeated_attempt(a: &Arc, b: &Arc) -> bool {
    (7.0..=17.0).contains(&(a.apex - b.apex).abs())
        && (a.rim_offset.unwrap_or(a.x) - b.rim_offset.unwrap_or(b.x)).abs() < 160.0
        && (a.y - b.y).abs() < 60.0
        && a.side == b.side
        && a.vx * b.vx > 0.0
        && a.vx.abs().min(b.vx.abs()) > 160.0
}

pub fn combine(arcs: Vec<Arc>, makes: &[MadeEvent], duration: f64) -> Vec<Value> {
    let mut attempts: Vec<Arc> = Vec::new();
    for arc in arcs {
        let merge = attempts.last().is_some_and(|prev| {
            prev.side == arc.side
                && (arc.apex - prev.apex < 1.3
                    || (arc.contact.is_some()
                        && prev
                            .contact
                            .is_some_and(|pc| (arc.contact.unwrap() - pc).abs() < 0.65)))
        });
        if merge {
            let prev = attempts.last_mut().unwrap();
            if let Some(contact) = arc.contact {
                prev.contact = Some(prev.contact.unwrap_or(0.0).max(contact));
            } else if arc.quality > prev.quality {
                *prev = arc;
            }
        } else {
            attempts.push(arc);
        }
    }
    let arcs = attempts;

    let mut events: Vec<Map<String, Value>> = Vec::new();
    let mut unused: BTreeSet<usize> = (0..arcs.len()).collect();
    for event in makes {
        let mut shot = made_json(event, true);
        let near: Vec<usize> = unused
            .iter()
            .copied()
            .filter(|&i| {
                let d = event.score_change - arcs[i].apex;
                (0.0..=12.0).contains(&d)
            })
            .collect();
        if !near.is_empty() {
            let mut best_i = near[0];
            let mut best_err = (arcs[best_i].apex + 1.0 - event.t).abs();
            for &i in &near[1..] {
                let err = (arcs[i].apex + 1.0 - event.t).abs();
                if err < best_err {
                    best_err = err;
                    best_i = i;
                }
            }
            unused.remove(&best_i);
            let last = &arcs[best_i];
            let previous: Vec<usize> = unused
                .iter()
                .copied()
                .filter(|&j| j < best_i && repeated_attempt(&arcs[j], last))
                .collect();
            if !previous.is_empty() && (event.points == 1 || event.points == 2) {
                let j = *previous.last().unwrap();
                unused.remove(&j);
                let first = &arcs[j];
                let both = event.points == 2;
                let first_only = first.through && !last.through;
                for (arc, made) in [(first, both || first_only), (last, both || !first_only)] {
                    let mut s = Map::new();
                    s.insert("type".into(), json!("shot"));
                    s.insert("t".into(), json!(round2(arc.apex + 1.0)));
                    s.insert("team".into(), json!(event.team));
                    s.insert("shotType".into(), json!("FT"));
                    s.insert("points".into(), json!(1));
                    s.insert("outcome".into(), json!(if made { "made" } else { "miss" }));
                    s.insert("needsReview".into(), json!(true));
                    s.insert("reviewReason".into(), json!("grouped_free_throws"));
                    if made {
                        s.insert("scoreChangeTime".into(), json!(event.score_change));
                    }
                    events.push(s);
                }
                continue;
            } else if event.shot_type == "3P" || (event.shot_type == "2P" && last.vx.abs() < 300.0)
            {
                shot.remove("reviewReason");
                shot.insert("needsReview".into(), json!(false));
            }
        }
        events.push(shot);
    }

    for i in unused.iter().copied().collect::<Vec<_>>() {
        let arc = &arcs[i];
        let repeated = arcs.iter().any(|other| repeated_attempt(other, arc));
        if !repeated && arc.side.is_some() && i + 2 < arcs.len() {
            let (first, second) = (&arcs[i + 1], &arcs[i + 2]);
            // A missed attempt on a shooting foul does not count as a field goal attempt.
            if first.side == arc.side
                && (7.0..=30.0).contains(&(first.apex - arc.apex))
                && repeated_attempt(first, second)
                && !makes.iter().any(|e| arc.apex < e.t && e.t < first.apex)
            {
                continue;
            }
        }
        let kind = if repeated || (arc.scale.unwrap_or(0.0) >= 0.9 && arc.vx.abs() > 300.0) {
            "FT"
        } else if arc.height.unwrap_or(220.0 - arc.y) > 105.0 {
            "3P"
        } else {
            "2P"
        };
        let mut s = Map::new();
        s.insert("type".into(), json!("shot"));
        s.insert("t".into(), json!(round2(arc.apex + 0.5)));
        s.insert("shotType".into(), json!(kind));
        s.insert(
            "points".into(),
            json!(match kind {
                "FT" => 1,
                "3P" => 3,
                _ => 2,
            }),
        );
        s.insert("outcome".into(), json!("miss"));
        s.insert("needsReview".into(), json!(true));
        s.insert("reviewReason".into(), json!("unconfirmed_flight"));
        if let Some(contact) = arc.contact {
            s.insert("contactTime".into(), json!(contact));
            s.insert("t".into(), json!(round2(contact + 1.0)));
        }
        events.push(s);
    }

    let clamp = (duration - 0.01).max(0.0);
    let mut out: Vec<Value> = events
        .into_iter()
        .map(|mut e| {
            if let Some(t) = e.get("t").and_then(Value::as_f64) {
                e.insert("t".into(), json!(t.min(clamp)));
            }
            Value::Object(e)
        })
        .collect();
    out.sort_by(|a, b| {
        a["t"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&b["t"].as_f64().unwrap_or(0.0))
    });
    out
}

// ---------------------------------------------------------------------------
// Adaptive scan (same sampling as examples/scan_shots.rs).
// ---------------------------------------------------------------------------

fn score_crop(frame: &Frame) -> ScoreFrame {
    let mut out = [0u8; SCORE_W * SCORE_H];
    for (row, y) in (468..492).enumerate() {
        for x in 0..SCORE_W {
            let [r, g, b] = frame.pixel(400 + x, y).map(u16::from);
            out[row * SCORE_W + x] = ((54 * r + 183 * g + 19 * b) >> 8) as u8;
        }
    }
    out
}

fn board_crop(frame: &Frame, out: &mut impl Write) -> Result<()> {
    for y in (0..288).step_by(6) {
        let mut row = [0u8; BOARD_W];
        for (x, pixel) in row.iter_mut().enumerate() {
            let mut sum = 0u32;
            for dy in y..y + 6 {
                for dx in x * 6..x * 6 + 6 {
                    let [r, g, b] = frame.pixel(dx, dy).map(u32::from);
                    sum += 54 * r + 183 * g + 19 * b;
                }
            }
            *pixel = (sum / (36 * 256)) as u8;
        }
        out.write_all(&row)?;
    }
    Ok(())
}

struct Scan {
    points: Vec<BallPoint>,
    scores: Vec<ScoreFrame>,
    board_frames: usize,
    last_time: f64,
}

fn scan(
    video: &Path,
    model: &mut BallNetDetector,
    fps: f64,
    duration: f64,
    boards_path: &Path,
    progress: &mut dyn FnMut(&str, f64, &str),
) -> Result<Scan> {
    let stride = (fps * 0.12).round().max(1.0) as i64;
    let mut frames =
        VideoSampler::open(video, stride, 960, 540, false).context("opening video sampler")?;
    let mut boards = std::io::BufWriter::new(
        std::fs::File::create(boards_path).context("creating board scratch file")?,
    );
    let mut board_frames = 0usize;
    let mut next_board = 0.125;
    let mut points: Vec<BallPoint> = Vec::new();
    let mut scores: Vec<ScoreFrame> = Vec::new();
    let mut pending: VecDeque<(f64, Frame)> = VecDeque::new();
    let mut dense_until: i64 = -1;
    let mut samples: i64 = 0;
    let mut next_score = 0.25;
    let mut last_time = 0.0;
    while let Some((idx, frame)) = frames.next_frame() {
        let t = idx as f64 / fps;
        last_time = t;
        if t + 0.5 * stride as f64 / fps >= next_board {
            board_crop(&frame, &mut boards)?;
            board_frames += 1;
            next_board += 0.25;
        }
        if t >= next_score {
            scores.push(score_crop(&frame));
            next_score += 0.5;
        }
        let coarse = samples % 4 == 0;
        samples += 1;
        if samples % 8192 == 0 {
            progress("fusion-scan", (t / duration).clamp(0.0, 1.0), "Escaneando…");
        }
        let mut detect = |time: f64, frame: &Frame, points: &mut Vec<BallPoint>| {
            let det = model.detect(frame, None);
            if let Some(&(x, y, ..)) = det.balls.first() {
                points.push((time, x as f64 * 4.0 / 3.0, y as f64 * 4.0 / 3.0));
                return y < 172.5;
            }
            false
        };
        if coarse || idx <= dense_until {
            if detect(t, &frame, &mut points) && coarse {
                for (time, prior) in pending.drain(..) {
                    detect(time, &prior, &mut points);
                }
                dense_until = idx + 6 * stride;
            }
        } else {
            pending.push_back((t, frame));
        }
        while pending
            .front()
            .is_some_and(|(time, _)| t - time >= 6.0 * stride as f64 / fps)
        {
            pending.pop_front();
        }
    }
    boards.flush()?;
    Ok(Scan {
        points,
        scores,
        board_frames,
        last_time,
    })
}

// ---------------------------------------------------------------------------
// Entry point used by process_match when config.pipeline == "fusion".
// ---------------------------------------------------------------------------

pub fn process_match_fusion(
    input_path: &Path,
    out_dir: &Path,
    config: &Value,
    mut progress: Option<&mut dyn FnMut(&str, f64, &str)>,
    mut on_partial: Option<&mut dyn FnMut(&Value)>,
) -> Result<Value> {
    if !input_path.exists() {
        return Err(anyhow::anyhow!(
            "FileNotFoundError: {}",
            input_path.display()
        ));
    }
    std::fs::create_dir_all(out_dir)?;
    let info = probe(input_path)?;
    ensure!(
        info.width * 9 == info.height * 16 && info.fps > 0.0 && info.duration > 0.0,
        "expected 16:9 Program Feed with known duration and frame rate"
    );
    let model_path = match config.get("ballnetModelPath").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() => std::path::PathBuf::from(s),
        _ => resolve_model_path("ballnet-ptz.onnx").context("BallNet PTZ model not found")?,
    };
    ensure!(
        model_path.exists(),
        "FileNotFoundError: {}",
        model_path.display()
    );
    let conf = config
        .get("ballnetConf")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.25) as f32;
    let imgsz = config
        .get("ballnetImgsz")
        .and_then(|v| v.as_u64())
        .unwrap_or(960) as usize;
    let mut model = BallNetDetector::new(&model_path, conf, imgsz)?;

    let boards_path = out_dir.join(".fusion-boards.gray");
    let mut noop = |_stage: &str, _frac: f64, _msg: &str| {};
    let progress_cb: &mut dyn FnMut(&str, f64, &str) = match progress.as_deref_mut() {
        Some(cb) => cb,
        None => &mut noop,
    };
    let scan = scan(
        input_path,
        &mut model,
        info.fps,
        info.duration,
        &boards_path,
        progress_cb,
    )?;
    ensure!(
        (info.duration - scan.last_time).abs() < 1.0,
        "incomplete video decode"
    );
    ensure!(
        !scan.points.is_empty(),
        "no ball observations; check model and video"
    );

    let mut points = scan.points;
    points.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let arcs = flights(&points);

    // Locate boards only on frames near arc apexes.
    let templates = board_templates();
    let mut needed: BTreeSet<usize> = BTreeSet::new();
    for arc in &arcs {
        let start = (4.0 * arc.apex) as i64;
        for index in start..start + 7 {
            if index >= 0 && (index as usize) < scan.board_frames {
                needed.insert(index as usize);
            }
        }
    }
    let mut hits: HashMap<usize, BoardHit> = HashMap::new();
    if !needed.is_empty() {
        use rayon::prelude::*;
        let mut file = std::fs::File::open(&boards_path).context("reading board scratch file")?;
        let mut frames: Vec<(usize, Vec<u8>)> = Vec::with_capacity(needed.len());
        for &index in &needed {
            let mut buf = vec![0u8; BOARD_W * BOARD_H];
            file.seek(SeekFrom::Start(index as u64 * (BOARD_W * BOARD_H) as u64))?;
            file.read_exact(&mut buf)?;
            frames.push((index, buf));
        }
        drop(file);
        let located: Vec<(usize, BoardHit)> = frames
            .par_iter()
            .filter_map(|(index, buf)| locate_board(buf, templates).map(|hit| (*index, hit)))
            .collect();
        hits.extend(located);
    }
    let _ = std::fs::remove_file(&boards_path);

    let verified: Vec<Arc> = verify_arcs(&arcs, &points, &hits)
        .into_iter()
        .filter(|a| a.distance.is_some_and(|d| d <= 90.0) && a.height.is_some_and(|h| h > 20.0))
        .collect();
    let makes = made_events(&scan.scores, 1.5);
    let events = combine(verified, &makes, info.duration);
    let (final_home, final_away) = final_scores(&scan.scores);

    let shots = events
        .iter()
        .filter(|e| e["type"].as_str() == Some("shot"))
        .count();
    let made = events
        .iter()
        .filter(|e| e["outcome"].as_str() == Some("made"))
        .count();
    let text = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let teams = config.get("teams").cloned().unwrap_or_else(|| {
        json!({
            "home": {"name": "Home"},
            "away": {"name": "Away"},
        })
    });
    let dataset = json!({
        "schema": shotcoach_version::MATCH_SCHEMA,
        "generatedAt": chrono::Local::now().format("%Y-%m-%d").to_string(),
        "match": {
            "date": text("date"),
            "competition": text("competition"),
            "venue": text("venue"),
            "quarterSeconds": config.get("quarterSeconds").and_then(Value::as_f64).unwrap_or(600.0),
            "status": "final",
            "teams": teams,
            "finalScore": [final_home, final_away],
        },
        "events": events,
        "meta": {
            "video": {
                "fps": round2(info.fps),
                "width": info.width,
                "height": info.height,
                "frames": info.frames,
                "durationS": round2(info.duration),
            },
            "detector": "ballnet-fusion",
            "shots": shots,
            "made": made,
            "miss": shots - made,
            "partial": false,
            "progress": 100.0,
            "notes": [
                "Fusión PTZ: OCR del marcador, verificación de tableros y arcos 2D; sin calibración manual de aro/pintura.",
                "Calibración de tableros y glifos del marcador: feed Prat (MyAutomatic). En otros pabellones se degrada a eventos de marcador marcados para revisión.",
            ],
        },
    });
    {
        let mut file = std::io::BufWriter::new(
            std::fs::File::create(out_dir.join("match.json")).context("writing match.json")?,
        );
        serde_json::to_writer(&mut file, &dataset).context("writing match.json")?;
        file.flush()?;
    }
    if let Some(cb) = on_partial.as_deref_mut() {
        cb(&dataset);
    }
    Ok(dataset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_arc(apex: f64, x: f64, y: f64, vx: f64) -> Arc {
        Arc {
            apex,
            x,
            y,
            vx,
            quality: 5.0,
            ..Arc::default()
        }
    }

    fn make(points: i64, shot_type: &str) -> MadeEvent {
        MadeEvent {
            team: "home".into(),
            t: 16.0,
            shot_type: shot_type.into(),
            points,
            score_change: 17.5,
        }
    }

    #[test]
    fn flight_is_counted_once_and_static_object_rejected() {
        let mut points: Vec<BallPoint> = (-5..=5)
            .map(|k| {
                let dt = k as f64 * 0.12;
                (10.0 + dt, 600.0 + 240.0 * dt, 85.0 + 440.0 * dt * dt)
            })
            .collect();
        let arcs = flights(&points);
        assert_eq!(arcs.len(), 1);
        assert!((arcs[0].apex - 10.0).abs() < 0.05);
        let events = combine(arcs, &[], 60.0);
        assert_eq!(events[0]["needsReview"], json!(true));
        for p in points.iter_mut() {
            p.2 = 70.0;
        }
        assert!(flights(&points).is_empty());
    }

    #[test]
    fn grouped_free_throws_preserve_points() {
        for points in [1i64, 2] {
            let arcs = vec![
                raw_arc(3.0, 700.0, 130.0, 250.0),
                raw_arc(15.0, 700.0, 130.0, 250.0),
            ];
            let m = make(points, if points == 1 { "FT" } else { "2P" });
            let events = combine(arcs, &[m], 60.0);
            assert_eq!(
                events
                    .iter()
                    .map(|e| e["shotType"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["FT", "FT"]
            );
            assert!(events.iter().all(|e| e["needsReview"] == json!(true)));
            let sum: i64 = events
                .iter()
                .filter(|e| e["outcome"] == json!("made"))
                .map(|e| e["points"].as_i64().unwrap())
                .sum();
            assert_eq!(sum, points);
        }
    }

    #[test]
    fn delayed_single_point_goes_to_ball_seen_below_rim() {
        let m = make(1, "FT");
        for (first, last, expected) in [
            (true, false, ["made", "miss"]),
            (false, true, ["miss", "made"]),
            (false, false, ["miss", "made"]),
        ] {
            let mut a = raw_arc(3.0, 700.0, 130.0, 250.0);
            a.through = first;
            let mut b = raw_arc(15.0, 700.0, 130.0, 250.0);
            b.through = last;
            let events = combine(vec![a, b], &[m.clone()], 60.0);
            let outcomes: Vec<&str> = events
                .iter()
                .map(|e| e["outcome"].as_str().unwrap())
                .collect();
            assert_eq!(outcomes, expected);
            let made = events
                .iter()
                .find(|e| e["outcome"] == json!("made"))
                .unwrap();
            assert_eq!(made["scoreChangeTime"], json!(17.5));
        }
    }

    #[test]
    fn three_pointer_does_not_absorb_earlier_attempt() {
        let arcs = vec![
            raw_arc(3.0, 700.0, 90.0, 250.0),
            raw_arc(15.0, 700.0, 90.0, 250.0),
        ];
        let events = combine(arcs, &[make(3, "3P")], 60.0);
        assert_eq!(events[0]["outcome"], json!("miss"));
        assert_eq!(events[0]["needsReview"], json!(true));
        assert_eq!(events[1]["outcome"], json!("made"));
        assert_eq!(events[1]["needsReview"], json!(false));
    }

    fn render_digit(frame: &mut ScoreFrame, x: usize, glyph: usize) {
        let x0 = x / 2;
        let off = x % 2;
        let templates = glyph_templates();
        for r in 0..24 {
            for c in 0..22 {
                let (cr, cc) = (r / 3, c / 2);
                if templates[glyph][cr][cc] {
                    let src_r = 9 + r / 2;
                    let src_c = x0 + (off + c) / 2;
                    frame[src_r * SCORE_W + src_c] = 255;
                }
            }
        }
    }

    #[test]
    fn scorebug_reads_rendered_digits() {
        let mut frame = [0u8; SCORE_W * SCORE_H];
        render_digit(&mut frame, 51, 5); // home tens
        render_digit(&mut frame, 74, 2); // home ones
        render_digit(&mut frame, 257, 7); // away ones (no tens)
        assert_eq!(digit(&frame, 74), 2);
        let (home, away) = score_readings(&[frame]);
        assert_eq!(home, vec![52]);
        assert_eq!(away, vec![7]);
    }

    fn pattern_pixels() -> Vec<u8> {
        let (w, h) = (29usize, 17usize);
        let mut px = vec![0u8; w * h];
        for y in 2..15 {
            for x in 5..8 {
                px[y * w + x] = 255;
            }
        }
        for y in 9..14 {
            for x in 2..16 {
                px[y * w + x] = 150;
            }
        }
        px
    }

    fn pattern_template() -> Template {
        let (w, h) = (29usize, 17usize);
        let px = pattern_pixels();
        let mean = px.iter().map(|&p| p as f64).sum::<f64>() / px.len() as f64;
        let centered: Vec<f32> = px.iter().map(|&p| p as f32 - mean as f32).collect();
        let denom = centered.iter().map(|&c| (c as f64) * (c as f64)).sum();
        Template {
            side: 0,
            scale: 1.0,
            dx: 22.0,
            dy: 15.0,
            w,
            h,
            centered,
            denom,
        }
    }

    fn pattern_frame(at_x: usize) -> Vec<u8> {
        let mut frame = vec![0u8; BOARD_W * BOARD_H];
        let px = pattern_pixels();
        for y in 0..17 {
            for x in 0..29 {
                frame[(10 + y) * BOARD_W + at_x + x] = px[y * 29 + x];
            }
        }
        frame
    }

    #[test]
    fn locate_and_verify_board_contact() {
        let templates = vec![pattern_template()];
        let frame = pattern_frame(30);
        let hit = locate_board(&frame, &templates).unwrap();
        assert!(hit.score > 0.99);
        assert_eq!(hit.x, 416.0);
        assert_eq!(hit.y, 200.0);

        let mut frames: HashMap<usize, Vec<u8>> = HashMap::new();
        frames.insert(5, pattern_frame(30));
        let hits: HashMap<usize, BoardHit> = frames
            .iter()
            .map(|(&i, f)| (i, locate_board(f, &templates).unwrap()))
            .collect();
        let arc = raw_arc(1.0, 600.0, 85.0, 0.0);
        let points = vec![(1.36, 416.0, 200.0), (1.8, 320.0, 260.0)];
        let matched = verify_arcs(&[arc.clone()], &points, &hits);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].distance, Some(0.0));
        assert_eq!(matched[0].height, Some(115.0));
        assert!(verify_arcs(&[arc], &points[1..], &hits).is_empty());
    }

    #[test]
    fn descent_through_follows_moving_board() {
        let templates = vec![pattern_template()];
        let mut frames: HashMap<usize, Vec<u8>> = HashMap::new();
        frames.insert(5, pattern_frame(30));
        frames.insert(6, pattern_frame(40));
        let hits: HashMap<usize, BoardHit> = frames
            .iter()
            .map(|(&i, f)| (i, locate_board(f, &templates).unwrap()))
            .collect();
        let arc = raw_arc(1.0, 600.0, 85.0, 0.0);
        for (x, y, through) in [
            (496.0, 252.0, true),
            (416.0, 252.0, false),
            (496.0, 175.0, false),
        ] {
            let points = vec![(1.36, 416.0, 200.0), (1.62, x, y)];
            let matched = verify_arcs(&[arc.clone()], &points, &hits);
            assert_eq!(matched.len(), 1);
            assert_eq!(matched[0].through, through, "x={x} y={y}");
            assert_eq!(matched[0].contact, Some(1.36));
        }
    }
}
