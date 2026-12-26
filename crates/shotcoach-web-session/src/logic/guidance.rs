//! Camera-placement guidance: stability + hoop detection over downscaled video frames.

#[derive(Clone, Debug)]
pub struct RgbaFrame {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RimEllipse {
    pub cx: f64,
    pub cy: f64,
    pub rx: f64,
    pub ry: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct HoopBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub score: f64,
    pub rim: Option<RimEllipse>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CoverRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

pub fn to_cover_rect(
    bx: f64,
    by: f64,
    bw: f64,
    bh: f64,
    container_w: f64,
    container_h: f64,
    video_w: f64,
    video_h: f64,
) -> CoverRect {
    let scale = (container_w / video_w).max(container_h / video_h);
    let displayed_w = video_w * scale;
    let displayed_h = video_h * scale;
    let offset_x = (container_w - displayed_w) / 2.0;
    let offset_y = (container_h - displayed_h) / 2.0;
    CoverRect {
        left: ((offset_x + bx * displayed_w) / container_w) * 100.0,
        top: ((offset_y + by * displayed_h) / container_h) * 100.0,
        width: ((bw * displayed_w) / container_w) * 100.0,
        height: ((bh * displayed_h) / container_h) * 100.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightStability {
    pub stable: bool,
    pub mean: f64,
    pub range: f64,
}

pub fn estimate_light_stability(means: &[f64]) -> LightStability {
    if means.is_empty() {
        return LightStability {
            stable: false,
            mean: 0.0,
            range: 0.0,
        };
    }
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    for &m in means {
        if m < min {
            min = m;
        }
        if m > max {
            max = m;
        }
        sum += m;
    }
    let range = max - min;
    LightStability {
        stable: means.len() >= 8 && range <= 14.0,
        mean: sum / means.len() as f64,
        range,
    }
}

pub fn to_grayscale(frame: &RgbaFrame) -> Vec<f32> {
    let n = frame.width * frame.height;
    let mut out = vec![0.0f32; n];
    for i in 0..n {
        let p = i * 4;
        if p + 2 < frame.data.len() {
            out[i] = 0.299 * frame.data[p] as f64 as f32
                + 0.587 * frame.data[p + 1] as f64 as f32
                + 0.114 * frame.data[p + 2] as f64 as f32;
        }
    }
    out
}

pub fn is_warm_orange_pixel(r: f64, g: f64, b: f64) -> bool {
    r > 110.0 && r - g > 0.38 * r && r - b > 0.6 * r
}

pub fn is_rim_pixel(r: f64, g: f64, b: f64) -> bool {
    is_warm_orange_pixel(r, g, b)
}

pub fn is_board_pixel(r: f64, g: f64, b: f64) -> bool {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    min >= 165.0 && max - min <= 35.0
}

pub fn to_cover_point(
    px: f64,
    py: f64,
    container_w: f64,
    container_h: f64,
    video_w: f64,
    video_h: f64,
) -> (f64, f64) {
    if container_w <= 0.0 || container_h <= 0.0 || video_w <= 0.0 || video_h <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = (container_w / video_w).max(container_h / video_h);
    let displayed_w = video_w * scale;
    let displayed_h = video_h * scale;
    let offset_x = (container_w - displayed_w) / 2.0;
    let offset_y = (container_h - displayed_h) / 2.0;
    (
        clamp01((px - offset_x) / displayed_w),
        clamp01((py - offset_y) / displayed_h),
    )
}

pub fn rim_from_two_taps(
    center: (f64, f64),
    edge: (f64, f64),
    video_aspect: f64,
) -> RimEllipse {
    let aspect = if video_aspect > 0.0 {
        video_aspect
    } else {
        16.0 / 9.0
    };
    let rx = 0.004f64.max((edge.0 - center.0).abs());
    let ry = 0.003f64.max(rx * aspect * 0.25);
    RimEllipse {
        cx: clamp01(center.0),
        cy: clamp01(center.1),
        rx,
        ry,
    }
}

pub fn refine_rim_cx(rim: RimEllipse, row_offset: f64) -> RimEllipse {
    if !row_offset.is_finite() || row_offset.abs() > 3.2 {
        return rim;
    }
    RimEllipse {
        cx: clamp01(rim.cx + row_offset * rim.rx),
        ..rim
    }
}

const SCORE_THRESHOLD: f64 = 0.52;

pub fn detect_hoop(frame: &RgbaFrame) -> Option<HoopBox> {
    let w = frame.width;
    let h = frame.height;
    if w == 0 || h == 0 || frame.data.len() < w * h * 4 {
        return None;
    }
    let total = w * h;
    let data = &frame.data;
    let mut mask = vec![0u8; total];
    for i in 0..total {
        let p = i * 4;
        if is_rim_pixel(data[p] as f64, data[p + 1] as f64, data[p + 2] as f64) {
            mask[i] = 1;
        }
    }
    let mut visited = vec![0u8; total];
    let mut stack: Vec<usize> = Vec::with_capacity(total);
    let mut best: Option<HoopBox> = None;

    for start in 0..total {
        if mask[start] == 0 || visited[start] != 0 {
            continue;
        }
        stack.clear();
        stack.push(start);
        visited[start] = 1;
        let mut count = 0usize;
        let mut min_x = w;
        let mut max_x: isize = -1;
        let mut min_y = h;
        let mut max_y: isize = -1;
        while let Some(idx) = stack.pop() {
            let x = idx % w;
            let y = idx / w;
            count += 1;
            if x < min_x {
                min_x = x;
            }
            if x as isize > max_x {
                max_x = x as isize;
            }
            if y < min_y {
                min_y = y;
            }
            if y as isize > max_y {
                max_y = y as isize;
            }
            if x > 0 && mask[idx - 1] != 0 && visited[idx - 1] == 0 {
                visited[idx - 1] = 1;
                stack.push(idx - 1);
            }
            if x < w - 1 && mask[idx + 1] != 0 && visited[idx + 1] == 0 {
                visited[idx + 1] = 1;
                stack.push(idx + 1);
            }
            if y > 0 && mask[idx - w] != 0 && visited[idx - w] == 0 {
                visited[idx - w] = 1;
                stack.push(idx - w);
            }
            if y < h - 1 && mask[idx + w] != 0 && visited[idx + w] == 0 {
                visited[idx + w] = 1;
                stack.push(idx + w);
            }
        }
        let max_x = max_x.max(0) as usize;
        let max_y = max_y.max(0) as usize;
        let bw = (max_x + 1).saturating_sub(min_x);
        let bh = (max_y + 1).saturating_sub(min_y);
        if bw == 0 || bh == 0 {
            continue;
        }
        let wn = bw as f64 / w as f64;
        let hn = bh as f64 / h as f64;
        let aspect = bw as f64 / bh as f64;
        let fill = count as f64 / (bw * bh) as f64;
        let cy_norm = (min_y + max_y) as f64 / 2.0 / h as f64;

        if count < 8 || wn < 0.008 || wn > 0.4 || hn < 0.004 || hn > 0.18 {
            continue;
        }
        if aspect < 1.2 || aspect > 9.0 || fill < 0.08 || fill > 0.85 {
            continue;
        }
        if wn > 0.09 && aspect < 2.0 {
            continue;
        }
        if cy_norm < 0.03 || cy_norm > 0.8 {
            continue;
        }

        let cx = (min_x + max_x) as f64 / 2.0;
        let board_support = bright_fraction_above(data, w, cx, min_y, bw);

        let aspect_q = clamp01(1.0 - ((aspect / 2.6).log2().abs()) / 1.5);
        let fill_q = if (0.12..=0.65).contains(&fill) {
            1.0
        } else {
            clamp01(if fill < 0.12 {
                fill / 0.12
            } else {
                1.0 - (fill - 0.65) / 0.35
            })
        };
        let shape_q = 0.65 * aspect_q + 0.35 * fill_q;
        let size_q = if (0.04..=0.32).contains(&wn) {
            1.0
        } else {
            clamp01(if wn < 0.04 {
                wn / 0.04
            } else {
                1.0 - (wn - 0.32) / 0.1
            })
        };
        let score = 0.5 * shape_q + 0.2 * size_q + 0.3 * clamp01(board_support / 0.25);
        if score < SCORE_THRESHOLD {
            continue;
        }

        let pad_x = bw as f64 * 0.08;
        let pad_y = bh as f64 * 0.3;
        let box_w = (bw as f64 + pad_x * 2.0) / w as f64;
        let box_h = (bh as f64 + pad_y * 2.0) / h as f64;
        let rim = RimEllipse {
            cx: (min_x + max_x) as f64 / 2.0 / w as f64,
            cy: (min_y + max_y) as f64 / 2.0 / h as f64,
            rx: (max_x - min_x).max(1) as f64 / (2.0 * w as f64),
            ry: (max_y - min_y).max(1) as f64 / (2.0 * h as f64),
        };
        let bx = ((min_x as f64 - pad_x) / w as f64).max(0.0).min(1.0 - box_w);
        let by = ((min_y as f64 - pad_y) / h as f64).max(0.0).min(1.0 - box_h);
        let candidate = HoopBox {
            x: bx,
            y: by,
            width: box_w,
            height: box_h,
            score,
            rim: Some(rim),
        };
        if best.map_or(true, |b| candidate.score > b.score) {
            best = Some(candidate);
        }
    }
    best
}

fn bright_fraction_above(
    data: &[u8],
    w: usize,
    cx: f64,
    rim_top: usize,
    rim_width_px: usize,
) -> f64 {
    let x0 = (cx - rim_width_px as f64 * 1.5).floor().max(0.0) as usize;
    let x1 = ((cx + rim_width_px as f64 * 1.5).ceil() as usize).min(w.saturating_sub(1));
    let y0 = (rim_top as f64 - rim_width_px as f64 * 0.9).floor().max(0.0) as usize;
    if x1 <= x0 || rim_top == 0 {
        return 0.0;
    }
    let y1 = rim_top - 1;
    if y1 < y0 {
        return 0.0;
    }
    let mut bright = 0usize;
    let mut total = 0usize;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = (y * w + x) * 4;
            if p + 2 >= data.len() {
                continue;
            }
            total += 1;
            if is_board_pixel(data[p] as f64, data[p + 1] as f64, data[p + 2] as f64) {
                bright += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        bright as f64 / total as f64
    }
}

const SEARCH_RADIUS: i32 = 3;
const PATCH: i32 = 12;
const PATCH_STEP: i32 = 24;
const MIN_VALID_PATCHES: usize = 6;
const MIN_PATCH_VARIANCE: f64 = 25.0;
const MAX_PATCH_SAD: f64 = 18.0;

pub fn estimate_shift(prev: &[f32], curr: &[f32], width: usize, height: usize) -> f64 {
    if prev.len() != curr.len() || prev.len() != width * height {
        return f64::INFINITY;
    }
    let mut dxs: Vec<f64> = Vec::new();
    let mut dys: Vec<f64> = Vec::new();
    let w = width as i32;
    let h = height as i32;
    let mut py = SEARCH_RADIUS;
    while py + PATCH + SEARCH_RADIUS <= h {
        let mut px = SEARCH_RADIUS;
        while px + PATCH + SEARCH_RADIUS <= w {
            let mut mean = 0.0f64;
            for y in 0..PATCH {
                for x in 0..PATCH {
                    mean += prev[((py + y) * w + px + x) as usize] as f64;
                }
            }
            mean /= (PATCH * PATCH) as f64;
            let mut variance = 0.0f64;
            for y in 0..PATCH {
                for x in 0..PATCH {
                    let d = prev[((py + y) * w + px + x) as usize] as f64 - mean;
                    variance += d * d;
                }
            }
            if variance / (PATCH * PATCH) as f64 >= MIN_PATCH_VARIANCE {
                let mut best_sad = f64::INFINITY;
                let mut best_dx = 0i32;
                let mut best_dy = 0i32;
                for dy in -SEARCH_RADIUS..=SEARCH_RADIUS {
                    for dx in -SEARCH_RADIUS..=SEARCH_RADIUS {
                        let mut sad = 0.0f64;
                        for y in 0..PATCH {
                            let prev_row = (py + y) * w + px;
                            let curr_row = (py + dy + y) * w + px + dx;
                            for x in 0..PATCH {
                                sad += (prev[(prev_row + x) as usize] as f64
                                    - curr[(curr_row + x) as usize] as f64)
                                    .abs();
                            }
                        }
                        sad /= (PATCH * PATCH) as f64;
                        if sad < best_sad {
                            best_sad = sad;
                            best_dx = dx;
                            best_dy = dy;
                        }
                    }
                }
                if best_sad <= MAX_PATCH_SAD {
                    dxs.push(best_dx as f64);
                    dys.push(best_dy as f64);
                }
            }
            px += PATCH_STEP;
        }
        py += PATCH_STEP;
    }
    if dxs.len() < MIN_VALID_PATCHES {
        return f64::INFINITY;
    }
    (median(&dxs).powi(2) + median(&dys).powi(2)).sqrt()
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = sorted.len() >> 1;
    if sorted.len() % 2 == 0 {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

#[derive(Clone, Debug)]
pub struct StabilityTracker {
    required_ms: f64,
    threshold_px: f64,
    since: Option<f64>,
    stable: bool,
}

impl Default for StabilityTracker {
    fn default() -> Self {
        Self::new(2000.0, 0.75)
    }
}

impl StabilityTracker {
    pub fn new(required_ms: f64, threshold_px: f64) -> Self {
        StabilityTracker {
            required_ms,
            threshold_px,
            since: None,
            stable: false,
        }
    }

    pub fn is_stable(&self) -> bool {
        self.stable
    }

    pub fn update(&mut self, magnitude_px: f64, now_ms: f64) -> bool {
        if !magnitude_px.is_finite() || magnitude_px > self.threshold_px {
            self.since = None;
            self.stable = false;
            return false;
        }
        if self.since.is_none() {
            self.since = Some(now_ms);
        }
        self.stable = now_ms - self.since.unwrap() >= self.required_ms;
        self.stable
    }

    pub fn progress_at(&self, now_ms: f64) -> f64 {
        if self.stable {
            return 1.0;
        }
        match self.since {
            None => 0.0,
            Some(since) => clamp01((now_ms - since) / self.required_ms),
        }
    }

    pub fn reset(&mut self) {
        self.since = None;
        self.stable = false;
    }
}

#[derive(Clone, Debug)]
pub struct HoopTracker {
    required_samples: u32,
    tolerance: f64,
    max_misses: u32,
    streak: u32,
    last: Option<HoopBox>,
    misses: u32,
}

impl Default for HoopTracker {
    fn default() -> Self {
        Self::new(5, 0.06, 0)
    }
}

impl HoopTracker {
    pub fn new(required_samples: u32, tolerance: f64, max_misses: u32) -> Self {
        HoopTracker {
            required_samples,
            tolerance,
            max_misses,
            streak: 0,
            last: None,
            misses: 0,
        }
    }

    pub fn update(&mut self, candidate: Option<HoopBox>) -> Option<HoopBox> {
        let Some(candidate) = candidate else {
            self.misses += 1;
            if self.misses <= self.max_misses {
                if let Some(last) = self.last {
                    return if self.streak >= self.required_samples {
                        Some(last)
                    } else {
                        None
                    };
                }
            }
            self.streak = 0;
            self.last = None;
            self.misses = 0;
            return None;
        };
        self.misses = 0;
        if let Some(last) = self.last {
            if center_distance(&last, &candidate) <= self.tolerance {
                self.streak += 1;
                self.last = Some(HoopBox {
                    x: ema(last.x, candidate.x),
                    y: ema(last.y, candidate.y),
                    width: ema(last.width, candidate.width),
                    height: ema(last.height, candidate.height),
                    score: candidate.score,
                    rim: ema_rim(last.rim, candidate.rim),
                });
            } else {
                self.streak = 1;
                self.last = Some(candidate);
            }
        } else {
            self.streak = 1;
            self.last = Some(candidate);
        }
        if self.streak >= self.required_samples {
            self.last
        } else {
            None
        }
    }
}

fn center_distance(a: &HoopBox, b: &HoopBox) -> f64 {
    let dx = a.x + a.width / 2.0 - (b.x + b.width / 2.0);
    let dy = a.y + a.height / 2.0 - (b.y + b.height / 2.0);
    (dx * dx + dy * dy).sqrt()
}

fn ema(prev: f64, next: f64) -> f64 {
    prev + (next - prev) * 0.5
}

fn ema_rim(prev: Option<RimEllipse>, next: Option<RimEllipse>) -> Option<RimEllipse> {
    match (prev, next) {
        (Some(p), Some(n)) => Some(RimEllipse {
            cx: ema(p.cx, n.cx),
            cy: ema(p.cy, n.cy),
            rx: ema(p.rx, n.rx),
            ry: ema(p.ry, n.ry),
        }),
        (None, Some(n)) => Some(n),
        (Some(p), None) => Some(p),
        (None, None) => None,
    }
}
