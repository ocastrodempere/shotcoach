//! Flight segmentation, physical 3D parabola reconstruction and shot classification.

use crate::geom::{Camera, HOOP_X, HOOP_Z, RIM_HEIGHT, RIM_RADIUS_M};

pub type Pt = (i32, f64, f64);
const G: f64 = 9.81;
const HUBER_PX: f64 = 3.0;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub outcome: &'static str,
    pub miss_type: Option<&'static str>,
    pub release: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub dt_rel: f64,
    pub apex_height: f64,
    pub apex_distance: f64,
    pub t_rim: f64,
    pub entry_angle: f64,
    pub release_angle: f64,
    pub target: (f64, f64),
    pub distance: f64,
    pub rms: f64,
    pub start_frame: i32,
    pub end_frame: i32,
    pub order: i64,
}

pub struct Fit2d {
    pub frame0: f64,
    pub t_end: f64,
    pub x0: f64,
    pub vx: f64,
    pub y0: f64,
    pub vy: f64,
    pub ay: f64,
    pub t_apex: f64,
    pub y_apex: f64,
    pub rms: f64,
}

/// Linear least squares slope/intercept of y over x.
fn linfit(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for i in 0..x.len() {
        num += (x[i] - mx) * (y[i] - my);
        den += (x[i] - mx) * (x[i] - mx);
    }
    let slope = if den.abs() > 1e-18 { num / den } else { 0.0 };
    (slope, my - slope * mx)
}

/// Quadratic fit y = c0 + c1*t + c2*t^2, returned as (c2, c1, c0) like numpy.polyfit.
fn quadfit(t: &[f64], y: &[f64]) -> Option<(f64, f64, f64)> {
    let mut ata = vec![vec![0.0; 3]; 3];
    let mut atb = vec![0.0; 3];
    for i in 0..t.len() {
        let row = [t[i] * t[i], t[i], 1.0];
        for r in 0..3 {
            atb[r] += row[r] * y[i];
            for c in 0..3 {
                ata[r][c] += row[r] * row[c];
            }
        }
    }
    let s = crate::geom::solve_dense(ata, atb)?;
    Some((s[0], s[1], s[2]))
}

pub fn fit_window(run: &[Pt], a: usize, b: usize, fps: f64) -> Option<Fit2d> {
    let sl = &run[a..=b];
    if sl.len() < 4 {
        return None;
    }
    let frames: Vec<f64> = sl.iter().map(|p| p.0 as f64).collect();
    let xs: Vec<f64> = sl.iter().map(|p| p.1).collect();
    let ys: Vec<f64> = sl.iter().map(|p| p.2).collect();
    let t: Vec<f64> = frames.iter().map(|f| (f - frames[0]) / fps).collect();
    if *t.last().unwrap() <= 0.05 {
        return None;
    }
    let (vx, x0) = linfit(&t, &xs);
    let (ay, vy, y0) = quadfit(&t, &ys)?;
    if ay <= 1e-3 {
        return None;
    }
    let t_apex = -vy / (2.0 * ay);
    let t_end = *t.last().unwrap();
    if !(t_apex > 0.02 && t_apex < t_end - 0.02) {
        return None;
    }
    let mut sse = 0.0;
    for i in 0..t.len() {
        let r = ys[i] - (y0 + vy * t[i] + ay * t[i] * t[i]);
        sse += r * r;
    }
    let rms = (sse / t.len() as f64).sqrt();
    let y_apex = y0 + vy * t_apex + ay * t_apex * t_apex;
    Some(Fit2d { frame0: frames[0], t_end, x0, vx, y0, vy, ay, t_apex, y_apex, rms })
}

/// Split a tracked run into flight windows (release -> first bounce/stop).
pub fn flight_windows(run: &[Pt], fps: f64, height: f64) -> Vec<(usize, usize)> {
    let n = run.len();
    if n < 5 {
        return Vec::new();
    }
    let ys: Vec<f64> = run.iter().map(|p| p.2).collect();
    let mut apexes: Vec<usize> = Vec::new();
    for i in 1..n - 1 {
        if ys[i] <= ys[i - 1] && ys[i] <= ys[i + 1] {
            apexes.push(i);
        }
    }
    let mut amin = 0usize;
    for i in 1..n {
        if ys[i] < ys[amin] {
            amin = i;
        }
    }
    apexes.push(amin);
    apexes.sort_unstable();
    apexes.dedup();
    apexes.sort_by(|&i, &j| ys[i].partial_cmp(&ys[j]).unwrap_or(std::cmp::Ordering::Equal));

    let rms_limit = (0.018 * height).max(4.0);
    let rise_min = (0.02 * height).max(5.0);
    let mut windows = Vec::new();
    let mut used = vec![false; n];
    for apex in apexes {
        if used[apex] {
            continue;
        }
        let mut a = apex.saturating_sub(2);
        let mut b = (apex + 2).min(n - 1);
        let Some(mut fit) = fit_window(run, a, b, fps) else { continue };
        if fit.rms > rms_limit {
            continue;
        }
        loop {
            let mut grew = false;
            if a > 0 && (b - a) < 45 {
                if let Some(f2) = fit_window(run, a - 1, b, fps) {
                    if f2.rms <= rms_limit {
                        a -= 1;
                        fit = f2;
                        grew = true;
                    }
                }
            }
            if b < n - 1 && (b - a) < 45 {
                if let Some(f2) = fit_window(run, a, b + 1, fps) {
                    if f2.rms <= rms_limit {
                        b += 1;
                        fit = f2;
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
        if b - a + 1 < 5 {
            continue;
        }
        if fit.y0 - fit.y_apex < rise_min {
            continue;
        }
        for u in used.iter_mut().take(b + 1).skip(a) {
            *u = true;
        }
        windows.push((a, b));
    }
    windows
}

// ── 3D physical parabola fit (Levenberg–Marquardt) ──────────────────────────
type Sol = [f64; 7]; // x, y, z, vx, vy, vz, dt_rel

fn project_residuals(sol: &Sol, t: &[f64], xs: &[f64], ys: &[f64], p: &[[f64; 4]; 3]) -> Vec<f64> {
    let mut out = Vec::with_capacity(t.len() * 2);
    for i in 0..t.len() {
        let tau = t[i] + sol[6];
        let x = sol[0] + sol[3] * tau;
        let y = sol[1] + sol[4] * tau - 0.5 * G * tau * tau;
        let z = sol[2] + sol[5] * tau;
        let q0 = p[0][0] * x + p[0][1] * y + p[0][2] * z + p[0][3];
        let q1 = p[1][0] * x + p[1][1] * y + p[1][2] * z + p[1][3];
        let q2 = p[2][0] * x + p[2][1] * y + p[2][2] * z + p[2][3];
        out.push(q0 / q2 - xs[i]);
        out.push(q1 / q2 - ys[i]);
    }
    out
}

fn prior_residuals(sol: &Sol, dt_mid: f64, dt_max: f64) -> [f64; 7] {
    let apex = sol[1] + sol[4] * sol[4] / (2.0 * G);
    [
        10.0 * (sol[1] - 2.1),
        6.0 * (2.7 - apex).max(0.0),
        6.0 * (apex - 7.5).max(0.0),
        4.0 * (-8.5 - sol[0]).max(0.0) + 4.0 * (sol[0] - 8.5).max(0.0),
        4.0 * (-1.5 - sol[2]).max(0.0) + 4.0 * (sol[2] - 15.0).max(0.0),
        25.0 * (sol[6] - dt_mid),
        40.0 * (-sol[6]).max(0.0) + 40.0 * (sol[6] - dt_max).max(0.0),
    ]
}

fn huber_cost(sol: &Sol, t: &[f64], xs: &[f64], ys: &[f64], p: &[[f64; 4]; 3], dt_mid: f64, dt_max: f64) -> f64 {
    let r = project_residuals(sol, t, xs, ys, p);
    let mut sum = 0.0;
    for &v in &r {
        let a = v.abs();
        sum += if a <= HUBER_PX { 0.5 * v * v } else { HUBER_PX * (a - 0.5 * HUBER_PX) };
    }
    let pr = prior_residuals(sol, dt_mid, dt_max);
    sum += 0.5 * pr.iter().map(|v| v * v).sum::<f64>();
    sum
}

pub fn lm_fit(t: &[f64], xs: &[f64], ys: &[f64], init: Sol, p: &[[f64; 4]; 3], dt_mid: f64, dt_max: f64, iters: usize) -> (Sol, f64) {
    let mut sol = init;
    let mut lam = 1e-2;
    let mut r = project_residuals(&sol, t, xs, ys, p);
    let mut cost = huber_cost(&sol, t, xs, ys, p, dt_mid, dt_max);
    for _ in 0..iters {
        let prev = cost;
        let sw: Vec<f64> = r
            .iter()
            .map(|&v| {
                let a = v.abs();
                (if a <= HUBER_PX { 1.0 } else { HUBER_PX / a.max(1e-9) }).sqrt()
            })
            .collect();
        let cols = 7usize;
        let rows = r.len();
        let mut jw = vec![vec![0.0; cols]; rows];
        for k in 0..cols {
            let mut d = sol;
            d[k] += 1e-3;
            let r2 = project_residuals(&d, t, xs, ys, p);
            for i in 0..rows {
                jw[i][k] = (r2[i] - r[i]) / 1e-3 * sw[i];
            }
        }
        let rw: Vec<f64> = (0..rows).map(|i| r[i] * sw[i]).collect();
        let pr = prior_residuals(&sol, dt_mid, dt_max);
        let mut jp = vec![vec![0.0; cols]; 7];
        for k in 0..cols {
            let mut d = sol;
            d[k] += 1e-3;
            let p2 = prior_residuals(&d, dt_mid, dt_max);
            for i in 0..7 {
                jp[i][k] = (p2[i] - pr[i]) / 1e-3;
            }
        }
        let mut a = vec![vec![0.0; cols]; cols];
        let mut bvec = vec![0.0; cols];
        for i in 0..rows {
            for r1 in 0..cols {
                bvec[r1] -= jw[i][r1] * rw[i];
                for c in 0..cols {
                    a[r1][c] += jw[i][r1] * jw[i][c];
                }
            }
        }
        for i in 0..7 {
            for r1 in 0..cols {
                bvec[r1] -= jp[i][r1] * pr[i];
                for c in 0..cols {
                    a[r1][c] += jp[i][r1] * jp[i][c];
                }
            }
        }
        for k in 0..cols {
            a[k][k] += lam;
        }
        let Some(step) = crate::geom::solve_dense(a, bvec) else { break };
        let mut new_sol = sol;
        for k in 0..cols {
            new_sol[k] += step[k];
        }
        let c2 = huber_cost(&new_sol, t, xs, ys, p, dt_mid, dt_max);
        if c2 < cost {
            sol = new_sol;
            r = project_residuals(&sol, t, xs, ys, p);
            cost = c2;
            lam = (lam * 0.4).max(1e-8);
            if prev - cost < 1e-5 {
                break;
            }
        } else {
            lam = (lam * 5.0).min(1e8);
        }
    }
    (sol, cost)
}

pub struct Reconstructed {
    pub sol: Sol,
    pub t: Vec<f64>,
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
}

pub fn reconstruct_flight(run: &[Pt], a: usize, b: usize, fps: f64, cam: &mut Camera, dt_mid: f64, dt_max: f64) -> Option<Reconstructed> {
    let sl = &run[a..=b];
    if sl.len() < 5 {
        return None;
    }
    let frames: Vec<f64> = sl.iter().map(|p| p.0 as f64).collect();
    let xs: Vec<f64> = sl.iter().map(|p| p.1).collect();
    let ys: Vec<f64> = sl.iter().map(|p| p.2).collect();
    let t: Vec<f64> = frames.iter().map(|f| (f - frames[0]) / fps).collect();
    let t_end = *t.last().unwrap();
    if t_end <= 0.05 {
        return None;
    }
    let p = cam.p3;
    let (rx, rz) = cam.court_at(xs[0], ys[0], 2.1);
    let dist = ((rx - HOOP_X).powi(2) + (rz - HOOP_Z).powi(2)).sqrt();
    if dist < 0.3 || !dist.is_finite() {
        return None;
    }
    let ux = (HOOP_X - rx) / dist;
    let uz = (HOOP_Z - rz) / dist;
    let mut best: Option<(Sol, f64)> = None;
    for factor in [0.7, 1.0, 1.4] {
        let vh = dist / (t_end * 0.8).max(0.6) * factor;
        for vy0 in [5.5, 6.5, 7.5] {
            let init: Sol = [rx, 2.1, rz, ux * vh, vy0, uz * vh, dt_mid];
            let (sol, cost) = lm_fit(&t, &xs, &ys, init, &p, dt_mid, dt_max, 80);
            if best.is_none() || cost < best.as_ref().unwrap().1 {
                best = Some((sol, cost));
            }
        }
    }
    let mut sol = best?.0;
    // Drop post-rim samples (net, floor bounce) and refit.
    for _ in 0..3 {
        let disc = sol[4] * sol[4] - 2.0 * G * (RIM_HEIGHT - sol[1]);
        if disc < 0.0 {
            break;
        }
        let t_rim = (sol[4] + disc.sqrt()) / G;
        let t_cut = t_rim - sol[6] + 0.06;
        let keep: Vec<usize> = (0..t.len()).filter(|&i| t[i] <= t_cut).collect();
        if keep.len() < 6 || keep.len() == t.len() {
            break;
        }
        let tk: Vec<f64> = keep.iter().map(|&i| t[i]).collect();
        let xk: Vec<f64> = keep.iter().map(|&i| xs[i]).collect();
        let yk: Vec<f64> = keep.iter().map(|&i| ys[i]).collect();
        let (s2, _) = lm_fit(&tk, &xk, &yk, sol, &p, dt_mid, dt_max, 80);
        sol = s2;
    }
    Some(Reconstructed { sol, t, xs, ys })
}

fn miss_type_3d(tx: f64, tz: f64, rx: f64, rz: f64) -> &'static str {
    let ox = tx - HOOP_X;
    let oz = tz - HOOP_Z;
    let ux = HOOP_X - rx;
    let uz = HOOP_Z - rz;
    let l = (ux * ux + uz * uz).sqrt();
    let (ux, uz) = if l > 0.0 { (ux / l, uz / l) } else { (0.0, 0.0) };
    let along = ox * ux + oz * uz;
    let perp = ox * (-uz) + oz * ux;
    if along.abs() >= perp.abs() {
        if along > 0.0 { "long" } else { "short" }
    } else if perp > 0.0 {
        "right"
    } else {
        "left"
    }
}

/// Return a shot candidate for one flight window, or None if it is not a shot.
pub fn evaluate_window(run: &[Pt], a: usize, b: usize, fps: f64, cam: &mut Camera, dt_mid: f64, dt_max: f64) -> Option<Candidate> {
    let rec = reconstruct_flight(run, a, b, fps, cam, dt_mid, dt_max)?;
    let sol = rec.sol;
    let (x0, y0, z0, vx, vy, vz, dt_rel) = (sol[0], sol[1], sol[2], sol[3], sol[4], sol[5], sol[6]);
    if !(1.2..=3.2).contains(&y0) {
        return None;
    }
    let apex = y0 + vy * vy / (2.0 * G);
    if !(2.6..=8.5).contains(&apex) {
        return None;
    }
    if x0.abs() > 8.5 || !(-1.5..=15.0).contains(&z0) {
        return None;
    }
    let dist = ((x0 - HOOP_X).powi(2) + (z0 - HOOP_Z).powi(2)).sqrt();
    if !(0.4..=11.5).contains(&dist) {
        return None;
    }
    let disc = vy * vy - 2.0 * G * (RIM_HEIGHT - y0);
    if disc < 0.0 {
        return None;
    }
    let t_rim = (vy + disc.sqrt()) / G;
    if !(0.25..=4.0).contains(&t_rim) {
        return None;
    }
    let tx = x0 + vx * t_rim;
    let tz = z0 + vz * t_rim;
    let d_rim = ((tx - HOOP_X).powi(2) + (tz - HOOP_Z).powi(2)).sqrt();
    let r = project_residuals(&sol, &rec.t, &rec.xs, &rec.ys, &cam.p3);
    let rms = (r.iter().map(|v| v * v).sum::<f64>() / r.len() as f64).sqrt();
    if rms > (0.024 * cam.height).max(4.5) {
        return None;
    }
    let t_floor = (vy + (vy * vy + 2.0 * G * (y0 - 0.12).max(0.0)).sqrt()) / G;
    let fx = x0 + vx * t_floor;
    let fz = z0 + vz * t_floor;
    let d_floor = ((fx - HOOP_X).powi(2) + (fz - HOOP_Z).powi(2)).sqrt();
    let make_r = RIM_RADIUS_M;
    let miss_r = 3.2 * RIM_RADIUS_M;
    let (outcome, miss_type, tgt) = if d_rim <= make_r {
        ("made", None, (HOOP_X, HOOP_Z))
    } else if d_rim <= miss_r {
        ("miss", Some(miss_type_3d(tx, tz, x0, z0)), (tx, tz))
    } else if d_rim <= 2.6 && apex >= 3.5 && d_floor <= 3.0 {
        ("miss", Some("airball"), (tx, tz))
    } else {
        return None;
    };
    let vh = (vx * vx + vz * vz).sqrt();
    let vy_rim = vy - G * t_rim;
    let entry = (-vy_rim).max(0.05).atan2(vh.max(0.05)).to_degrees();
    let release_angle = vy.max(0.05).atan2(vh.max(0.05)).to_degrees();
    let t_apex = vy / G;
    let apex_dist = vh * t_apex;
    let frame_a = run[a].0 as f64;
    Some(Candidate {
        outcome,
        miss_type,
        release: (x0, y0, z0),
        velocity: (vx, vy, vz),
        dt_rel,
        apex_height: apex,
        apex_distance: apex_dist,
        t_rim,
        entry_angle: entry,
        release_angle,
        target: tgt,
        distance: dist,
        rms,
        start_frame: (frame_a - dt_rel * fps).round() as i32,
        end_frame: (frame_a + (t_rim - dt_rel) * fps).round() as i32,
        order: 0,
    })
}

/// Sort by start frame and drop overlapping windows.
pub fn dedupe_candidates(mut cands: Vec<Candidate>, fps: f64) -> Vec<Candidate> {
    cands.sort_by(|a, b| a.start_frame.cmp(&b.start_frame).then(a.order.cmp(&b.order)));
    let min_gap = (0.6 * fps) as i32;
    let mut kept: Vec<Candidate> = Vec::with_capacity(cands.len());
    for cand in cands {
        if let Some(prev) = kept.last() {
            if cand.start_frame - prev.start_frame < min_gap {
                let prev_len = prev.end_frame - prev.start_frame;
                let cand_len = cand.end_frame - cand.start_frame;
                if cand_len > prev_len {
                    *kept.last_mut().unwrap() = cand;
                }
                continue;
            }
        }
        kept.push(cand);
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_window_finds_apex_and_flight_window() {
        // Image-space parabola: y (down) decreases to the apex then grows.
        let mut r2: Vec<Pt> = Vec::new();
        for i in 0..20 {
            let t = i as f64;
            let cy = 300.0 + 1.5 * (t - 9.0) * (t - 9.0);
            r2.push((i as i32, 100.0 + 2.0 * t, cy));
        }
        let fit = fit_window(&r2, 0, 19, 25.0).unwrap();
        assert!((fit.t_apex - 0.36).abs() < 0.01, "{}", fit.t_apex);
        assert!(fit.ay > 0.0);
        let wins = flight_windows(&r2, 25.0, 540.0);
        assert_eq!(wins.len(), 1);
        assert!(wins[0].0 < 9 && wins[0].1 > 9);
    }
}
