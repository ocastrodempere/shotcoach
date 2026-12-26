//! Synthetic elevated half-court match clip with known ground truth (Rust port
//! of tests/synthetic_match.py): the camera is a pinhole looking from behind the
//! half-court towards the hoop and the ball follows physical 3D parabolas.

pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;
pub const FPS: f64 = 25.0;
pub const HOOP: (f64, f64, f64) = (0.0, 3.05, 1.575);
pub const RIM_R: f64 = 0.225;
const PAINT_HALF: f64 = 2.45;
const PAINT_LEN: f64 = 5.8;
const THREE_R: f64 = 6.75;
const CORNER_X: f64 = 6.6;
const G: f64 = 9.81;
const CAM_POS: [f64; 3] = [0.0, 9.0, 17.0];
const CAM_TARGET: [f64; 3] = [0.0, 0.6, 4.6];
const FOV_DEG: f64 = 50.0;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}
fn basis() -> ([f64; 3], [f64; 3], [f64; 3]) {
    let fwd = norm(sub(CAM_TARGET, CAM_POS));
    let right = norm(cross(fwd, [0.0, 1.0, 0.0]));
    let up = cross(right, fwd);
    (fwd, right, up)
}
pub fn focal() -> f64 {
    (HEIGHT as f64 / 2.0) / (FOV_DEG.to_radians() / 2.0).tan()
}

pub fn project(p: [f64; 3]) -> Option<(f64, f64, f64)> {
    let (fwd, right, up) = basis();
    let d = sub(p, CAM_POS);
    let cz = dot(d, fwd);
    if cz <= 0.15 {
        return None;
    }
    let cx = dot(d, right);
    let cy = dot(d, up);
    let f = focal();
    Some((WIDTH as f64 / 2.0 + cx / cz * f, HEIGHT as f64 / 2.0 - cy / cz * f, cz))
}

pub fn project_frac(p: [f64; 3]) -> Option<(f64, f64)> {
    project(p).map(|(x, y, _)| (x / WIDTH as f64, y / HEIGHT as f64))
}

fn set_px(img: &mut [u8], x: i32, y: i32, c: [u8; 3]) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 {
        return;
    }
    let i = (y as usize * WIDTH + x as usize) * 3;
    img[i] = c[0];
    img[i + 1] = c[1];
    img[i + 2] = c[2];
}

fn disk(img: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 3]) {
    for y in (cy - r).max(0)..=(cy + r).min(HEIGHT as i32 - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(WIDTH as i32 - 1) {
            let dx = x - cx;
            let dy = y - cy;
            if dx * dx + dy * dy <= r * r {
                set_px(img, x, y, c);
            }
        }
    }
}

fn line(img: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, c: [u8; 3], th: i32) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = x0 as f64 + (x1 - x0) as f64 * t;
        let y = y0 as f64 + (y1 - y0) as f64 * t;
        for dy in -(th / 2)..=(th / 2) {
            for dx in -(th / 2)..=(th / 2) {
                set_px(img, x.round() as i32 + dx, y.round() as i32 + dy, c);
            }
        }
    }
}

fn poly(img: &mut [u8], pts3: &[[f64; 3]], c: [u8; 3], th: i32, closed: bool) {
    let pts: Vec<(i32, i32)> = pts3.iter().filter_map(|&p| project(p)).map(|(x, y, _)| (x.round() as i32, y.round() as i32)).collect();
    if pts.len() < 2 {
        return;
    }
    for i in 0..pts.len().saturating_sub(1) {
        line(img, pts[i].0, pts[i].1, pts[i + 1].0, pts[i + 1].1, c, th);
    }
    if closed && pts.len() > 2 {
        let last = pts.len() - 1;
        line(img, pts[last].0, pts[last].1, pts[0].0, pts[0].1, c, th);
    }
}

fn fill_poly(img: &mut [u8], pts3: &[[f64; 3]], c: [u8; 3]) {
    let pts: Vec<(f64, f64)> = pts3.iter().filter_map(|&p| project(p)).map(|(x, y, _)| (x, y)).collect();
    if pts.len() < 3 {
        return;
    }
    let min_y = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min).floor().max(0.0) as i32;
    let max_y = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil().min(HEIGHT as f64 - 1.0) as i32;
    for y in min_y..=max_y {
        let fy = y as f64 + 0.5;
        let mut xs: Vec<f64> = Vec::new();
        for i in 0..pts.len() {
            let a = pts[i];
            let b = pts[(i + 1) % pts.len()];
            if (a.1 <= fy && b.1 > fy) || (b.1 <= fy && a.1 > fy) {
                xs.push(a.0 + (fy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                continue;
            }
            let x0 = pair[0].ceil().max(0.0) as i32;
            let x1 = pair[1].floor().min(WIDTH as f64 - 1.0) as i32;
            for x in x0..=x1 {
                set_px(img, x, y, c);
            }
        }
    }
}

fn arc_points(cx: f64, cz: f64, r: f64, a0: f64, a1: f64, y: f64, n: usize) -> Vec<[f64; 3]> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f64 / n as f64;
            [cx + a.sin() * r, y, cz + a.cos() * r]
        })
        .collect()
}

pub fn blank_frame() -> Vec<u8> {
    let mut img = vec![0u8; WIDTH * HEIGHT * 3];
    // dark arena background
    for px in img.chunks_exact_mut(3) {
        px[0] = 52;
        px[1] = 40;
        px[2] = 30;
    }
    // floor
    fill_poly(&mut img, &[[-7.5, 0.0, 0.0], [7.5, 0.0, 0.0], [7.5, 0.0, 14.0], [-7.5, 0.0, 14.0]], [96, 74, 52]);
    let line_c = [225u8, 225, 225];
    poly(&mut img, &[[-7.5, 0.0, 0.0], [7.5, 0.0, 0.0], [7.5, 0.0, 14.0], [-7.5, 0.0, 14.0]], line_c, 3, true);
    // paint
    let paint_pts = [[-PAINT_HALF, 0.01, 0.0], [PAINT_HALF, 0.01, 0.0], [PAINT_HALF, 0.01, PAINT_LEN], [-PAINT_HALF, 0.01, PAINT_LEN]];
    fill_poly(&mut img, &paint_pts, [120, 86, 58]);
    poly(&mut img, &paint_pts, line_c, 2, true);
    // free-throw circle
    poly(&mut img, &arc_points(0.0, PAINT_LEN, 1.8, 0.0, 2.0 * std::f64::consts::PI, 0.01, 48), line_c, 2, true);
    // three-point line
    let corner_z = HOOP.2 + (THREE_R * THREE_R - CORNER_X * CORNER_X).sqrt();
    let junction = (CORNER_X).atan2(corner_z - HOOP.2);
    poly(&mut img, &[[-CORNER_X, 0.01, 0.0], [-CORNER_X, 0.01, corner_z]], line_c, 2, false);
    poly(&mut img, &[[CORNER_X, 0.01, 0.0], [CORNER_X, 0.01, corner_z]], line_c, 2, false);
    poly(&mut img, &arc_points(HOOP.0, HOOP.2, THREE_R, -junction, junction, 0.01, 48), line_c, 2, false);
    // half-court line
    poly(&mut img, &[[-7.5, 0.01, 14.0], [7.5, 0.01, 14.0]], line_c, 2, false);
    // hoop: pole, backboard, rim, net
    poly(&mut img, &[[0.0, 0.0, 0.9], [0.0, 3.0, 0.9]], [170, 170, 175], 4, false);
    poly(&mut img, &[[0.0, 3.0, 0.9], [0.0, 3.0, 1.2]], [170, 170, 175], 4, false);
    let board = [[-0.9, 2.9, 1.2], [0.9, 2.9, 1.2], [0.9, 3.95, 1.2], [-0.9, 3.95, 1.2]];
    fill_poly(&mut img, &board, [210, 215, 220]);
    poly(&mut img, &board, [60, 60, 60], 2, true);
    poly(&mut img, &[[-0.3, 3.05, 1.2], [0.3, 3.05, 1.2], [0.3, 3.45, 1.2], [-0.3, 3.45, 1.2]], [200, 60, 40], 2, true);
    poly(&mut img, &arc_points(HOOP.0, HOOP.2, RIM_R, 0.0, 2.0 * std::f64::consts::PI, HOOP.1, 32), [40, 40, 220], 3, true);
    for i in 0..10 {
        let a = 2.0 * std::f64::consts::PI * i as f64 / 10.0;
        let x = HOOP.0 + a.sin() * RIM_R;
        let z = HOOP.2 + a.cos() * RIM_R;
        poly(&mut img, &[[x, HOOP.1, z], [x * 0.55, HOOP.1 - 0.42, HOOP.2 + (z - HOOP.2) * 0.55]], [200, 200, 200], 1, false);
    }
    img
}

pub fn draw_ball(img: &mut [u8], p: [f64; 3]) {
    let Some((x, y, cz)) = project(p) else { return };
    let r = (0.12 * focal() / cz).clamp(4.0, 22.0);
    let fill = [0.0f64, 127.0, 255.0];
    let ring = [0.0f64, 60.0, 160.0];
    let y0 = (y - r - 2.0).floor().max(0.0) as i32;
    let y1 = (y + r + 2.0).ceil().min(HEIGHT as f64 - 1.0) as i32;
    let x0 = (x - r - 2.0).floor().max(0.0) as i32;
    let x1 = (x + r + 2.0).ceil().min(WIDTH as f64 - 1.0) as i32;
    for py in y0..=y1 {
        for px in x0..=x1 {
            let d = ((px as f64 - x).powi(2) + (py as f64 - y).powi(2)).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let col = if d > r - 1.6 { ring } else { fill };
            let i = (py as usize * WIDTH + px as usize) * 3;
            for c in 0..3 {
                let cur = img[i + c] as f64;
                img[i + c] = (cur * (1.0 - cov) + col[c] * cov).round() as u8;
            }
        }
    }
}

pub fn trajectory(release: (f64, f64), direction: (f64, f64), h0: f64, h_apex: f64, d_target: f64, target_y: f64, speed_factor: f64) -> Vec<[f64; 3]> {
    let rise = (h_apex - h0).max(0.05);
    let u = (rise.sqrt() + (h_apex - target_y).max(1e-3).sqrt()) / d_target;
    let k0 = u * u;
    let b0 = 2.0 * k0.sqrt() * rise.sqrt();
    let _ = b0;
    let vh = (G / (2.0 * k0)).sqrt() * speed_factor;
    let k = G / (2.0 * vh * vh);
    let b = 2.0 * k.sqrt() * rise.sqrt();
    let mut pts = Vec::new();
    for i in 0..(4.0 * FPS) as i32 {
        let t = i as f64 / FPS;
        let s = vh * t;
        let y = h0 + b * s - k * s * s;
        if y < 0.12 && i > 2 {
            pts.push([release.0 + direction.0 * s, 0.12, release.1 + direction.1 * s]);
            break;
        }
        pts.push([release.0 + direction.0 * s, y, release.1 + direction.1 * s]);
    }
    pts
}

pub struct ShotSpec {
    pub release: (f64, f64),
    pub h0: f64,
    pub apex: f64,
    pub outcome: &'static str,
    pub zone: &'static str,
    pub shot_type: &'static str,
    pub miss_type: Option<&'static str>,
    pub miss: Option<(f64, f64)>,
    pub airball: bool,
}

pub struct ShotTruth {
    pub release: (f64, f64),
    pub h0: f64,
    pub apex: f64,
    pub outcome: &'static str,
    pub zone: &'static str,
    pub shot_type: &'static str,
    pub miss_type: Option<&'static str>,
    pub distance_m: f64,
    #[allow(dead_code)]
    pub start_frame: i32,
    pub start_sec: f64,
}

fn rel(dist: f64, theta_deg: f64) -> (f64, f64) {
    let th = theta_deg.to_radians();
    (HOOP.0 + th.sin() * dist, HOOP.2 + th.cos() * dist)
}

pub fn shot_specs() -> Vec<ShotSpec> {
    vec![
        ShotSpec { release: rel(7.0, 0.0), h0: 2.1, apex: 4.6, outcome: "made", zone: "three_c", shot_type: "3P", miss_type: None, miss: None, airball: false },
        ShotSpec { release: rel(7.2, 40.0), h0: 2.05, apex: 4.4, outcome: "miss", zone: "three_r", shot_type: "3P", miss_type: Some("long"), miss: Some((0.38, 0.0)), airball: false },
        ShotSpec { release: rel(1.8, -20.0), h0: 2.2, apex: 3.9, outcome: "made", zone: "paint_center", shot_type: "2P", miss_type: None, miss: None, airball: false },
        ShotSpec { release: rel(4.8, 15.0), h0: 2.0, apex: 4.2, outcome: "miss", zone: "mid_center", shot_type: "2P", miss_type: Some("short"), miss: Some((-0.32, 0.0)), airball: false },
        ShotSpec { release: (-6.9, 2.2), h0: 2.1, apex: 4.5, outcome: "made", zone: "corner_l", shot_type: "3P", miss_type: None, miss: None, airball: false },
        ShotSpec { release: rel(4.5, -40.0), h0: 2.1, apex: 4.3, outcome: "miss", zone: "wing_l_mid", shot_type: "2P", miss_type: Some("right"), miss: Some((0.0, 0.34)), airball: false },
        ShotSpec { release: rel(7.1, -10.0), h0: 2.0, apex: 4.0, outcome: "miss", zone: "three_c", shot_type: "3P", miss_type: Some("airball"), miss: None, airball: true },
        ShotSpec { release: rel(2.2, 30.0), h0: 2.15, apex: 3.8, outcome: "made", zone: "paint_center", shot_type: "2P", miss_type: None, miss: None, airball: false },
    ]
}

pub struct SynthClip {
    pub frames: Vec<Vec<u8>>,
    pub shots: Vec<ShotTruth>,
    pub rim: (f64, f64, f64),
    pub paint: [[f64; 2]; 4],
}

/// Render the synthetic clip frames + ground truth.
pub fn make_clip() -> SynthClip {
    let base = blank_frame();
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let hold = |frames: &mut Vec<Vec<u8>>, n: usize| {
        for _ in 0..n {
            frames.push(base.clone());
        }
    };
    hold(&mut frames, 20);
    let mut cursor: i32 = 20;
    let mut truth = Vec::new();
    for spec in shot_specs() {
        let (rx, rz) = spec.release;
        let dist = ((HOOP.0 - rx).powi(2) + (HOOP.2 - rz).powi(2)).sqrt();
        let ux = (HOOP.0 - rx) / dist;
        let uz = (HOOP.2 - rz) / dist;
        let pts: Vec<[f64; 3]> = if spec.airball {
            let p = trajectory((rx, rz), (ux, uz), spec.h0, spec.apex, dist, 3.05, 0.82);
            p
        } else if spec.outcome == "made" {
            trajectory((rx, rz), (ux, uz), spec.h0, spec.apex, dist, 3.05, 1.0)
        } else {
            let (along, side) = spec.miss.unwrap();
            let tx = HOOP.0 + ux * along + (-uz) * side;
            let tz = HOOP.2 + uz * along + ux * side;
            let ddx = tx - rx;
            let ddz = tz - rz;
            let dd = (ddx * ddx + ddz * ddz).sqrt();
            trajectory((rx, rz), (ddx / dd, ddz / dd), spec.h0, spec.apex, dd, 3.05, 1.0)
        };
        let flight: Vec<[f64; 3]> = pts.into_iter().take((2.2 * FPS) as usize).collect();
        truth.push(ShotTruth {
            release: spec.release,
            h0: spec.h0,
            apex: spec.apex,
            outcome: spec.outcome,
            zone: spec.zone,
            shot_type: spec.shot_type,
            miss_type: spec.miss_type,
            distance_m: (dist * 100.0).round() / 100.0,
            start_frame: cursor,
            start_sec: (cursor as f64 / FPS * 100.0).round() / 100.0,
        });
        for p in &flight {
            let mut img = base.clone();
            draw_ball(&mut img, *p);
            frames.push(img);
        }
        cursor += flight.len() as i32;
        hold(&mut frames, 30);
        cursor += 30;
    }
    // A pass (low arc, ends far from the rim) and a dribble: must be ignored.
    let pass_pts = trajectory((-3.0, 6.0), (0.98, 0.2), 1.8, 2.6, 6.2, 1.6, 1.0);
    for p in pass_pts.iter().take(30) {
        let mut img = base.clone();
        draw_ball(&mut img, *p);
        frames.push(img);
    }
    hold(&mut frames, 15);
    for i in 0..25 {
        let mut img = base.clone();
        let y = 0.15 + ((i as f64 * 0.55).sin().abs() * 0.7);
        draw_ball(&mut img, [2.0, y, 5.0]);
        frames.push(img);
    }
    hold(&mut frames, 20);

    let pf = [
        project_frac([-PAINT_HALF, 0.0, 0.0]).unwrap(),
        project_frac([PAINT_HALF, 0.0, 0.0]).unwrap(),
        project_frac([-PAINT_HALF, 0.0, PAINT_LEN]).unwrap(),
        project_frac([PAINT_HALF, 0.0, PAINT_LEN]).unwrap(),
    ];
    let paint = [[pf[0].0, pf[0].1], [pf[1].0, pf[1].1], [pf[2].0, pf[2].1], [pf[3].0, pf[3].1]];
    let rim_c = project_frac([HOOP.0, HOOP.1, HOOP.2]).unwrap();
    let rim_edge = project_frac([HOOP.0 + RIM_R, HOOP.1, HOOP.2]).unwrap();
    let rim_radius_u = (rim_edge.0 - rim_c.0).abs();
    SynthClip {
        frames,
        shots: truth,
        rim: (rim_c.0, rim_c.1, rim_radius_u),
        paint,
    }
}
