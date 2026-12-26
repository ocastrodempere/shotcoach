use super::guidance::{is_warm_orange_pixel, RgbaFrame};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallCandidate {
    pub x: f64,
    pub y: f64,
    pub area: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallColor {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Clone, Debug, Default)]
pub struct BallDetectorOptions {
    pub ball_color: Option<BallColor>,
    pub background_alpha: Option<f64>,
    pub motion_threshold: Option<f64>,
    pub min_motion_fraction: Option<f64>,
}

fn is_ball_pixel(r: f64, g: f64, b: f64, ball_color: Option<BallColor>) -> bool {
    if is_warm_orange_pixel(r, g, b) {
        return true;
    }
    let Some(c) = ball_color else {
        return false;
    };
    let dr = r - c.r;
    let dg = g - c.g;
    let db = b - c.b;
    dr * dr + dg * dg + db * db <= 48.0 * 48.0
}

const DEFAULT_ALPHA: f64 = 0.03;
const DEFAULT_MOTION_THRESHOLD: f64 = 40.0;
const DEFAULT_MIN_MOTION_FRACTION: f64 = 0.25;
const OCCLUSION_MOTION_FRACTION: f64 = 0.15;
const OCCLUSION_MAX_FRAMES: u32 = 90;

#[derive(Clone, Debug)]
pub struct BallDetector {
    pub last_frame_occluded: bool,
    occluded_frames: u32,
    alpha: f64,
    threshold: f64,
    min_motion_fraction: f64,
    ball_color: Option<BallColor>,
    background: Option<Vec<f32>>,
    color_mask: Vec<u8>,
    motion_mask: Vec<u8>,
    visited: Vec<u8>,
    stack: Vec<i32>,
    width: usize,
    height: usize,
}

impl Default for BallDetector {
    fn default() -> Self {
        Self::new(BallDetectorOptions::default())
    }
}

impl BallDetector {
    pub fn new(options: BallDetectorOptions) -> Self {
        BallDetector {
            last_frame_occluded: false,
            occluded_frames: 0,
            alpha: options.background_alpha.unwrap_or(DEFAULT_ALPHA),
            threshold: options.motion_threshold.unwrap_or(DEFAULT_MOTION_THRESHOLD),
            min_motion_fraction: options
                .min_motion_fraction
                .unwrap_or(DEFAULT_MIN_MOTION_FRACTION),
            ball_color: options.ball_color,
            background: None,
            color_mask: Vec::new(),
            motion_mask: Vec::new(),
            visited: Vec::new(),
            stack: Vec::new(),
            width: 0,
            height: 0,
        }
    }

    fn ensure_buffers(&mut self, w: usize, h: usize) {
        if self.width == w && self.height == h {
            return;
        }
        self.width = w;
        self.height = h;
        self.background = None;
        self.color_mask = vec![0; w * h];
        self.motion_mask = vec![0; w * h];
        self.visited = vec![0; w * h];
        self.stack = vec![0; w * h];
    }

    pub fn detect(&mut self, frame: &RgbaFrame) -> Vec<BallCandidate> {
        let (w, h) = (frame.width, frame.height);
        let data = &frame.data;
        if w == 0 || h == 0 || data.len() < w * h * 4 {
            return Vec::new();
        }
        self.ensure_buffers(w, h);
        let total = w * h;

        if self.background.is_none() {
            let mut bg = vec![0.0f32; total * 3];
            for i in 0..total {
                let p = i * 4;
                let q = i * 3;
                bg[q] = data[p] as f32;
                bg[q + 1] = data[p + 1] as f32;
                bg[q + 2] = data[p + 2] as f32;
            }
            self.background = Some(bg);
            self.last_frame_occluded = false;
            self.occluded_frames = 0;
            return Vec::new();
        }

        let alpha = self.alpha;
        let threshold = self.threshold;
        let ball_color = self.ball_color;
        let mut mask_indices: Vec<usize> = Vec::new();
        let mut motion_count = 0usize;
        {
            let bg = self.background.as_ref().unwrap();
            let color_mask = &mut self.color_mask;
            let motion_mask = &mut self.motion_mask;
            color_mask.fill(0);
            motion_mask.fill(0);
            for i in 0..total {
                let p = i * 4;
                let r = data[p] as f64;
                let g = data[p + 1] as f64;
                let b = data[p + 2] as f64;
                let q = i * 3;
                let diff = (r - bg[q] as f64).abs()
                    + (g - bg[q + 1] as f64).abs()
                    + (b - bg[q + 2] as f64).abs();
                if diff >= threshold {
                    motion_mask[i] = 1;
                    motion_count += 1;
                }
                if is_ball_pixel(r, g, b, ball_color) {
                    color_mask[i] = 1;
                    mask_indices.push(i);
                }
            }
        }

        self.last_frame_occluded = motion_count as f64 / total as f64 > OCCLUSION_MOTION_FRACTION;
        if self.last_frame_occluded {
            self.occluded_frames += 1;
            if self.occluded_frames >= OCCLUSION_MAX_FRAMES {
                let bg = self.background.as_mut().unwrap();
                for i in 0..total {
                    let p = i * 4;
                    let q = i * 3;
                    bg[q] = data[p] as f32;
                    bg[q + 1] = data[p + 1] as f32;
                    bg[q + 2] = data[p + 2] as f32;
                }
                self.occluded_frames = 0;
                self.last_frame_occluded = false;
            }
            return Vec::new();
        }
        self.occluded_frames = 0;

        {
            let bg = self.background.as_mut().unwrap();
            for i in 0..total {
                let p = i * 4;
                let q = i * 3;
                bg[q] = (bg[q] as f64 + (data[p] as f64 - bg[q] as f64) * alpha) as f32;
                bg[q + 1] =
                    (bg[q + 1] as f64 + (data[p + 1] as f64 - bg[q + 1] as f64) * alpha) as f32;
                bg[q + 2] =
                    (bg[q + 2] as f64 + (data[p + 2] as f64 - bg[q + 2] as f64) * alpha) as f32;
            }
        }

        let visited = &mut self.visited;
        visited.fill(0);
        let stack = &mut self.stack;
        let color_mask = &self.color_mask;
        let motion_mask = &self.motion_mask;
        let min_area = 6usize.max((total as f64 * 0.000035).round() as usize);
        let max_area = 80usize.max((total as f64 * 0.0011).round() as usize);
        let mut candidates: Vec<BallCandidate> = Vec::new();

        for &start in &mask_indices {
            if visited[start] != 0 {
                continue;
            }
            let mut sp = 0usize;
            stack[sp] = start as i32;
            sp += 1;
            visited[start] = 1;
            let mut area = 0usize;
            let mut moving = 0usize;
            let mut min_x = w;
            let mut max_x: isize = -1;
            let mut min_y = h;
            let mut max_y: isize = -1;
            let mut sum_x = 0usize;
            let mut sum_y = 0usize;
            while sp > 0 {
                sp -= 1;
                let idx = stack[sp] as usize;
                let x = idx % w;
                let y = idx / w;
                area += 1;
                if motion_mask[idx] != 0 {
                    moving += 1;
                }
                sum_x += x;
                sum_y += y;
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
                if x > 0 && color_mask[idx - 1] != 0 && visited[idx - 1] == 0 {
                    visited[idx - 1] = 1;
                    stack[sp] = (idx - 1) as i32;
                    sp += 1;
                }
                if x < w - 1 && color_mask[idx + 1] != 0 && visited[idx + 1] == 0 {
                    visited[idx + 1] = 1;
                    stack[sp] = (idx + 1) as i32;
                    sp += 1;
                }
                if y > 0 && color_mask[idx - w] != 0 && visited[idx - w] == 0 {
                    visited[idx - w] = 1;
                    stack[sp] = (idx - w) as i32;
                    sp += 1;
                }
                if y < h - 1 && color_mask[idx + w] != 0 && visited[idx + w] == 0 {
                    visited[idx + w] = 1;
                    stack[sp] = (idx + w) as i32;
                    sp += 1;
                }
            }
            if area < min_area || area > max_area {
                continue;
            }
            let bw = (max_x.max(0) as usize + 1).saturating_sub(min_x);
            let bh = (max_y.max(0) as usize + 1).saturating_sub(min_y);
            if bw < 2 || bh < 2 {
                continue;
            }
            let aspect = bw as f64 / bh as f64;
            let fill = area as f64 / (bw * bh) as f64;
            if !(0.35..=2.8).contains(&aspect) || fill < 0.22 {
                continue;
            }
            if (moving as f64 / area as f64) < self.min_motion_fraction {
                continue;
            }
            candidates.push(BallCandidate {
                x: sum_x as f64 / area as f64 / w as f64,
                y: sum_y as f64 / area as f64 / h as f64,
                area,
            });
        }
        candidates
    }
}
