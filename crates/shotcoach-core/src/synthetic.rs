use crate::img::{draw_circle, draw_line, draw_polyline, fill_polygon, Frame};
use crate::video::VideoWriter;
use std::path::Path;

pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;
pub const FPS: f64 = 25.0;
pub const HOOP: (f64, f64, f64) = (0.0, 3.05, 1.575);
pub const RIM_R: f64 = 0.225;
pub const PAINT_HALF: f64 = 2.45;
pub const PAINT_LEN: f64 = 5.8;
pub const THREE_R: f64 = 6.75;
pub const CORNER_X: f64 = 6.6;
pub const G: f64 = 9.81;

pub fn corner_z() -> f64 {
    HOOP.2 + (THREE_R * THREE_R - CORNER_X * CORNER_X).sqrt()
}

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
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn normalize(a: [f64; 3]) -> [f64; 3] {
    let n = norm(a);
    [a[0] / n, a[1] / n, a[2] / n]
}

fn basis() -> ([f64; 3], [f64; 3], [f64; 3]) {
    let fwd = normalize(sub(CAM_TARGET, CAM_POS));
    let right = normalize(cross(fwd, [0.0, 1.0, 0.0]));
    let up = cross(right, fwd);
    (fwd, right, up)
}

fn focal() -> f64 {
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
    Some((
        WIDTH as f64 / 2.0 + cx / cz * f,
        HEIGHT as f64 / 2.0 - cy / cz * f,
        cz,
    ))
}

pub fn project_frac(p: [f64; 3]) -> Option<(f64, f64)> {
    let q = project(p)?;
    Some((q.0 / WIDTH as f64, q.1 / HEIGHT as f64))
}

fn poly(frame: &mut Frame, pts3d: &[[f64; 3]], rgb: [u8; 3], thickness: i32, closed: bool) {
    let mut pts = Vec::new();
    for &p in pts3d {
        match project(p) {
            Some(q) => pts.push((q.0.round(), q.1.round())),
            None => return,
        }
    }
    if pts.len() < 2 {
        return;
    }
    if closed {
        pts.push(pts[0]);
    }
    draw_polyline(frame, &pts, rgb, thickness);
}

fn fill(frame: &mut Frame, pts3d: &[[f64; 3]], rgb: [u8; 3]) {
    let mut pts = Vec::new();
    for &p in pts3d {
        match project(p) {
            Some(q) => pts.push((q.0.round(), q.1.round())),
            None => return,
        }
    }
    if pts.len() >= 3 {
        fill_polygon(frame, &pts, rgb);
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

pub fn draw_court(frame: &mut Frame) {
    for p in frame.data.chunks_mut(3) {
        p[0] = 30;
        p[1] = 40;
        p[2] = 52;
    }
    let floor = [
        [-7.5, 0.0, 0.0],
        [7.5, 0.0, 0.0],
        [7.5, 0.0, 14.0],
        [-7.5, 0.0, 14.0],
    ];
    fill(frame, &floor, [52, 74, 96]);
    let line = [225, 225, 225];
    poly(frame, &floor, line, 3, true);
    let paint = [
        [-PAINT_HALF, 0.01, 0.0],
        [PAINT_HALF, 0.01, 0.0],
        [PAINT_HALF, 0.01, PAINT_LEN],
        [-PAINT_HALF, 0.01, PAINT_LEN],
    ];
    fill(frame, &paint, [58, 86, 120]);
    poly(frame, &paint, line, 2, true);
    poly(
        frame,
        &arc_points(
            0.0,
            PAINT_LEN,
            1.8,
            0.0,
            2.0 * std::f64::consts::PI,
            0.01,
            48,
        ),
        line,
        2,
        false,
    );
    let junction = CORNER_X.atan2(corner_z() - HOOP.2);
    poly(
        frame,
        &[[-CORNER_X, 0.01, 0.0], [-CORNER_X, 0.01, corner_z()]],
        line,
        2,
        false,
    );
    poly(
        frame,
        &[[CORNER_X, 0.01, 0.0], [CORNER_X, 0.01, corner_z()]],
        line,
        2,
        false,
    );
    poly(
        frame,
        &arc_points(HOOP.0, HOOP.2, THREE_R, -junction, junction, 0.01, 48),
        line,
        2,
        false,
    );
    poly(
        frame,
        &[[-7.5, 0.01, 14.0], [7.5, 0.01, 14.0]],
        line,
        2,
        false,
    );
    poly(
        frame,
        &[[0.0, 0.0, 0.9], [0.0, 3.0, 0.9]],
        [175, 170, 170],
        4,
        false,
    );
    poly(
        frame,
        &[[0.0, 3.0, 0.9], [0.0, 3.0, 1.2]],
        [175, 170, 170],
        4,
        false,
    );
    let board = [
        [-0.9, 2.9, 1.2],
        [0.9, 2.9, 1.2],
        [0.9, 3.95, 1.2],
        [-0.9, 3.95, 1.2],
    ];
    fill(frame, &board, [220, 215, 210]);
    poly(frame, &board, [60, 60, 60], 2, true);
    poly(
        frame,
        &[
            [-0.3, 3.05, 1.2],
            [0.3, 3.05, 1.2],
            [0.3, 3.45, 1.2],
            [-0.3, 3.45, 1.2],
        ],
        [40, 60, 200],
        2,
        true,
    );
    let rim = arc_points(
        HOOP.0,
        HOOP.2,
        RIM_R,
        0.0,
        2.0 * std::f64::consts::PI,
        HOOP.1,
        32,
    );
    poly(frame, &rim, [220, 40, 40], 3, false);
    for i in 0..10 {
        let a = 2.0 * std::f64::consts::PI * i as f64 / 10.0;
        let x = HOOP.0 + a.sin() * RIM_R;
        let z = HOOP.2 + a.cos() * RIM_R;
        poly(
            frame,
            &[
                [x, HOOP.1, z],
                [x * 0.55, HOOP.1 - 0.42, HOOP.2 + (z - HOOP.2) * 0.55],
            ],
            [200, 200, 200],
            1,
            false,
        );
    }
}

pub fn draw_ball(frame: &mut Frame, p: [f64; 3]) {
    let q = match project(p) {
        Some(q) => q,
        None => return,
    };
    let (x, y, cz) = q;
    let r = (0.12 * focal() / cz).clamp(4.0, 22.0);
    let rr = r.round() as i32 + 1;
    draw_circle(
        frame,
        x.round() as i32,
        y.round() as i32,
        rr,
        [255, 127, 0],
        -1,
    );
    draw_circle(
        frame,
        x.round() as i32,
        y.round() as i32,
        rr,
        [160, 60, 0],
        2,
    );
}

pub fn trajectory(
    release: (f64, f64),
    direction: (f64, f64),
    h0: f64,
    h_apex: f64,
    d_target: f64,
    target_y: f64,
    speed_factor: f64,
) -> Vec<[f64; 3]> {
    let rise = (h_apex - h0).max(0.05);
    let u = (rise.sqrt() + (h_apex - target_y).max(1e-3).sqrt()) / d_target;
    let k0 = u * u;
    let _b0 = 2.0 * (k0 * rise).sqrt();
    let vh = (G / (2.0 * k0)).sqrt() * speed_factor;
    let k = G / (2.0 * vh * vh);
    let b = 2.0 * (k * rise).sqrt();
    let mut pts = Vec::new();
    for i in 0..(4.0 * FPS) as i64 {
        let t = i as f64 / FPS;
        let s = vh * t;
        let y = h0 + b * s - k * s * s;
        if y < 0.12 && i > 2 {
            pts.push([
                release.0 + direction.0 * s,
                0.12,
                release.1 + direction.1 * s,
            ]);
            break;
        }
        pts.push([release.0 + direction.0 * s, y, release.1 + direction.1 * s]);
    }
    pts
}

#[derive(Clone, Debug)]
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

fn rel(dist: f64, theta_deg: f64) -> (f64, f64) {
    let th = theta_deg.to_radians();
    (HOOP.0 + th.sin() * dist, HOOP.2 + th.cos() * dist)
}

pub fn shot_specs() -> Vec<ShotSpec> {
    vec![
        ShotSpec {
            release: rel(7.0, 0.0),
            h0: 2.1,
            apex: 4.6,
            outcome: "made",
            zone: "three_c",
            shot_type: "3P",
            miss_type: None,
            miss: None,
            airball: false,
        },
        ShotSpec {
            release: rel(7.2, 40.0),
            h0: 2.05,
            apex: 4.4,
            outcome: "miss",
            zone: "three_r",
            shot_type: "3P",
            miss_type: Some("long"),
            miss: Some((0.38, 0.0)),
            airball: false,
        },
        ShotSpec {
            release: rel(1.8, -20.0),
            h0: 2.2,
            apex: 3.9,
            outcome: "made",
            zone: "paint_center",
            shot_type: "2P",
            miss_type: None,
            miss: None,
            airball: false,
        },
        ShotSpec {
            release: rel(4.8, 15.0),
            h0: 2.0,
            apex: 4.2,
            outcome: "miss",
            zone: "mid_center",
            shot_type: "2P",
            miss_type: Some("short"),
            miss: Some((-0.32, 0.0)),
            airball: false,
        },
        ShotSpec {
            release: (-6.9, 2.2),
            h0: 2.1,
            apex: 4.5,
            outcome: "made",
            zone: "corner_l",
            shot_type: "3P",
            miss_type: None,
            miss: None,
            airball: false,
        },
        ShotSpec {
            release: rel(4.5, -40.0),
            h0: 2.1,
            apex: 4.3,
            outcome: "miss",
            zone: "wing_l_mid",
            shot_type: "2P",
            miss_type: Some("right"),
            miss: Some((0.0, 0.34)),
            airball: false,
        },
        ShotSpec {
            release: rel(7.1, -10.0),
            h0: 2.0,
            apex: 4.0,
            outcome: "miss",
            zone: "three_c",
            shot_type: "3P",
            miss_type: Some("airball"),
            miss: None,
            airball: true,
        },
        ShotSpec {
            release: rel(2.2, 30.0),
            h0: 2.15,
            apex: 3.8,
            outcome: "made",
            zone: "paint_center",
            shot_type: "2P",
            miss_type: None,
            miss: None,
            airball: false,
        },
    ]
}

#[derive(Clone, Debug)]
pub struct TruthShot {
    pub release: (f64, f64),
    pub h0: f64,
    pub apex: f64,
    pub outcome: String,
    pub zone: String,
    pub shot_type: String,
    pub miss_type: Option<String>,
    pub distance_m: f64,
    pub target: Option<(f64, f64)>,
    pub start_frame: i64,
    pub start_sec: f64,
}

#[derive(Clone, Debug)]
pub struct Truth {
    pub rim: serde_json::Value,
    pub paint: Vec<[f64; 2]>,
    pub shots: Vec<TruthShot>,
    pub frames: i64,
    pub duration_s: f64,
}

pub fn make_match_clip(path: &Path) -> Truth {
    let mut writer = VideoWriter::create(path, WIDTH, HEIGHT, FPS).expect("video writer");
    let mut base = Frame::new(WIDTH, HEIGHT, [0, 0, 0]);
    draw_court(&mut base);
    let blank = || base.clone();
    let mut truth_shots = Vec::new();
    let mut frame_cursor: i64 = 0;
    for _ in 0..20 {
        writer.write_frame(&blank()).unwrap();
    }
    frame_cursor += 20;
    for spec in shot_specs() {
        let (rx, rz) = spec.release;
        let dx = HOOP.0 - rx;
        let dz = HOOP.2 - rz;
        let dist = (dx * dx + dz * dz).sqrt();
        let ux = dx / dist;
        let uz = dz / dist;
        let (direction, pts, target) = if spec.airball {
            let pts = trajectory((rx, rz), (ux, uz), spec.h0, spec.apex, dist, 3.05, 0.82);
            ((ux, uz), pts, None)
        } else if spec.outcome == "made" {
            let pts = trajectory((rx, rz), (ux, uz), spec.h0, spec.apex, dist, 3.05, 1.0);
            ((ux, uz), pts, Some((HOOP.0, HOOP.2)))
        } else {
            let (along, side) = spec.miss.unwrap();
            let tx = HOOP.0 + ux * along + (-uz) * side;
            let tz = HOOP.2 + uz * along + ux * side;
            let ddx = tx - rx;
            let ddz = tz - rz;
            let dd = (ddx * ddx + ddz * ddz).sqrt();
            let dir = (ddx / dd, ddz / dd);
            let pts = trajectory((rx, rz), dir, spec.h0, spec.apex, dd, 3.05, 1.0);
            (dir, pts, Some((tx, tz)))
        };
        let _ = direction;
        let flight: Vec<[f64; 3]> = pts.into_iter().take((2.2 * FPS) as usize).collect();
        truth_shots.push(TruthShot {
            release: spec.release,
            h0: spec.h0,
            apex: spec.apex,
            outcome: spec.outcome.to_string(),
            zone: spec.zone.to_string(),
            shot_type: spec.shot_type.to_string(),
            miss_type: spec.miss_type.map(|s| s.to_string()),
            distance_m: (dist * 100.0).round() / 100.0,
            target,
            start_frame: frame_cursor,
            start_sec: (frame_cursor as f64 / FPS * 100.0).round() / 100.0,
        });
        for p in &flight {
            let mut img = blank();
            draw_ball(&mut img, *p);
            writer.write_frame(&img).unwrap();
        }
        frame_cursor += flight.len() as i64;
        for _ in 0..30 {
            writer.write_frame(&blank()).unwrap();
        }
        frame_cursor += 30;
    }
    let pass_pts = trajectory((-3.0, 6.0), (0.98, 0.2), 1.8, 2.6, 6.2, 1.6, 1.0);
    for p in pass_pts.iter().take(30) {
        let mut img = blank();
        draw_ball(&mut img, *p);
        writer.write_frame(&img).unwrap();
    }
    for _ in 0..15 {
        writer.write_frame(&blank()).unwrap();
    }
    for i in 0..25 {
        let mut img = blank();
        let y = 0.15 + ((i as f64 * 0.55).sin().abs()) * 0.7;
        draw_ball(&mut img, [2.0, y, 5.0]);
        writer.write_frame(&img).unwrap();
    }
    for _ in 0..20 {
        writer.write_frame(&blank()).unwrap();
    }
    writer.finish().unwrap();

    let paint = vec![
        project_frac([-PAINT_HALF, 0.0, 0.0]).unwrap(),
        project_frac([PAINT_HALF, 0.0, 0.0]).unwrap(),
        project_frac([-PAINT_HALF, 0.0, PAINT_LEN]).unwrap(),
        project_frac([PAINT_HALF, 0.0, PAINT_LEN]).unwrap(),
    ];
    let rim_c = project_frac([HOOP.0, HOOP.1, HOOP.2]).unwrap();
    let rim_edge = project_frac([HOOP.0 + RIM_R, HOOP.1, HOOP.2]).unwrap();
    let rim_radius_u = (rim_edge.0 - rim_c.0).abs();
    let frames = frame_cursor + 15;
    Truth {
        rim: serde_json::json!({"u": rim_c.0, "v": rim_c.1, "radiusU": rim_radius_u}),
        paint: paint.iter().map(|p| [p.0, p.1]).collect(),
        shots: truth_shots,
        frames,
        duration_s: (frames as f64 / FPS * 100.0).round() / 100.0,
    }
}

/// Two-shot session clip: shot 1 ends at the rim (make); shot 2 ends 55px below it (miss).
pub fn make_two_shot_clip(path: &Path) {
    let (w, h, fps) = (320usize, 240usize, 25.0f64);
    let mut writer = VideoWriter::create(path, w, h, fps).expect("video writer");
    let write_blank = |writer: &mut VideoWriter, n: usize| {
        for _ in 0..n {
            writer.write_frame(&Frame::new(w, h, [40, 40, 40])).unwrap();
        }
    };
    let write_flight = |writer: &mut VideoWriter, end_y: f64, drop: f64| {
        for i in 0..40 {
            let t = i as f64 / 39.0;
            let x = (30.0 + 220.0 * t) as i32;
            let y = (190.0 - drop * t + (drop - (190.0 - end_y)) * t * t) as i32;
            let mut img = Frame::new(w, h, [40, 40, 40]);
            draw_circle(&mut img, x, y, 10, [255, 127, 0], -1);
            writer.write_frame(&img).unwrap();
        }
    };
    write_blank(&mut writer, 10);
    write_flight(&mut writer, 120.0, 320.0);
    write_blank(&mut writer, 15);
    write_flight(&mut writer, 175.0, 300.0);
    write_blank(&mut writer, 10);
    writer.finish().unwrap();
}

/// Orange ball following a known parabola, side view, dark background.
pub fn make_synthetic_clip(path: &Path) {
    let (w, h, frames, fps) = (320usize, 240usize, 60usize, 25.0f64);
    let mut writer = VideoWriter::create(path, w, h, fps).expect("video writer");
    for i in 0..frames {
        let mut img = Frame::new(w, h, [40, 40, 40]);
        let t = i as f64 / (frames - 1) as f64;
        let x = (30.0 + t * 260.0) as i32;
        let y = (190.0 - 120.0 * (std::f64::consts::PI * t).sin()) as i32;
        draw_circle(&mut img, x, y, 10, [255, 127, 0], -1);
        writer.write_frame(&img).unwrap();
    }
    writer.finish().unwrap();
}

/// Wood-coloured floor with blue paint and white lines (SIFT-friendly), 640x360.
pub fn floor_texture(seed: u64) -> Frame {
    let (w, h) = (640usize, 360usize);
    let mut img = Frame::new(w, h, [200, 160, 120]);
    // blue paint block (BGR 190,110,30 -> RGB 30,110,190)
    for y in 90..=280 {
        for x in 180..=460 {
            img.set_pixel(x, y, [30, 110, 190]);
        }
    }
    // white border
    for x in 180..=460 {
        for d in -2..=2 {
            let y0 = (90i32 + d).clamp(0, h as i32 - 1) as usize;
            let y1 = (280i32 + d).clamp(0, h as i32 - 1) as usize;
            img.set_pixel(x, y0, [245, 245, 245]);
            img.set_pixel(x, y1, [245, 245, 245]);
        }
    }
    for y in 90..=280 {
        for d in -2..=2 {
            let x0 = (180i32 + d).clamp(0, w as i32 - 1) as usize;
            let x1 = (460i32 + d).clamp(0, w as i32 - 1) as usize;
            img.set_pixel(x0, y, [245, 245, 245]);
            img.set_pixel(x1, y, [245, 245, 245]);
        }
    }
    // white court lines
    for x in 0..w {
        for d in -2..=2 {
            let y = (300i32 + d).clamp(0, h as i32 - 1) as usize;
            img.set_pixel(x, y, [245, 245, 245]);
        }
    }
    for y in 0..h {
        for d in -2..=2 {
            let x = (320i32 + d).clamp(0, w as i32 - 1) as usize;
            img.set_pixel(x, y, [245, 245, 245]);
        }
    }
    draw_circle(&mut img, 320, 180, 70, [245, 245, 245], 4);
    draw_circle(&mut img, 320, 180, 12, [245, 245, 245], -1);
    // wood grain and random marks
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    for _ in 0..220 {
        let x = (next() % w as u32) as i32;
        let y = (next() % h as u32) as i32;
        let c = 90 + (next() % 60) as i32;
        let r = 1 + (next() % 3) as i32;
        draw_circle(
            &mut img,
            x,
            y,
            r,
            [c as u8, (c + 30) as u8, (c + 70) as u8],
            -1,
        );
    }
    for _ in 0..40 {
        let x = (next() % w as u32) as i32;
        let y = (next() % h as u32) as i32;
        let dx = (next() % 80) as i32 - 40;
        let dy = (next() % 24) as i32 - 12;
        draw_line(&mut img, x, y, x + dx, y + dy, [170, 140, 110], 1);
    }
    img
}
