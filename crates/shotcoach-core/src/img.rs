//! Image primitives shared by the video pipelines: RGB frames, OpenCV-compatible
//! HSV conversion, masks, morphology, connected components, geometry, drawing
//! and JPEG encoding.

use anyhow::{anyhow, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    /// RGB24, row-major, `width * height * 3` bytes.
    pub data: Vec<u8>,
}

impl Frame {
    pub fn new(width: usize, height: usize, fill: [u8; 3]) -> Self {
        let mut data = vec![0u8; width * height * 3];
        for px in data.chunks_exact_mut(3) {
            px.copy_from_slice(&fill);
        }
        Frame {
            width,
            height,
            data,
        }
    }

    pub fn from_rgb(width: usize, height: usize, data: Vec<u8>) -> Self {
        assert_eq!(data.len(), width * height * 3);
        Frame {
            width,
            height,
            data,
        }
    }

    #[inline]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    #[inline]
    pub fn set_pixel(&mut self, x: usize, y: usize, rgb: [u8; 3]) {
        if x < self.width && y < self.height {
            let i = (y * self.width + x) * 3;
            self.data[i] = rgb[0];
            self.data[i + 1] = rgb[1];
            self.data[i + 2] = rgb[2];
        }
    }

    pub fn to_gray(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.width * self.height];
        for (i, px) in self.data.chunks_exact(3).enumerate() {
            out[i] =
                (0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64).round() as u8;
        }
        out
    }
}

/// OpenCV-compatible 8-bit HSV conversion (H 0..179, S 0..255, V 0..255).
#[inline]
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let rf = r as f32;
    let gf = g as f32;
    let bf = b as f32;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let v = max;
    let delta = max - min;
    let s = if max <= 0.0 { 0.0 } else { 255.0 * delta / max };
    let h = if delta <= 0.0 {
        0.0
    } else if max == rf {
        60.0 * (gf - bf) / delta
    } else if max == gf {
        120.0 + 60.0 * (bf - rf) / delta
    } else {
        240.0 + 60.0 * (rf - gf) / delta
    };
    let mut h = if h < 0.0 { h + 360.0 } else { h };
    if h >= 360.0 {
        h -= 360.0;
    }
    let h8 = (h / 2.0).round() as i32;
    let h8 = if h8 >= 180 { 0 } else { h8 as u8 };
    (
        h8,
        s.round().clamp(0.0, 255.0) as u8,
        v.round().clamp(0.0, 255.0) as u8,
    )
}

/// Mask (0/255) of pixels whose HSV lies inside `[lo, hi]` (inclusive).
pub fn hsv_in_range(frame: &Frame, lo: [u8; 3], hi: [u8; 3]) -> Vec<u8> {
    let mut mask = vec![0u8; frame.width * frame.height];
    for (i, px) in frame.data.chunks_exact(3).enumerate() {
        let (h, s, v) = rgb_to_hsv(px[0], px[1], px[2]);
        if h >= lo[0] && h <= hi[0] && s >= lo[1] && s <= hi[1] && v >= lo[2] && v <= hi[2] {
            mask[i] = 255;
        }
    }
    mask
}

/// Separable rectangular min/max filter (erode/dilate) with skipped borders.
fn morph(mask: &[u8], w: usize, h: usize, k: usize, erode: bool) -> Vec<u8> {
    let r = (k / 2) as isize;
    if r == 0 {
        return mask.to_vec();
    }
    let mut tmp = vec![0u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut best = if erode { 255u8 } else { 0u8 };
            let x0 = (x as isize - r).max(0) as usize;
            let x1 = (x as isize + r).min(w as isize - 1) as usize;
            for xx in x0..=x1 {
                let v = mask[row + xx];
                if erode {
                    if v < best {
                        best = v;
                    }
                } else if v > best {
                    best = v;
                }
            }
            tmp[row + x] = best;
        }
    }
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = (y as isize - r).max(0) as usize;
        let y1 = (y as isize + r).min(h as isize - 1) as usize;
        for x in 0..w {
            let mut best = if erode { 255u8 } else { 0u8 };
            for yy in y0..=y1 {
                let v = tmp[yy * w + x];
                if erode {
                    if v < best {
                        best = v;
                    }
                } else if v > best {
                    best = v;
                }
            }
            out[y * w + x] = best;
        }
    }
    out
}

/// Integer-only equivalent of `hsv_in_range` for warm-orange ranges where the
/// red channel is the maximum (OpenCV hue 0..30). Matches the rounded 8-bit
/// HSV conversion exactly and is ~10x faster than the float path.
pub fn warm_mask_fast(frame: &Frame, h_lo: u8, h_hi: u8, s_min: u8, v_min: u8) -> Vec<u8> {
    let mut mask = vec![0u8; frame.width * frame.height];
    let h_lo2 = 2 * h_lo as i32 - 1;
    let h_hi2 = 2 * h_hi as i32 + 1;
    let s2 = 2 * s_min as i32 - 1;
    let v_min = v_min as i32;
    for (i, px) in frame.data.chunks_exact(3).enumerate() {
        let r = px[0] as i32;
        let g = px[1] as i32;
        let b = px[2] as i32;
        let max = r.max(g).max(b);
        if max < v_min || max != r {
            continue;
        }
        let min = r.min(g).min(b);
        let delta = max - min;
        if delta <= 0 {
            continue;
        }
        if 510 * delta < s2 * max {
            continue;
        }
        let gb = g - b;
        if gb < 0 {
            continue;
        }
        let num = 60 * gb;
        if num < h_lo2 * delta || num >= h_hi2 * delta {
            continue;
        }
        mask[i] = 255;
    }
    mask
}

pub fn erode(mask: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    morph(mask, w, h, k, true)
}

pub fn dilate(mask: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    morph(mask, w, h, k, false)
}

pub fn morph_open(mask: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    dilate(&erode(mask, w, h, k), w, h, k)
}

pub fn morph_close(mask: &[u8], w: usize, h: usize, k: usize) -> Vec<u8> {
    erode(&dilate(mask, w, h, k), w, h, k)
}

#[derive(Clone, Debug)]
pub struct Component {
    pub area: usize,
    pub sum_x: f64,
    pub sum_y: f64,
    pub min_x: usize,
    pub max_x: usize,
    pub min_y: usize,
    pub max_y: usize,
    /// Pixels with at least one 4-neighbour outside the component (or image edge).
    pub boundary: Vec<(f64, f64)>,
}

impl Component {
    pub fn centroid(&self) -> (f64, f64) {
        (self.sum_x / self.area as f64, self.sum_y / self.area as f64)
    }
}

/// 8-connected components of a non-zero mask.
pub fn connected_components(mask: &[u8], w: usize, h: usize) -> Vec<Component> {
    let mut visited = vec![false; w * h];
    let mut stack: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for start in 0..w * h {
        if mask[start] == 0 || visited[start] {
            continue;
        }
        visited[start] = true;
        stack.push(start);
        let mut comp = Component {
            area: 0,
            sum_x: 0.0,
            sum_y: 0.0,
            min_x: w,
            max_x: 0,
            min_y: h,
            max_y: 0,
            boundary: Vec::new(),
        };
        while let Some(idx) = stack.pop() {
            let x = idx % w;
            let y = idx / w;
            comp.area += 1;
            comp.sum_x += x as f64;
            comp.sum_y += y as f64;
            comp.min_x = comp.min_x.min(x);
            comp.max_x = comp.max_x.max(x);
            comp.min_y = comp.min_y.min(y);
            comp.max_y = comp.max_y.max(y);
            let mut on_boundary = false;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    on_boundary = true;
                    continue;
                }
                let nidx = ny as usize * w + nx as usize;
                if mask[nidx] == 0 {
                    on_boundary = true;
                }
            }
            if on_boundary {
                comp.boundary.push((x as f64, y as f64));
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let nidx = ny as usize * w + nx as usize;
                    if mask[nidx] != 0 && !visited[nidx] {
                        visited[nidx] = true;
                        stack.push(nidx);
                    }
                }
            }
        }
        out.push(comp);
    }
    out
}

/// Minimum enclosing circle (Welzl's algorithm, deterministic order).
pub fn min_enclosing_circle(points: &[(f64, f64)]) -> (f64, f64, f64) {
    if points.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    fn circle_from2(a: (f64, f64), b: (f64, f64)) -> (f64, f64, f64) {
        let cx = (a.0 + b.0) / 2.0;
        let cy = (a.1 + b.1) / 2.0;
        let r = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / 2.0;
        (cx, cy, r)
    }
    fn circle_from3(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> (f64, f64, f64) {
        let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
        if d.abs() < 1e-12 {
            // Collinear: use the farthest pair.
            let ab = circle_from2(a, b);
            let ac = circle_from2(a, c);
            let bc = circle_from2(b, c);
            let mut best = ab;
            if ac.2 > best.2 {
                best = ac;
            }
            if bc.2 > best.2 {
                best = bc;
            }
            return best;
        }
        let a2 = a.0 * a.0 + a.1 * a.1;
        let b2 = b.0 * b.0 + b.1 * b.1;
        let c2 = c.0 * c.0 + c.1 * c.1;
        let ux = (a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d;
        let uy = (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d;
        let r = ((a.0 - ux).powi(2) + (a.1 - uy).powi(2)).sqrt();
        (ux, uy, r)
    }
    fn contains(c: (f64, f64, f64), p: (f64, f64)) -> bool {
        (p.0 - c.0).powi(2) + (p.1 - c.1).powi(2) <= c.2 * c.2 + 1e-9
    }
    fn welzl(pts: &[(f64, f64)], n: usize, boundary: &mut Vec<(f64, f64)>) -> (f64, f64, f64) {
        if n == 0 || boundary.len() == 3 {
            return match boundary.len() {
                0 => (0.0, 0.0, 0.0),
                1 => (boundary[0].0, boundary[0].1, 0.0),
                2 => circle_from2(boundary[0], boundary[1]),
                _ => circle_from3(boundary[0], boundary[1], boundary[2]),
            };
        }
        let p = pts[n - 1];
        let c = welzl(pts, n - 1, boundary);
        if contains(c, p) {
            return c;
        }
        boundary.push(p);
        let c = welzl(pts, n - 1, boundary);
        boundary.pop();
        c
    }
    // Iterative incremental variant (avoids deep recursion on large boundaries).
    let mut c = (points[0].0, points[0].1, 0.0);
    for i in 1..points.len() {
        if contains(c, points[i]) {
            continue;
        }
        c = (points[i].0, points[i].1, 0.0);
        for j in 0..i {
            if contains(c, points[j]) {
                continue;
            }
            c = circle_from2(points[i], points[j]);
            for k in 0..j {
                if contains(c, points[k]) {
                    continue;
                }
                c = circle_from3(points[i], points[j], points[k]);
            }
        }
    }
    let _ = welzl;
    c
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeMode {
    Bilinear,
    Area,
}

/// Resize an RGB frame. `Area` averages source coverage (used for downscales);
/// `Bilinear` matches OpenCV's INTER_LINEAR.
pub fn resize(frame: &Frame, new_w: usize, new_h: usize, mode: ResizeMode) -> Frame {
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    if new_w == frame.width && new_h == frame.height {
        return frame.clone();
    }
    let mut out = vec![0u8; new_w * new_h * 3];
    let sw = frame.width as f64;
    let sh = frame.height as f64;
    let dw = new_w as f64;
    let dh = new_h as f64;
    match mode {
        ResizeMode::Bilinear => {
            let scale_x = sw / dw;
            let scale_y = sh / dh;
            for y in 0..new_h {
                let sy = ((y as f64 + 0.5) * scale_y - 0.5).max(0.0);
                let y0 = sy.floor() as usize;
                let y1 = (y0 + 1).min(frame.height - 1);
                let fy = sy - y0 as f64;
                for x in 0..new_w {
                    let sx = ((x as f64 + 0.5) * scale_x - 0.5).max(0.0);
                    let x0 = sx.floor() as usize;
                    let x1 = (x0 + 1).min(frame.width - 1);
                    let fx = sx - x0 as f64;
                    let p00 = frame.pixel(x0.min(frame.width - 1), y0);
                    let p10 = frame.pixel(x1, y0);
                    let p01 = frame.pixel(x0.min(frame.width - 1), y1);
                    let p11 = frame.pixel(x1, y1);
                    let o = (y * new_w + x) * 3;
                    for c in 0..3 {
                        let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
                        let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
                        out[o + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        ResizeMode::Area => {
            let scale_x = sw / dw;
            let scale_y = sh / dh;
            for y in 0..new_h {
                let y0 = y as f64 * scale_y;
                let y1 = (y + 1) as f64 * scale_y;
                let iy0 = y0.floor() as usize;
                let iy1 = (y1.ceil() as usize).min(frame.height);
                for x in 0..new_w {
                    let x0 = x as f64 * scale_x;
                    let x1 = (x + 1) as f64 * scale_x;
                    let ix0 = x0.floor() as usize;
                    let ix1 = (x1.ceil() as usize).min(frame.width);
                    let mut acc = [0.0f64; 3];
                    let mut wsum = 0.0f64;
                    for sy in iy0..iy1 {
                        let wy = (y1.min((sy + 1) as f64) - y0.max(sy as f64)).max(0.0);
                        if wy <= 0.0 {
                            continue;
                        }
                        for sx in ix0..ix1 {
                            let wx = (x1.min((sx + 1) as f64) - x0.max(sx as f64)).max(0.0);
                            if wx <= 0.0 {
                                continue;
                            }
                            let wgt = wx * wy;
                            let p = frame.pixel(sx, sy);
                            acc[0] += p[0] as f64 * wgt;
                            acc[1] += p[1] as f64 * wgt;
                            acc[2] += p[2] as f64 * wgt;
                            wsum += wgt;
                        }
                    }
                    let o = (y * new_w + x) * 3;
                    if wsum > 0.0 {
                        for c in 0..3 {
                            out[o + c] = (acc[c] / wsum).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }
    Frame::from_rgb(new_w, new_h, out)
}

pub type Mat3 = [[f64; 3]; 3];

pub fn mat3_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

pub fn mat3_inv(m: &Mat3) -> Option<Mat3> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-15 || !det.is_finite() {
        return None;
    }
    let inv = [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) / det,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / det,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / det,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) / det,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / det,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / det,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / det,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det,
        ],
    ];
    if inv.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    Some(inv)
}

pub fn apply_h(h: &Mat3, x: f64, y: f64) -> (f64, f64) {
    let vx = h[0][0] * x + h[0][1] * y + h[0][2];
    let vy = h[1][0] * x + h[1][1] * y + h[1][2];
    let vw = h[2][0] * x + h[2][1] * y + h[2][2];
    if vw.abs() < 1e-9 {
        return (f64::NAN, f64::NAN);
    }
    (vx / vw, vy / vw)
}

pub fn map_points(h: &Mat3, pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    pts.iter().map(|&(x, y)| apply_h(h, x, y)).collect()
}

/// Solve a dense linear system `a x = b` with partial pivoting.
pub fn solve_linear(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let mut pivot = col;
        for row in col + 1..n {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pv = a[col][col];
        for row in col + 1..n {
            let factor = a[row][col] / pv;
            if factor == 0.0 {
                continue;
            }
            for k in col..n {
                a[row][k] -= factor * a[col][k];
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = vec![0.0f64; n];
    for i in (0..n).rev() {
        let mut sum = b[i];
        for j in i + 1..n {
            sum -= a[i][j] * x[j];
        }
        x[i] = sum / a[i][i];
    }
    if x.iter().any(|v| !v.is_finite()) {
        return None;
    }
    Some(x)
}

/// Homography mapping four source points to four destination points.
pub fn perspective_transform(src: &[(f64, f64); 4], dst: &[(f64, f64); 4]) -> Option<Mat3> {
    let mut a = vec![vec![0.0f64; 8]; 8];
    let mut b = vec![0.0f64; 8];
    for i in 0..4 {
        let (x, y) = src[i];
        let (u, v) = dst[i];
        a[2 * i] = vec![x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u];
        b[2 * i] = u;
        a[2 * i + 1] = vec![0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v];
        b[2 * i + 1] = v;
    }
    let h = solve_linear(a, b)?;
    Some([[h[0], h[1], h[2]], [h[3], h[4], h[5]], [h[6], h[7], 1.0]])
}

/// Warp a frame with homography `h` (src -> dst) using bilinear sampling.
pub fn warp_perspective(
    frame: &Frame,
    h: &Mat3,
    out_w: usize,
    out_h: usize,
    replicate: bool,
) -> Frame {
    let inv = match mat3_inv(h) {
        Some(inv) => inv,
        None => return Frame::new(out_w, out_h, [0, 0, 0]),
    };
    let mut out = vec![0u8; out_w * out_h * 3];
    for y in 0..out_h {
        for x in 0..out_w {
            let (sx, sy) = apply_h(&inv, x as f64, y as f64);
            let o = (y * out_w + x) * 3;
            if !sx.is_finite() || !sy.is_finite() {
                continue;
            }
            if !replicate
                && (sx < 0.0
                    || sy < 0.0
                    || sx > (frame.width - 1) as f64
                    || sy > (frame.height - 1) as f64)
            {
                continue;
            }
            let sx = sx.clamp(0.0, (frame.width - 1) as f64);
            let sy = sy.clamp(0.0, (frame.height - 1) as f64);
            let x0 = sx.floor() as usize;
            let y0 = sy.floor() as usize;
            let x1 = (x0 + 1).min(frame.width - 1);
            let y1 = (y0 + 1).min(frame.height - 1);
            let fx = sx - x0 as f64;
            let fy = sy - y0 as f64;
            let p00 = frame.pixel(x0, y0);
            let p10 = frame.pixel(x1, y0);
            let p01 = frame.pixel(x0, y1);
            let p11 = frame.pixel(x1, y1);
            for c in 0..3 {
                let top = p00[c] as f64 * (1.0 - fx) + p10[c] as f64 * fx;
                let bot = p01[c] as f64 * (1.0 - fx) + p11[c] as f64 * fx;
                out[o + c] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Frame::from_rgb(out_w, out_h, out)
}

// ── Drawing ─────────────────────────────────────────────────────────────────

pub fn draw_line(
    frame: &mut Frame,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    rgb: [u8; 3],
    thickness: i32,
) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    let r = (thickness - 1).max(0) / 2;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = (x0 as f64 + (x1 - x0) as f64 * t).round() as i32;
        let y = (y0 as f64 + (y1 - y0) as f64 * t).round() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let px = x + dx;
                let py = y + dy;
                if px >= 0 && py >= 0 && (px as usize) < frame.width && (py as usize) < frame.height
                {
                    frame.set_pixel(px as usize, py as usize, rgb);
                }
            }
        }
    }
}

pub fn draw_polyline(frame: &mut Frame, pts: &[(f64, f64)], rgb: [u8; 3], thickness: i32) {
    for pair in pts.windows(2) {
        draw_line(
            frame,
            pair[0].0.round() as i32,
            pair[0].1.round() as i32,
            pair[1].0.round() as i32,
            pair[1].1.round() as i32,
            rgb,
            thickness,
        );
    }
}

pub fn draw_circle(frame: &mut Frame, cx: i32, cy: i32, radius: i32, rgb: [u8; 3], thickness: i32) {
    if radius <= 0 {
        return;
    }
    if thickness < 0 {
        let r2 = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= r2 {
                    let x = cx + dx;
                    let y = cy + dy;
                    if x >= 0 && y >= 0 && (x as usize) < frame.width && (y as usize) < frame.height
                    {
                        frame.set_pixel(x as usize, y as usize, rgb);
                    }
                }
            }
        }
    } else {
        let steps = (radius as f64 * 8.0).ceil() as i32;
        let mut prev: Option<(i32, i32)> = None;
        for i in 0..=steps {
            let a = 2.0 * std::f64::consts::PI * i as f64 / steps as f64;
            let x = cx + (radius as f64 * a.cos()).round() as i32;
            let y = cy + (radius as f64 * a.sin()).round() as i32;
            if let Some((px, py)) = prev {
                draw_line(frame, px, py, x, y, rgb, thickness);
            }
            prev = Some((x, y));
        }
    }
}

pub fn fill_rect(frame: &mut Frame, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]) {
    for yy in y..y + h {
        for xx in x..x + w {
            if xx >= 0 && yy >= 0 && (xx as usize) < frame.width && (yy as usize) < frame.height {
                frame.set_pixel(xx as usize, yy as usize, rgb);
            }
        }
    }
}

/// Scanline even-odd polygon fill.
pub fn fill_polygon(frame: &mut Frame, pts: &[(f64, f64)], rgb: [u8; 3]) {
    if pts.len() < 3 {
        return;
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pts {
        min_y = min_y.min(p.1);
        max_y = max_y.max(p.1);
    }
    let y0 = (min_y.floor() as i64).max(0);
    let y1 = (max_y.ceil() as i64).min(frame.height as i64 - 1);
    for y in y0..=y1 {
        let sy = y as f64 + 0.5;
        let mut xs: Vec<f64> = Vec::new();
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            if (a.1 <= sy && b.1 > sy) || (b.1 <= sy && a.1 > sy) {
                let t = (sy - a.1) / (b.1 - a.1);
                xs.push(a.0 + t * (b.0 - a.0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut i = 0;
        while i + 1 < xs.len() {
            let xa = (xs[i].ceil() as i64).max(0);
            let xb = (xs[i + 1].floor() as i64).min(frame.width as i64 - 1);
            for x in xa..=xb {
                frame.set_pixel(x as usize, y as usize, rgb);
            }
            i += 2;
        }
    }
}

/// Minimal 5x7 bitmap font for the annotation text (digits, letters, punctuation).
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_lowercase() {
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        'a' => [0x00, 0x00, 0x0e, 0x01, 0x0f, 0x11, 0x0f],
        'c' => [0x00, 0x00, 0x0e, 0x10, 0x10, 0x11, 0x0e],
        'd' => [0x01, 0x01, 0x0d, 0x13, 0x11, 0x11, 0x0f],
        'e' => [0x00, 0x00, 0x0e, 0x11, 0x1f, 0x10, 0x0e],
        'g' => [0x00, 0x0f, 0x11, 0x11, 0x0f, 0x01, 0x0e],
        'r' => [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        ' ' => [0x00; 7],
        _ => [0x00; 7],
    }
}

pub fn draw_text(frame: &mut Frame, text: &str, x: i32, y: i32, scale: i32, rgb: [u8; 3]) {
    let scale = scale.max(1);
    let mut cx = x;
    for ch in text.chars() {
        let rows = glyph(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if bits & (1 << (4 - rx)) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + rx * scale + sx;
                            let py = y + ry as i32 * scale + sy;
                            if px >= 0
                                && py >= 0
                                && (px as usize) < frame.width
                                && (py as usize) < frame.height
                            {
                                frame.set_pixel(px as usize, py as usize, rgb);
                            }
                        }
                    }
                }
            }
        }
        cx += 6 * scale;
    }
}

// ── JPEG ────────────────────────────────────────────────────────────────────

pub fn encode_jpeg(frame: &Frame, quality: u8) -> Result<Vec<u8>> {
    use image::codecs::jpeg::JpegEncoder;
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut buf, quality);
    encoder.write_image(
        &frame.data,
        frame.width as u32,
        frame.height as u32,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(buf)
}

pub fn decode_image(bytes: &[u8]) -> Result<Frame> {
    let img = image::load_from_memory(bytes).map_err(|e| anyhow!("decode image: {e}"))?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    Ok(Frame::from_rgb(w, h, rgb.into_raw()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn warm_mask_fast_matches_hsv_in_range() {
        use super::*;
        let mut data = Vec::new();
        let mut colors = Vec::new();
        for r in (0..=255).step_by(5) {
            for g in (0..=255).step_by(5) {
                for b in (0..=255).step_by(5) {
                    data.extend_from_slice(&[r as u8, g as u8, b as u8]);
                    colors.push((r as u8, g as u8, b as u8));
                }
            }
        }
        let w = colors.len();
        let frame = Frame::from_rgb(w, 1, data);
        for (lo, hi) in [
            ([5u8, 70, 70], [24u8, 255, 255]),
            ([7, 80, 80], [20, 255, 255]),
        ] {
            let slow = hsv_in_range(&frame, lo, hi);
            let fast = warm_mask_fast(&frame, lo[0], hi[0], lo[1], lo[2]);
            for (i, &(r, g, b)) in colors.iter().enumerate() {
                assert_eq!(slow[i], fast[i], "color ({r},{g},{b}) range {lo:?}-{hi:?}");
            }
        }
    }

    use super::*;

    #[test]
    fn orange_hsv_matches_opencv_range() {
        let (h, s, v) = rgb_to_hsv(255, 127, 0);
        assert!((7..=20).contains(&h), "h={h}");
        assert_eq!(s, 255);
        assert_eq!(v, 255);
    }

    #[test]
    fn perspective_roundtrip() {
        let src = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];
        let dst = [(10.0, 5.0), (90.0, 8.0), (95.0, 45.0), (5.0, 48.0)];
        let h = perspective_transform(&src, &dst).unwrap();
        for i in 0..4 {
            let (x, y) = apply_h(&h, src[i].0, src[i].1);
            assert!((x - dst[i].0).abs() < 1e-6 && (y - dst[i].1).abs() < 1e-6);
        }
        let inv = mat3_inv(&h).unwrap();
        let (x, y) = apply_h(&inv, dst[2].0, dst[2].1);
        assert!((x - src[2].0).abs() < 1e-6 && (y - src[2].1).abs() < 1e-6);
    }

    #[test]
    fn min_enclosing_circle_of_disk() {
        let mut pts = Vec::new();
        for y in 0..21 {
            for x in 0..21 {
                if (x as f64 - 10.0).powi(2) + (y as f64 - 10.0).powi(2) <= 100.0 {
                    pts.push((x as f64, y as f64));
                }
            }
        }
        let (cx, cy, r) = min_enclosing_circle(&pts);
        assert!((cx - 10.0).abs() < 0.6 && (cy - 10.0).abs() < 0.6);
        assert!((r - 10.0).abs() < 0.8, "r={r}");
    }
}
