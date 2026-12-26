use super::detection::{DetectedShot, TrackPoint};
use super::guidance::clamp01;
use super::session::ShotOutcome;

pub const TRAIL_FADE_MS: f64 = 2000.0;
pub const TRAIL_LIVE_WINDOW_MS: f64 = 2000.0;
const RETENTION_MS: f64 = 6000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailPointAlpha {
    pub x: f64,
    pub y: f64,
    pub alpha: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrailDrawItem {
    pub points: Vec<TrailPointAlpha>,
    pub outcome: Option<ShotOutcome>,
}

#[derive(Clone, Debug)]
struct FrozenSegment {
    points: Vec<TrackPoint>,
    outcome: ShotOutcome,
    classified_at_ms: f64,
}

const TRAIL_RGB: (u8, u8, u8) = (255, 138, 40);
const TRAIL_PASSES: [(f64, f64); 3] = [(3.2, 0.16), (1.9, 0.34), (1.0, 0.85)];

#[derive(Clone, Debug)]
pub struct ShotTrailStore {
    fade_ms: f64,
    live: Vec<(u64, Vec<TrackPoint>)>,
    frozen: Vec<FrozenSegment>,
}

impl Default for ShotTrailStore {
    fn default() -> Self {
        Self::new(TRAIL_FADE_MS)
    }
}

impl ShotTrailStore {
    pub fn new(fade_ms: f64) -> Self {
        ShotTrailStore {
            fade_ms,
            live: Vec::new(),
            frozen: Vec::new(),
        }
    }

    pub fn ingest(&mut self, track_id: u64, points: &[TrackPoint], now_ms: f64) {
        let mut merged: Vec<TrackPoint> = Vec::new();
        if let Some((_, existing)) = self.live.iter().find(|(id, _)| *id == track_id) {
            merged.extend(existing.iter().copied());
        }
        for p in points {
            let point = TrackPoint {
                t: p.t,
                x: p.x,
                y: p.y,
                area: None,
            };
            if let Some(slot) = merged.iter_mut().find(|q| q.t == point.t) {
                *slot = point;
            } else {
                merged.push(point);
            }
        }
        let cutoff = now_ms - RETENTION_MS;
        merged.retain(|p| p.t >= cutoff);
        merged.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        if merged.is_empty() {
            self.live.retain(|(id, _)| *id != track_id);
        } else if let Some((_, existing)) = self.live.iter_mut().find(|(id, _)| *id == track_id) {
            *existing = merged;
        } else {
            self.live.push((track_id, merged));
        }
    }

    pub fn on_shot(&mut self, shot: &DetectedShot) {
        let mut best: Option<(usize, usize, f64)> = None;
        for (ti, (_, points)) in self.live.iter().enumerate() {
            let mut release_idx: Option<usize> = None;
            let mut dist = f64::INFINITY;
            for (i, p) in points.iter().enumerate() {
                if p.t > shot.t_ms {
                    break;
                }
                let d = ((p.x - shot.release_x).powi(2) + (p.y - shot.release_y).powi(2)).sqrt();
                if d <= dist {
                    dist = d;
                    release_idx = Some(i);
                }
            }
            if let Some(ri) = release_idx {
                if best.map_or(true, |b| dist < b.2) {
                    best = Some((ti, ri, dist));
                }
            }
        }
        let Some((ti, release_idx, dist)) = best else {
            return;
        };
        if dist > 0.1 {
            return;
        }
        let points = self.live[ti].1.clone();
        let mut end_idx = release_idx;
        for i in release_idx..points.len() {
            if points[i].t <= shot.t_ms {
                end_idx = i;
            } else {
                break;
            }
        }
        let segment = points[release_idx..=end_idx].to_vec();
        if segment.len() >= 2 {
            self.frozen.push(FrozenSegment {
                points: segment,
                outcome: shot.outcome,
                classified_at_ms: shot.t_ms,
            });
        }
        let rest = points[end_idx + 1..].to_vec();
        if rest.is_empty() {
            self.live.remove(ti);
        } else {
            self.live[ti].1 = rest;
        }
    }

    pub fn draw_items(&mut self, now_ms: f64) -> Vec<TrailDrawItem> {
        let mut items: Vec<TrailDrawItem> = Vec::new();
        let mut live_keep: Vec<(u64, Vec<TrackPoint>)> = Vec::new();
        for (id, points) in std::mem::take(&mut self.live) {
            if points.is_empty() || now_ms - points[points.len() - 1].t > RETENTION_MS {
                continue;
            }
            let recent: Vec<TrailPointAlpha> = points
                .iter()
                .filter(|p| now_ms - p.t <= TRAIL_LIVE_WINDOW_MS && p.t <= now_ms)
                .map(|p| TrailPointAlpha {
                    x: p.x,
                    y: p.y,
                    alpha: clamp01(1.0 - (now_ms - p.t).max(0.0) / TRAIL_LIVE_WINDOW_MS),
                })
                .collect();
            if recent.len() >= 2 {
                items.push(TrailDrawItem {
                    points: recent,
                    outcome: None,
                });
            }
            live_keep.push((id, points));
        }
        self.live = live_keep;

        self.frozen
            .retain(|s| now_ms - s.classified_at_ms < self.fade_ms);
        for seg in &self.frozen {
            let global = clamp01(1.0 - (now_ms - seg.classified_at_ms).max(0.0) / self.fade_ms);
            if global <= 0.0 {
                continue;
            }
            let n = seg.points.len();
            let points = seg
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| TrailPointAlpha {
                    x: p.x,
                    y: p.y,
                    alpha: global
                        * (0.45
                            + 0.55
                                * if n <= 1 {
                                    1.0
                                } else {
                                    i as f64 / (n - 1) as f64
                                }),
                })
                .collect();
            items.push(TrailDrawItem {
                points,
                outcome: Some(seg.outcome),
            });
        }
        items
    }

    pub fn clear(&mut self) {
        self.live.clear();
        self.frozen.clear();
    }
}

pub fn map_cover_point(
    x: f64,
    y: f64,
    src_width: f64,
    src_height: f64,
    dst_width: f64,
    dst_height: f64,
) -> (f64, f64) {
    if src_width <= 0.0 || src_height <= 0.0 || dst_width <= 0.0 || dst_height <= 0.0 {
        return (x, y);
    }
    let scale = (dst_width / src_width).max(dst_height / src_height);
    let drawn_w = src_width * scale;
    let drawn_h = src_height * scale;
    (
        (dst_width - drawn_w) / 2.0 + x * drawn_w,
        (dst_height - drawn_h) / 2.0 + y * drawn_h,
    )
}

pub trait TrailCanvas {
    fn set_stroke_style(&mut self, style: &str);
    fn set_line_width(&mut self, width: f64);
    fn set_line_cap(&mut self, cap: &str);
    fn set_line_join(&mut self, join: &str);
    fn begin_path(&mut self);
    fn move_to(&mut self, x: f64, y: f64);
    fn line_to(&mut self, x: f64, y: f64);
    fn stroke(&mut self);
}

fn rgba(rgb: (u8, u8, u8), alpha: f64) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        rgb.0,
        rgb.1,
        rgb.2,
        clamp01(alpha)
    )
}

pub fn smooth_mapped_points(points: &[TrailPointAlpha]) -> Vec<TrailPointAlpha> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut averaged: Vec<TrailPointAlpha> = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i == 0 || i == points.len() - 1 {
            averaged.push(*p);
        } else {
            let prev = points[i - 1];
            let next = points[i + 1];
            averaged.push(TrailPointAlpha {
                x: (prev.x + p.x + next.x) / 3.0,
                y: (prev.y + p.y + next.y) / 3.0,
                alpha: (prev.alpha + p.alpha + next.alpha) / 3.0,
            });
        }
    }
    let mut out: Vec<TrailPointAlpha> = Vec::with_capacity(averaged.len() * 2);
    out.push(averaged[0]);
    for i in 1..averaged.len() {
        let a = averaged[i - 1];
        let b = averaged[i];
        out.push(TrailPointAlpha {
            x: a.x * 0.75 + b.x * 0.25,
            y: a.y * 0.75 + b.y * 0.25,
            alpha: a.alpha * 0.75 + b.alpha * 0.25,
        });
        out.push(TrailPointAlpha {
            x: a.x * 0.25 + b.x * 0.75,
            y: a.y * 0.25 + b.y * 0.75,
            alpha: a.alpha * 0.25 + b.alpha * 0.75,
        });
    }
    out.push(averaged[averaged.len() - 1]);
    out
}

pub fn draw_shot_trails(
    ctx: &mut dyn TrailCanvas,
    items: &[TrailDrawItem],
    src_width: f64,
    src_height: f64,
    dst_width: f64,
    dst_height: f64,
) {
    if dst_width <= 0.0 || dst_height <= 0.0 {
        return;
    }
    let base = 8.0f64.min((dst_width * 0.0055).max(1.8));
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    for item in items {
        let mapped_in: Vec<TrailPointAlpha> = item
            .points
            .iter()
            .map(|p| {
                let (x, y) = map_cover_point(p.x, p.y, src_width, src_height, dst_width, dst_height);
                TrailPointAlpha {
                    x,
                    y,
                    alpha: p.alpha,
                }
            })
            .collect();
        let mapped = smooth_mapped_points(&mapped_in);
        for i in 1..mapped.len() {
            let a = (mapped[i - 1].alpha + mapped[i].alpha) / 2.0;
            if a <= 0.01 {
                continue;
            }
            let width = base * (0.5 + 0.5 * a);
            for (width_mult, alpha_mult) in TRAIL_PASSES {
                ctx.set_stroke_style(&rgba(TRAIL_RGB, a * alpha_mult));
                ctx.set_line_width(width * width_mult);
                ctx.begin_path();
                ctx.move_to(mapped[i - 1].x, mapped[i - 1].y);
                ctx.line_to(mapped[i].x, mapped[i].y);
                ctx.stroke();
            }
        }
    }
}
