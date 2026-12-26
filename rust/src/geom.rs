//! Court geometry, pinhole camera recovered from the paint corners and zones.

pub const HOOP_X: f64 = 0.0;
pub const HOOP_Z: f64 = 1.575;
pub const RIM_HEIGHT: f64 = 3.05;
pub const RIM_RADIUS_M: f64 = 0.225;
pub const COURT_HALF_WIDTH: f64 = 7.5;
pub const COURT_LENGTH: f64 = 14.0;
pub const PAINT_HALF: f64 = 2.45;
pub const PAINT_LEN: f64 = 5.8;
pub const THREE_RADIUS: f64 = 6.75;
pub const CORNER_X: f64 = 6.6;

pub fn corner_z() -> f64 {
    HOOP_Z + (THREE_RADIUS * THREE_RADIUS - CORNER_X * CORNER_X).sqrt()
}

pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}

/// Round half away from zero (like Python's round on the values we emit).
pub fn round_to(v: f64, decimals: i32) -> f64 {
    let m = 10f64.powi(decimals);
    (v * m).round() / m
}

pub type Mat3 = [[f64; 3]; 3];

pub fn mat3_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    o
}

pub fn mat3_apply(h: &Mat3, x: f64, y: f64) -> (f64, f64) {
    let w = h[2][0] * x + h[2][1] * y + h[2][2];
    if w.abs() < 1e-12 {
        return (f64::NAN, f64::NAN);
    }
    (
        (h[0][0] * x + h[0][1] * y + h[0][2]) / w,
        (h[1][0] * x + h[1][1] * y + h[1][2]) / w,
    )
}

pub fn mat3_inv(m: &Mat3) -> Option<Mat3> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if !det.is_finite() || det.abs() < 1e-18 {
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
    if inv.iter().flatten().all(|v| v.is_finite()) {
        Some(inv)
    } else {
        None
    }
}

/// Solve a square dense linear system with partial pivoting.
pub fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let mut piv = col;
        let mut best = a[col][col].abs();
        for r in (col + 1)..n {
            let v = a[r][col].abs();
            if v > best {
                best = v;
                piv = r;
            }
        }
        if best < 1e-14 {
            return None;
        }
        if piv != col {
            a.swap(piv, col);
            b.swap(piv, col);
        }
        let d = a[col][col];
        for r in (col + 1)..n {
            let f = a[r][col] / d;
            if f != 0.0 {
                for c in col..n {
                    a[r][c] -= f * a[col][c];
                }
                b[r] -= f * b[col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for j in (i + 1)..n {
            s -= a[i][j] * x[j];
        }
        x[i] = s / a[i][i];
    }
    if x.iter().all(|v| v.is_finite()) { Some(x) } else { None }
}

/// Homography mapping 4 source points to 4 destination points (h33 fixed to 1).
pub fn homography_from_4(src: &[[f64; 2]; 4], dst: &[[f64; 2]; 4]) -> Option<Mat3> {
    let mut a = vec![vec![0.0; 8]; 8];
    let mut b = vec![0.0; 8];
    for i in 0..4 {
        let (x, y) = (src[i][0], src[i][1]);
        let (u, v) = (dst[i][0], dst[i][1]);
        let r = 2 * i;
        a[r] = vec![x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y];
        b[r] = u;
        a[r + 1] = vec![0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y];
        b[r + 1] = v;
    }
    let s = solve_dense(a, b)?;
    Some([[s[0], s[1], s[2]], [s[3], s[4], s[5]], [s[6], s[7], 1.0]])
}

/// Homography from N >= 4 correspondences by least squares (h33 fixed to 1).
pub fn homography_lsq(src: &[[f64; 2]], dst: &[[f64; 2]]) -> Option<Mat3> {
    if src.len() < 4 || src.len() != dst.len() {
        return None;
    }
    let mut ata = vec![vec![0.0; 8]; 8];
    let mut atb = vec![0.0; 8];
    for i in 0..src.len() {
        let (x, y) = (src[i][0], src[i][1]);
        let (u, v) = (dst[i][0], dst[i][1]);
        let rows = [[x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y]];
        let rhs = [u, v];
        for k in 0..2 {
            for r in 0..8 {
                atb[r] += rows[k][r] * rhs[k];
                for c in 0..8 {
                    ata[r][c] += rows[k][r] * rows[k][c];
                }
            }
        }
    }
    let s = solve_dense(ata, atb)?;
    Some([[s[0], s[1], s[2]], [s[3], s[4], s[5]], [s[6], s[7], 1.0]])
}

/// Pinhole camera recovered from the 4 paint corners (see the legacy Python `_Camera`).
pub struct Camera {
    pub width: f64,
    pub height: f64,
    pub p3: [[f64; 4]; 3],
    pub h: Mat3,
    pub focal: f64,
    h_cache: std::collections::HashMap<i64, Mat3>,
}

impl Camera {
    pub fn new(paint: &[[f64; 2]; 4], width: f64, height: f64, rim: Option<(f64, f64)>) -> Result<Camera, String> {
        let src_pts = [
            [paint[0][0] * width, paint[0][1] * height],
            [paint[1][0] * width, paint[1][1] * height],
            [paint[2][0] * width, paint[2][1] * height],
            [paint[3][0] * width, paint[3][1] * height],
        ];
        let dst = [[-PAINT_HALF, 0.0], [PAINT_HALF, 0.0], [-PAINT_HALF, PAINT_LEN], [PAINT_HALF, PAINT_LEN]];
        let h = homography_from_4(&src_pts, &dst).ok_or_else(|| "Calibración de pintura degenerada: marca las 4 esquinas de la pintura".to_string())?;
        let g = mat3_inv(&h).ok_or_else(|| "Calibración de pintura degenerada: marca las 4 esquinas de la pintura".to_string())?;
        let cx = width / 2.0;
        let cy = height / 2.0;
        let (u1, v1, c1) = (g[0][0] - cx * g[2][0], g[1][0] - cy * g[2][0], g[2][0]);
        let (u2, v2, c2) = (g[0][1] - cx * g[2][1], g[1][1] - cy * g[2][1], g[2][1]);
        let mut f2: Option<f64> = None;
        let denom = c2 * c2 - c1 * c1;
        if denom.abs() > 1e-12 {
            let cand = (u1 * u1 + v1 * v1 - u2 * u2 - v2 * v2) / denom;
            if cand > 0.0 {
                f2 = Some(cand);
            }
        }
        if f2.is_none() && (c1 * c2).abs() > 1e-12 {
            let cand = -(u1 * u2 + v1 * v2) / (c1 * c2);
            if cand > 0.0 {
                f2 = Some(cand);
            }
        }
        let f2v = match f2 {
            Some(v) if v >= (0.15 * width).powi(2) && v <= (6.0 * width).powi(2) => v,
            _ => (0.9 * width).powi(2),
        };
        let mut f = f2v.sqrt();

        let pose = |focal: f64| -> [[f64; 4]; 3] {
            let k = [[focal, 0.0, cx], [0.0, focal, cy], [0.0, 0.0, 1.0]];
            let kinv = mat3_inv(&k).unwrap_or([[1.0 / focal, 0.0, -cx / focal], [0.0, 1.0 / focal, -cy / focal], [0.0, 0.0, 1.0]]);
            let mut m = mat3_mul(&kinv, &g);
            // M * [0, 0.5*PAINT_LEN, 1] — column-major action on court (x, z, 1)
            let p = [
                m[0][0] * 0.0 + m[0][1] * 0.5 * PAINT_LEN + m[0][2],
                m[1][0] * 0.0 + m[1][1] * 0.5 * PAINT_LEN + m[1][2],
                m[2][0] * 0.0 + m[2][1] * 0.5 * PAINT_LEN + m[2][2],
            ];
            if p[2] < 0.0 {
                for row in m.iter_mut() {
                    for v in row.iter_mut() {
                        *v = -*v;
                    }
                }
            }
            let n0 = (m[0][0].powi(2) + m[1][0].powi(2) + m[2][0].powi(2)).sqrt();
            let n1 = (m[0][1].powi(2) + m[1][1].powi(2) + m[2][1].powi(2)).sqrt();
            let scale = 2.0 / (n0 + n1);
            let r1 = [m[0][0] * scale, m[1][0] * scale, m[2][0] * scale];
            let r2 = [m[0][1] * scale, m[1][1] * scale, m[2][1] * scale];
            let t = [m[0][2] * scale, m[1][2] * scale, m[2][2] * scale];
            let r3 = [r2[1] * r1[2] - r2[2] * r1[1], r2[2] * r1[0] - r2[0] * r1[2], r2[0] * r1[1] - r2[1] * r1[0]];
            // Columns of [r1 r3 r2 t] as a 3x4 matrix, then P3 = K @ R3.
            let r3m = [[r1[0], r3[0], r2[0], t[0]], [r1[1], r3[1], r2[1], t[1]], [r1[2], r3[2], r2[2], t[2]]];
            let mut out = [[0.0; 4]; 3];
            for i in 0..3 {
                for c in 0..4 {
                    out[i][c] = k[i][0] * r3m[0][c] + k[i][1] * r3m[1][c] + k[i][2] * r3m[2][c];
                }
            }
            out
        };

        if let Some((ru_f, rv_f)) = rim {
            let ru = ru_f * width;
            let rv = rv_f * height;
            let proj_err = |p: &[[f64; 4]; 3]| -> Option<f64> {
                let v0 = p[0][0] * HOOP_X + p[0][1] * RIM_HEIGHT + p[0][2] * HOOP_Z + p[0][3];
                let v1 = p[1][0] * HOOP_X + p[1][1] * RIM_HEIGHT + p[1][2] * HOOP_Z + p[1][3];
                let v2 = p[2][0] * HOOP_X + p[2][1] * RIM_HEIGHT + p[2][2] * HOOP_Z + p[2][3];
                if v2 <= 1e-6 {
                    return None;
                }
                Some(((v0 / v2 - ru).powi(2) + (v1 / v2 - rv).powi(2)).sqrt())
            };
            let mut best: Option<(f64, f64)> = None;
            let n = 90;
            let lo = 0.3 * width;
            let hi = 4.0 * width;
            for i in 0..n {
                let cand = lo * (hi / lo).powf(i as f64 / (n - 1) as f64);
                let p = pose(cand);
                if let Some(err) = proj_err(&p) {
                    if best.is_none() || err < best.unwrap().0 {
                        best = Some((err, cand));
                    }
                }
            }
            if let Some((_, b0)) = best {
                let lo2 = b0 * 0.85;
                let hi2 = b0 * 1.15;
                let mut best2 = (f64::INFINITY, b0);
                for i in 0..60 {
                    let cand = lo2 + (hi2 - lo2) * (i as f64 / 59.0);
                    let p = pose(cand);
                    if let Some(err) = proj_err(&p) {
                        if err < best2.0 {
                            best2 = (err, cand);
                        }
                    }
                }
                f = best2.1;
            }
        }
        Ok(Camera { width, height, p3: pose(f), h, focal: f, h_cache: std::collections::HashMap::new() })
    }

    fn hh_inv(&mut self, height: f64) -> Mat3 {
        let key = (height * 1000.0).round() as i64;
        if let Some(m) = self.h_cache.get(&key) {
            return *m;
        }
        let m = [
            [self.p3[0][0], self.p3[0][2], self.p3[0][3] + height * self.p3[0][1]],
            [self.p3[1][0], self.p3[1][2], self.p3[1][3] + height * self.p3[1][1]],
            [self.p3[2][0], self.p3[2][2], self.p3[2][3] + height * self.p3[2][1]],
        ];
        let inv = mat3_inv(&m).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        self.h_cache.insert(key, inv);
        inv
    }

    pub fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64) {
        let inv = self.hh_inv(height);
        let v = [inv[0][0] * px + inv[0][1] * py + inv[0][2], inv[1][0] * px + inv[1][1] * py + inv[1][2], inv[2][0] * px + inv[2][1] * py + inv[2][2]];
        (v[0] / v[2], v[1] / v[2])
    }

    pub fn project(&self, x: f64, y: f64, z: f64) -> Option<(f64, f64)> {
        let v0 = self.p3[0][0] * x + self.p3[0][1] * y + self.p3[0][2] * z + self.p3[0][3];
        let v1 = self.p3[1][0] * x + self.p3[1][1] * y + self.p3[1][2] * z + self.p3[1][3];
        let v2 = self.p3[2][0] * x + self.p3[2][1] * y + self.p3[2][2] * z + self.p3[2][3];
        if v2 <= 1e-6 {
            return None;
        }
        Some((v0 / v2, v1 / v2))
    }
}

// ── Court zones ─────────────────────────────────────────────────────────────
pub fn zone_for(x: f64, z: f64, shot_type: &str) -> &'static str {
    if shot_type == "FT" {
        return "ft";
    }
    let dx = x - HOOP_X;
    let dz = z - HOOP_Z;
    let dist = (dx * dx + dz * dz).sqrt();
    if x.abs() >= CORNER_X && z <= corner_z() {
        return if x < 0.0 { "corner_l" } else { "corner_r" };
    }
    if dist > THREE_RADIUS {
        if x.abs() <= PAINT_HALF {
            return "three_c";
        }
        return if x < 0.0 { "three_l" } else { "three_r" };
    }
    if x.abs() <= PAINT_HALF {
        return if z <= PAINT_LEN { "paint_center" } else { "mid_center" };
    }
    if z - HOOP_Z <= x.abs() {
        return if x < 0.0 { "wing_l_top" } else { "wing_r_top" };
    }
    if x < 0.0 { "wing_l_mid" } else { "wing_r_mid" }
}

pub fn shot_type_for(zone: &str) -> &'static str {
    if zone == "ft" {
        return "FT";
    }
    match zone {
        "corner_l" | "corner_r" | "three_l" | "three_c" | "three_r" => "3P",
        _ => "2P",
    }
}

pub fn points_for(shot_type: &str) -> i64 {
    match shot_type {
        "3P" => 3,
        "FT" => 1,
        _ => 2,
    }
}

pub fn xfg_for(shot_type: &str, zone: &str, distance_m: f64) -> f64 {
    if shot_type == "FT" {
        return 0.76;
    }
    if shot_type == "3P" {
        let base = if zone == "corner_l" || zone == "corner_r" { 0.37 } else { 0.36 };
        return round_to(clamp(base - 0.025 * (distance_m - THREE_RADIUS).max(0.0), 0.22, 0.40), 3);
    }
    round_to(clamp(0.58 - 0.035 * (distance_m - 1.5).max(0.0), 0.30, 0.60), 3)
}

pub fn court_uv(x: f64, z: f64) -> (f64, f64) {
    (
        round_to((x + COURT_HALF_WIDTH) / (2.0 * COURT_HALF_WIDTH), 4),
        round_to(z / COURT_LENGTH, 4),
    )
}

/// Quarter number and remaining clock for an absolute time.
pub fn quarter_clock(t: f64, quarter_seconds: f64, quarters: i64) -> (i64, f64) {
    let q = ((t / quarter_seconds).floor() as i64 + 1).min(quarters);
    let clock = quarter_seconds - (t - (q - 1) as f64 * quarter_seconds);
    (q, clock.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_match_real_court() {
        assert_eq!(zone_for(0.0, 1.0, "2P"), "paint_center");
        assert_eq!(zone_for(2.0, 5.0, "2P"), "paint_center");
        assert_eq!(zone_for(0.0, 6.5, "2P"), "mid_center");
        assert_eq!(zone_for(-3.0, 4.0, "2P"), "wing_l_top");
        assert_eq!(zone_for(-3.0, 6.0, "2P"), "wing_l_mid");
        assert_eq!(zone_for(3.0, 6.0, "2P"), "wing_r_mid");
        assert_eq!(zone_for(0.0, 9.0, "2P"), "three_c");
        assert_eq!(zone_for(-5.0, 8.0, "2P"), "three_l");
        assert_eq!(zone_for(5.0, 8.0, "2P"), "three_r");
        assert_eq!(zone_for(-6.9, 2.0, "2P"), "corner_l");
        assert_eq!(zone_for(6.9, 2.0, "2P"), "corner_r");
        assert_eq!(zone_for(0.0, 5.8, "FT"), "ft");
        assert_eq!(shot_type_for("corner_l"), "3P");
        assert_eq!(shot_type_for("paint_center"), "2P");
        assert_eq!(shot_type_for("ft"), "FT");
        assert_eq!(xfg_for("FT", "ft", 4.6), 0.76);
        assert!(xfg_for("3P", "three_c", 7.0) > 0.2 && xfg_for("3P", "three_c", 7.0) < 0.4);
        assert_eq!(xfg_for("3P", "corner_l", 6.9), xfg_for("3P", "corner_r", 6.9));
    }

    #[test]
    fn homography_round_trip() {
        let src = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];
        let dst = [[-2.45, 0.0], [2.45, 0.0], [2.45, 5.8], [-2.45, 5.8]];
        let h = homography_from_4(&src, &dst).unwrap();
        let p = mat3_apply(&h, 100.0, 50.0);
        assert!((p.0 - 2.45).abs() < 1e-9 && (p.1 - 5.8).abs() < 1e-9, "{p:?}");
        let inv = mat3_inv(&h).unwrap();
        let q = mat3_apply(&inv, 2.45, 5.8);
        assert!((q.0 - 100.0).abs() < 1e-6 && (q.1 - 50.0).abs() < 1e-6);
    }
}
