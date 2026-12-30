//! Play / action detection from the ball track, player tracks and shots.
//! Heuristic and camera-independent: works in court coordinates (metres).

use crate::match_pipeline::{round_n, Camera, COURT_HALF_WIDTH, COURT_LENGTH};
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct PersonObs {
    pub x: f64,
    pub z: f64,
    pub hue: Option<f64>,
    pub conf: f64,
}

#[derive(Clone, Debug)]
struct PersonTrack {
    id: i64,
    frames: Vec<i64>,
    xs: Vec<f64>,
    zs: Vec<f64>,
    hues: Vec<f64>,
    team: Option<String>,
    last_frame: i64,
}

impl PersonTrack {
    fn new(id: i64, frame: i64, x: f64, z: f64, hue: Option<f64>) -> Self {
        PersonTrack {
            id,
            frames: vec![frame],
            xs: vec![x],
            zs: vec![z],
            hues: hue.into_iter().collect(),
            team: None,
            last_frame: frame,
        }
    }

    fn add(&mut self, frame: i64, x: f64, z: f64, hue: Option<f64>) {
        self.frames.push(frame);
        self.xs.push(x);
        self.zs.push(z);
        if let Some(h) = hue {
            self.hues.push(h);
        }
        self.last_frame = frame;
    }

    fn pos_at(&self, frame: i64, max_dt: i64) -> Option<(f64, f64)> {
        if self.frames.is_empty() {
            return None;
        }
        if frame < self.frames[0] - max_dt || frame > self.frames[self.frames.len() - 1] + max_dt {
            return None;
        }
        let mut lo = 0usize;
        let mut hi = self.frames.len() - 1;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.frames[mid] < frame {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut i = lo;
        if i > 0 && (self.frames[i - 1] - frame).abs() < (self.frames[i] - frame).abs() {
            i -= 1;
        }
        if (self.frames[i] - frame).abs() > max_dt {
            return None;
        }
        Some((self.xs[i], self.zs[i]))
    }

    fn speed_at(&self, frame: i64, fps: f64, max_dt: i64) -> Option<f64> {
        let a = self.pos_at(frame - max_dt, max_dt)?;
        let b = self.pos_at(frame, max_dt)?;
        let dt = max_dt as f64 / fps;
        if dt <= 0.0 {
            return None;
        }
        Some(((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / dt)
    }
}

fn other(side: &str) -> String {
    if side == "home" {
        "away".to_string()
    } else {
        "home".to_string()
    }
}

fn team_at(t: f64, attacking: &str, switch_half: bool, duration: f64) -> String {
    if switch_half && duration > 0.0 && t >= duration / 2.0 {
        other(attacking)
    } else {
        attacking.to_string()
    }
}

fn track_persons(person_obs: &[(i64, Vec<PersonObs>)], fps: f64, stride: i64) -> Vec<PersonTrack> {
    let mut tracks: Vec<PersonTrack> = Vec::new();
    let gate = (1.2f64).max(9.0 * stride as f64 / fps);
    let max_gap = (1.2 * fps / stride.max(1) as f64).round() as i64;
    let mut next_id = 1i64;
    for (frame, obs) in person_obs {
        let active: Vec<usize> = tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| frame - t.last_frame <= max_gap)
            .map(|(i, _)| i)
            .collect();
        let mut used: Vec<i64> = Vec::new();
        for ob in obs {
            let (x, z) = (ob.x, ob.z);
            let mut best: Option<usize> = None;
            let mut best_d = gate;
            for &ti in &active {
                let t = &tracks[ti];
                if used.contains(&t.id) {
                    continue;
                }
                if let Some(p) = t.pos_at(t.last_frame, max_gap) {
                    let d = ((x - p.0).powi(2) + (z - p.1).powi(2)).sqrt();
                    if d < best_d {
                        best_d = d;
                        best = Some(ti);
                    }
                }
            }
            if let Some(ti) = best {
                tracks[ti].add(*frame, x, z, ob.hue);
                used.push(tracks[ti].id);
            } else {
                let t = PersonTrack::new(next_id, *frame, x, z, ob.hue);
                next_id += 1;
                used.push(t.id);
                tracks.push(t);
            }
        }
    }
    tracks
}

fn median(mut vals: Vec<f64>) -> f64 {
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = vals.len();
    if n % 2 == 1 {
        vals[n / 2]
    } else {
        (vals[n / 2 - 1] + vals[n / 2]) / 2.0
    }
}

fn angle_diff(a: f64, b: f64) -> f64 {
    // |angle(exp(i(a-b)))| in (-pi, pi]
    let mut d = (a - b) % (2.0 * std::f64::consts::PI);
    if d > std::f64::consts::PI {
        d -= 2.0 * std::f64::consts::PI;
    }
    if d < -std::f64::consts::PI {
        d += 2.0 * std::f64::consts::PI;
    }
    d.abs()
}

fn cluster_hues(tracks: &[PersonTrack]) -> std::collections::HashMap<i64, i32> {
    let mut hues: Vec<(i64, f64)> = Vec::new();
    for t in tracks {
        if t.frames.len() >= 4 && !t.hues.is_empty() {
            hues.push((t.id, median(t.hues.clone())));
        }
    }
    let mut out = std::collections::HashMap::new();
    if hues.len() < 2 {
        return out;
    }
    let ang: Vec<f64> = hues
        .iter()
        .map(|(_, h)| h * (2.0 * std::f64::consts::PI / 180.0))
        .collect();
    let mut c0 = ang[0];
    let mut c1 = ang[ang.len() / 2];
    for _ in 0..12 {
        let mut sum0 = (0.0f64, 0.0f64);
        let mut sum1 = (0.0f64, 0.0f64);
        let mut n0 = 0;
        let mut n1 = 0;
        for &a in &ang {
            if angle_diff(a, c0) <= angle_diff(a, c1) {
                sum0.0 += a.cos();
                sum0.1 += a.sin();
                n0 += 1;
            } else {
                sum1.0 += a.cos();
                sum1.1 += a.sin();
                n1 += 1;
            }
        }
        if n0 > 0 {
            c0 = sum0.1.atan2(sum0.0);
        }
        if n1 > 0 {
            c1 = sum1.1.atan2(sum1.0);
        }
    }
    for ((tid, _), &a) in hues.iter().zip(ang.iter()) {
        out.insert(
            *tid,
            if angle_diff(a, c0) <= angle_diff(a, c1) {
                0
            } else {
                1
            },
        );
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn assign_teams(
    tracks: &mut [PersonTrack],
    clusters: &std::collections::HashMap<i64, i32>,
    shots: &[Value],
    ball_court: &[(i64, f64, f64)],
    attacking: &str,
    switch_half: bool,
    duration: f64,
    fps: f64,
    stride: i64,
) {
    let max_dt = (0.5 * fps / stride.max(1) as f64).round().max(2.0) as i64;
    let mut votes: std::collections::HashMap<(i32, String), i32> = std::collections::HashMap::new();
    for sh in shots {
        let f = match sh.get("releaseFrame").and_then(|v| v.as_i64()) {
            Some(f) => f,
            None => continue,
        };
        let team = match sh.get("team").and_then(|v| v.as_str()) {
            Some(t) if t == "home" || t == "away" => t.to_string(),
            _ => continue,
        };
        let mut best: Option<usize> = None;
        let mut best_d = 2.5f64;
        let cx = sh.get("courtX").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let cz = sh.get("courtZ").and_then(|v| v.as_f64()).unwrap_or(0.0);
        for (ti, t) in tracks.iter().enumerate() {
            if let Some(p) = t.pos_at(f, max_dt) {
                let d = ((p.0 - cx).powi(2) + (p.1 - cz).powi(2)).sqrt();
                if d < best_d {
                    best_d = d;
                    best = Some(ti);
                }
            }
        }
        if let Some(ti) = best {
            if let Some(&c) = clusters.get(&tracks[ti].id) {
                *votes.entry((c, team)).or_insert(0) += 1;
            }
        }
    }
    let mut cluster_team: std::collections::HashMap<i32, String> = std::collections::HashMap::new();
    for c in 0..2 {
        let vh = *votes.get(&(c, "home".to_string())).unwrap_or(&0);
        let va = *votes.get(&(c, "away".to_string())).unwrap_or(&0);
        if vh > 0 || va > 0 {
            cluster_team.insert(
                c,
                if vh >= va {
                    "home".to_string()
                } else {
                    "away".to_string()
                },
            );
        }
    }
    if cluster_team.len() == 1 {
        let c = *cluster_team.keys().next().unwrap();
        let team = cluster_team.get(&c).unwrap().clone();
        cluster_team.insert(1 - c, other(&team));
    }
    if cluster_team.is_empty() {
        let mut near = [0i64; 2];
        for &(f, x, z) in ball_court {
            for t in tracks.iter() {
                if let Some(&c) = clusters.get(&t.id) {
                    if let Some(p) = t.pos_at(f, max_dt) {
                        if ((p.0 - x).powi(2) + (p.1 - z).powi(2)).sqrt() < 1.8 {
                            near[c as usize] += 1;
                        }
                    }
                }
            }
        }
        let first = if near[0] >= near[1] {
            attacking.to_string()
        } else {
            other(attacking)
        };
        cluster_team.insert(0, first.clone());
        cluster_team.insert(1, other(&first));
    }
    for t in tracks.iter_mut() {
        t.team = clusters
            .get(&t.id)
            .and_then(|c| cluster_team.get(c).cloned());
    }
    let _ = (switch_half, duration);
}

/// Maps reference-frame pixels to court metres.
pub trait CourtMapper {
    fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64);
}

impl CourtMapper for Camera {
    fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64) {
        Camera::court_at(self, px, py, height)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn detect_actions(
    ball_track: &[(i64, f64, f64)],
    person_obs: &[(i64, Vec<PersonObs>)],
    cam: &mut dyn CourtMapper,
    shots: &[Value],
    fps: f64,
    stride: i64,
    q_seconds: f64,
    quarters: i64,
    attacking: &str,
    switch_half: bool,
    duration: f64,
) -> Vec<Value> {
    if ball_track.is_empty() {
        return Vec::new();
    }
    let max_dt = (0.5 * fps / stride.max(1) as f64).round().max(2.0) as i64;

    let mut ball_court: Vec<(i64, f64, f64)> = Vec::new();
    for &(f, rx, ry) in ball_track {
        let (x, z) = cam.court_at(rx, ry, 1.0);
        if !(x.is_finite() && z.is_finite()) {
            continue;
        }
        if x.abs() > 14.0 || z < -6.0 || z > 22.0 {
            continue;
        }
        ball_court.push((f, x, z));
    }
    if ball_court.len() < 5 {
        return Vec::new();
    }

    let mut tracks = track_persons(person_obs, fps, stride);
    let clusters = cluster_hues(&tracks);
    assign_teams(
        &mut tracks,
        &clusters,
        shots,
        &ball_court,
        attacking,
        switch_half,
        duration,
        fps,
        stride,
    );

    let mut track_by_frame: std::collections::HashMap<i64, Vec<(usize, f64, f64)>> =
        std::collections::HashMap::new();
    for (ti, t) in tracks.iter().enumerate() {
        for i in 0..t.frames.len() {
            track_by_frame
                .entry(t.frames[i])
                .or_default()
                .push((ti, t.xs[i], t.zs[i]));
        }
    }

    let nearest_player = |frame: i64, x: f64, z: f64, radius: f64| -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut best_d = radius;
        if let Some(list) = track_by_frame.get(&frame) {
            for &(ti, px, pz) in list {
                let d = ((px - x).powi(2) + (pz - z).powi(2)).sqrt();
                if d < best_d {
                    best_d = d;
                    best = Some(ti);
                }
            }
        }
        best
    };

    // Ball owner per sample.
    let mut owner: Vec<Option<usize>> = Vec::with_capacity(ball_court.len());
    for &(f, x, z) in &ball_court {
        owner.push(nearest_player(f, x, z, 2.2));
    }
    let win = (0.25 * fps / stride.max(1) as f64).round().max(1.0) as usize;
    let mut smooth: Vec<Option<usize>> = Vec::with_capacity(owner.len());
    for i in 0..owner.len() {
        let from = i.saturating_sub(win);
        let to = (i + win + 1).min(owner.len());
        let mut counts: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for j in from..to {
            if let Some(ti) = owner[j] {
                *counts.entry(ti).or_insert(0) += 1;
            }
        }
        if let Some((&best_ti, &cnt)) = counts.iter().max_by_key(|(_, &c)| c) {
            smooth.push(if cnt >= 2 { Some(best_ti) } else { owner[i] });
        } else {
            smooth.push(None);
        }
    }

    // Out of bounds (banda / fondo).
    let mut out_events: Vec<Value> = Vec::new();
    let mut out_run: Vec<(i64, f64, f64, String)> = Vec::new();
    let flush_out = |out_run: &mut Vec<(i64, f64, f64, String)>, out_events: &mut Vec<Value>| {
        if out_run.len() >= 2 {
            let (f0, x0, z0, side) = &out_run[0];
            let f1 = out_run[out_run.len() - 1].0;
            out_events.push(json!({
                "frame": f0,
                "frameEnd": f1,
                "kind": if side == "banda" { "banda" } else { "fondo" },
                "x": x0,
                "z": z0,
            }));
        }
        out_run.clear();
    };
    for &(f, x, z) in &ball_court {
        let side = if x.abs() > COURT_HALF_WIDTH + 0.25 {
            Some("banda")
        } else if z < -0.25 {
            Some("fondo")
        } else {
            None
        };
        if let Some(side) = side {
            if !out_run.is_empty() && out_run[out_run.len() - 1].3 != side {
                flush_out(&mut out_run, &mut out_events);
            }
            out_run.push((f, x, z, side.to_string()));
        } else if !out_run.is_empty() {
            let gap_limit = (0.6 * fps / stride.max(1) as f64).round().max(3.0) as i64;
            if f - out_run[out_run.len() - 1].0 > gap_limit || out_run.len() >= 2 {
                flush_out(&mut out_run, &mut out_events);
            }
        }
    }

    // Possessions.
    let mut shot_frames: Vec<(i64, &Value)> = shots
        .iter()
        .filter_map(|sh| Some((sh.get("releaseFrame")?.as_i64()?, sh)))
        .collect();
    shot_frames.sort_by_key(|(f, _)| *f);
    let mut shot_end_frames: Vec<(i64, &Value)> = shots
        .iter()
        .filter_map(|sh| {
            let rf = sh.get("releaseFrame")?.as_i64()?;
            let ef = sh.get("endFrame").and_then(|v| v.as_i64()).unwrap_or(rf);
            Some((ef, sh))
        })
        .collect();
    shot_end_frames.sort_by_key(|(f, _)| *f);

    let shot_between = |f0: i64, f1: i64| -> Option<&Value> {
        for (sf, sh) in &shot_frames {
            if *sf >= f0 - max_dt && *sf <= f1 + max_dt {
                return Some(*sh);
            }
        }
        None
    };
    let shot_ending_before = |f: i64, window: i64| -> Option<&Value> {
        let mut best = None;
        for (ef, sh) in &shot_end_frames {
            if *ef >= f - window && *ef <= f {
                best = Some(*sh);
            }
        }
        best
    };

    struct Segment {
        i0: usize,
        i1: usize,
        team: Option<String>,
        track: Option<usize>,
        frames: Vec<i64>,
    }
    let mut segments: Vec<Segment> = Vec::new();
    let mut cur: Option<Segment> = None;
    for (i, &(f, _x, _z)) in ball_court.iter().enumerate() {
        let t = smooth[i];
        let team = t.and_then(|ti| tracks[ti].team.clone());
        match cur.as_mut() {
            None => {
                if let Some(ti) = t {
                    cur = Some(Segment {
                        i0: i,
                        i1: i,
                        team,
                        track: Some(ti),
                        frames: vec![f],
                    });
                }
            }
            Some(seg) => {
                let same = match (t, seg.track) {
                    (Some(ti), Some(sti)) => ti == sti,
                    (None, _) => team.is_some() && team == seg.team,
                    _ => false,
                };
                let gap = f - seg.frames[seg.frames.len() - 1];
                let gap_limit = (0.8 * fps / stride.max(1) as f64).round().max(4.0) as i64;
                if same && gap <= gap_limit {
                    seg.i1 = i;
                    seg.frames.push(f);
                    if team.is_some() {
                        seg.team = team;
                    }
                    if t.is_some() {
                        seg.track = t;
                    }
                } else {
                    let done = cur.take().unwrap();
                    segments.push(done);
                    if let Some(ti) = t {
                        cur = Some(Segment {
                            i0: i,
                            i1: i,
                            team,
                            track: Some(ti),
                            frames: vec![f],
                        });
                    }
                }
            }
        }
    }
    if let Some(seg) = cur {
        segments.push(seg);
    }

    // Merge segments separated by a shot (same team keeps the ball) and drop tiny ones.
    let mut merged: Vec<Segment> = Vec::new();
    for seg in segments {
        if seg.i1 - seg.i0 < 1 {
            continue;
        }
        if let Some(prev) = merged.last_mut() {
            let gap_frames = ball_court[seg.i0].0 - ball_court[prev.i1].0;
            let sh = shot_between(ball_court[prev.i1].0, ball_court[seg.i0].0);
            let max_gap = (6.0 * fps / stride.max(1) as f64).round() as i64;
            if sh.is_some() && prev.team == seg.team && gap_frames <= max_gap {
                prev.i1 = seg.i1;
                prev.frames.extend(seg.frames);
                continue;
            }
        }
        merged.push(seg);
    }

    // With no person detections (HSV-only run) fall back to segmenting the ball
    // track by gaps: this still yields possessions, inbounds and rebounds.
    if merged.is_empty() && !ball_court.is_empty() {
        let gap_limit = (0.8 * fps / stride.max(1) as f64).round().max(4.0) as i64;
        let mut start = 0usize;
        let push_seg = |i0: usize, i1: usize, out: &mut Vec<Segment>| {
            if i1 <= i0 {
                return;
            }
            let frames: Vec<i64> = ball_court[i0..=i1].iter().map(|p| p.0).collect();
            let team = Some(team_at(
                frames[0] as f64 / fps,
                attacking,
                switch_half,
                duration,
            ));
            out.push(Segment {
                i0,
                i1,
                team,
                track: None,
                frames,
            });
        };
        for i in 1..ball_court.len() {
            if ball_court[i].0 - ball_court[i - 1].0 > gap_limit {
                push_seg(start, i - 1, &mut merged);
                start = i;
            }
        }
        push_seg(start, ball_court.len() - 1, &mut merged);
    }

    let mut actions: Vec<Value> = Vec::new();
    let add_action = |actions: &mut Vec<Value>,
                      frame: i64,
                      frame_end: i64,
                      kind: &str,
                      team: &str,
                      detail: &str,
                      confidence: f64,
                      extra: Value| {
        let t = (frame as f64 / fps).max(0.0);
        let t_end = (frame_end as f64 / fps).max(t);
        let (q, clock) = crate::match_pipeline::quarter_clock(t, q_seconds, quarters);
        let mut ev = json!({
            "id": "",
            "type": "action",
            "kind": kind,
            "t": round_n(t, 2),
            "tEnd": round_n(t_end, 2),
            "q": q,
            "clock": round_n(clock, 1),
            "team": team,
            "player": format!("{team}-unassigned"),
            "detail": detail,
            "confidence": round_n(confidence.clamp(0.0, 1.0), 2),
            "scoreAfter": {"home": 0, "away": 0},
        });
        if let (Some(obj), Some(extra_obj)) = (ev.as_object_mut(), extra.as_object()) {
            for (k, v) in extra_obj {
                obj.insert(k.clone(), v.clone());
            }
        }
        actions.push(ev);
    };

    // Possession / attack events.
    for seg in &merged {
        let f0 = ball_court[seg.i0].0;
        let f1 = ball_court[seg.i1].0;
        let dur = (f1 - f0) as f64 / fps;
        let team = seg
            .team
            .clone()
            .unwrap_or_else(|| team_at(f0 as f64 / fps, attacking, switch_half, duration));
        let (x0, z0) = (ball_court[seg.i0].1, ball_court[seg.i0].2);
        let sh = shot_between(f0, f1);
        let mut out_after: Option<&Value> = None;
        for oe in &out_events {
            let of = oe["frame"].as_i64().unwrap_or(0);
            let lim = (2.0 * fps / stride.max(1) as f64).round() as i64;
            if of >= f1 - max_dt && of <= f1 + lim {
                out_after = Some(oe);
            }
        }
        let (outcome, end_frame) = if let Some(sh) = sh {
            (
                "tiro",
                sh.get("endFrame").and_then(|v| v.as_i64()).unwrap_or(f1),
            )
        } else if let Some(oe) = out_after {
            ("saque", oe["frame"].as_i64().unwrap_or(f1))
        } else {
            (if dur >= 1.0 { "perdida" } else { "fin" }, f1)
        };
        let detail = match outcome {
            "tiro" => {
                if dur <= 8.0 && (z0 > COURT_LENGTH - 1.0 || x0.abs() > 4.0) {
                    "Contraataque"
                } else if dur <= 12.0 {
                    "Ataque rápido"
                } else {
                    "Ataque posicional"
                }
            }
            "saque" => "Ataque cortado por saque",
            "perdida" => "Posesión perdida",
            _ => "Posesión",
        };
        let track_has_team = seg
            .track
            .map(|ti| tracks[ti].team.is_some())
            .unwrap_or(false);
        let conf =
            0.55 + if sh.is_some() { 0.2 } else { 0.0 } + if track_has_team { 0.1 } else { 0.0 };
        add_action(
            &mut actions,
            f0,
            end_frame,
            "ataque",
            &team,
            detail,
            conf,
            json!({"outcome": outcome, "courtX": round_n(x0, 2), "courtZ": round_n(z0, 2)}),
        );
    }

    // Inbounds (banda / fondo).
    for oe in &out_events {
        let f0 = oe["frame"].as_i64().unwrap_or(0);
        let f1 = oe["frameEnd"].as_i64().unwrap_or(f0);
        let mut next_team: Option<String> = None;
        for seg in &merged {
            if ball_court[seg.i0].0 >= f1 - max_dt {
                next_team = seg.team.clone();
                break;
            }
        }
        let next_team =
            next_team.unwrap_or_else(|| team_at(f0 as f64 / fps, attacking, switch_half, duration));
        let kind = oe["kind"].as_str().unwrap_or("banda");
        let label = if kind == "banda" {
            "Saque de banda"
        } else {
            "Saque de fondo"
        };
        add_action(
            &mut actions,
            f0,
            f1,
            kind,
            &next_team,
            label,
            0.6,
            json!({"courtX": round_n(oe["x"].as_f64().unwrap_or(0.0), 2), "courtZ": round_n(oe["z"].as_f64().unwrap_or(0.0), 2)}),
        );
    }

    // Saque de fondo after a made basket.
    for (sf, sh) in &shot_frames {
        if sh.get("outcome").and_then(|v| v.as_str()) != Some("made") {
            continue;
        }
        let ef = sh.get("endFrame").and_then(|v| v.as_i64()).unwrap_or(*sf);
        for seg in &merged {
            let f0 = ball_court[seg.i0].0;
            let f1 = ball_court[seg.i1].0;
            if f1 < ef {
                continue;
            }
            if f0 > ef + (7.0 * fps / stride.max(1) as f64).round() as i64 {
                break;
            }
            let (x0, z0) = (ball_court[seg.i0].1, ball_court[seg.i0].2);
            if z0 < 2.5 && x0.abs() < 8.0 {
                let team = seg.team.clone().unwrap_or_else(|| {
                    other(sh.get("team").and_then(|v| v.as_str()).unwrap_or(attacking))
                });
                add_action(
                    &mut actions,
                    f0.max(ef),
                    f1,
                    "fondo",
                    &team,
                    "Saque de fondo tras canasta",
                    0.55,
                    json!({"courtX": round_n(x0, 2), "courtZ": round_n(z0, 2)}),
                );
            }
            break;
        }
    }

    // Rebounds after missed shots.
    for (sf, sh) in &shot_frames {
        if sh.get("outcome").and_then(|v| v.as_str()) != Some("miss") {
            continue;
        }
        let ef = sh.get("endFrame").and_then(|v| v.as_i64()).unwrap_or(*sf);
        for seg in &merged {
            let f0 = ball_court[seg.i0].0;
            let f1 = ball_court[seg.i1].0;
            if f1 < ef {
                continue;
            }
            if f0 > ef + (5.0 * fps / stride.max(1) as f64).round() as i64 {
                break;
            }
            let reb_team = match &seg.team {
                Some(t) => t.clone(),
                None => break,
            };
            let off = Some(reb_team.as_str()) == sh.get("team").and_then(|v| v.as_str());
            add_action(
                &mut actions,
                f0.max(ef),
                f1,
                "rebote",
                &reb_team,
                if off {
                    "Rebote ofensivo"
                } else {
                    "Rebote defensivo"
                },
                0.5,
                json!({"courtX": round_n(ball_court[seg.i0].1, 2), "courtZ": round_n(ball_court[seg.i0].2, 2)}),
            );
            break;
        }
    }

    // Turnovers.
    for k in 1..merged.len() {
        let prev = &merged[k - 1];
        let seg = &merged[k];
        let f_prev_end = ball_court[prev.i1].0;
        let f_start = ball_court[seg.i0].0;
        if f_start - f_prev_end > (3.0 * fps / stride.max(1) as f64).round() as i64 {
            continue;
        }
        if shot_between(f_prev_end, f_start).is_some() {
            continue;
        }
        if shot_ending_before(
            f_prev_end,
            (2.5 * fps / stride.max(1) as f64).round() as i64,
        )
        .is_some()
        {
            continue;
        }
        if out_events.iter().any(|oe| {
            let of = oe["frame"].as_i64().unwrap_or(0);
            of >= f_prev_end - max_dt && of <= f_start + max_dt
        }) {
            continue;
        }
        if prev.team.is_some() && seg.team.is_some() && prev.team != seg.team {
            let team = prev.team.clone().unwrap();
            add_action(
                &mut actions,
                f_prev_end,
                f_start,
                "perdida",
                &team,
                "Pérdida de balón",
                0.45,
                json!({"courtX": round_n(ball_court[prev.i1].1, 2), "courtZ": round_n(ball_court[prev.i1].2, 2)}),
            );
        }
    }

    // Screens (bloqueo directo / indirecto) and cuts.
    let screen_win = (0.4 * fps / stride.max(1) as f64).round().max(2.0) as i64;
    for seg in &merged {
        let (i0, i1) = (seg.i0, seg.i1);
        if i1 - i0 < 3 {
            continue;
        }
        let handler = match seg.track {
            Some(ti) => ti,
            None => continue,
        };
        let team = match &seg.team {
            Some(t) => t.clone(),
            None => continue,
        };
        let mut direct_done = false;
        let mut indirect_done = false;
        let mut cut_done = false;
        for i in i0..=i1 {
            let (f, bx, bz) = ball_court[i];
            let (hx, hz) = tracks[handler].pos_at(f, max_dt).unwrap_or((bx, bz));
            let hspeed = tracks[handler].speed_at(f, fps, screen_win).unwrap_or(0.0);
            if let Some(list) = track_by_frame.get(&f) {
                for &(ti, px, pz) in list {
                    if ti == handler || tracks[ti].team.as_deref() != Some(team.as_str()) {
                        continue;
                    }
                    let d = ((px - hx).powi(2) + (pz - hz).powi(2)).sqrt();
                    if d > 1.8 {
                        continue;
                    }
                    let sp = match tracks[ti].speed_at(f, fps, screen_win) {
                        Some(s) => s,
                        None => continue,
                    };
                    if !direct_done && sp < 1.0 && hspeed > 1.2 && d < 1.5 {
                        let later = tracks[handler].pos_at(
                            f + (1.2 * fps / stride.max(1) as f64).round() as i64,
                            max_dt,
                        );
                        if let Some(l) = later {
                            if l.1 < hz - 0.4 {
                                add_action(
                                    &mut actions,
                                    f,
                                    f + (1.0 * fps / stride.max(1) as f64).round() as i64,
                                    "bloqueo_directo",
                                    &team,
                                    "Bloqueo directo (pantalla al balón)",
                                    0.5,
                                    json!({"courtX": round_n(px, 2), "courtZ": round_n(pz, 2)}),
                                );
                                direct_done = true;
                                break;
                            }
                        }
                    }
                    if !indirect_done && !direct_done && sp < 0.8 && d > 1.5 {
                        for &(t2, qx, qz) in list {
                            if t2 == handler
                                || t2 == ti
                                || tracks[t2].team.as_deref() != Some(team.as_str())
                            {
                                continue;
                            }
                            let d2 = ((qx - px).powi(2) + (qz - pz).powi(2)).sqrt();
                            if d2 < 1.5 {
                                let sp2 = tracks[t2].speed_at(f, fps, screen_win).unwrap_or(0.0);
                                if sp2 > 1.5 {
                                    add_action(
                                        &mut actions,
                                        f,
                                        f + (1.0 * fps / stride.max(1) as f64).round() as i64,
                                        "bloqueo_indirecto",
                                        &team,
                                        "Bloqueo indirecto (pantalla sin balón)",
                                        0.4,
                                        json!({"courtX": round_n(px, 2), "courtZ": round_n(pz, 2)}),
                                    );
                                    indirect_done = true;
                                    break;
                                }
                            }
                        }
                        if indirect_done {
                            break;
                        }
                    }
                }
            }
            if !cut_done && team == team_at(f as f64 / fps, attacking, switch_half, duration) {
                if let Some(list) = track_by_frame.get(&f) {
                    for &(ti, px, pz) in list {
                        if ti == handler || tracks[ti].team.as_deref() != Some(team.as_str()) {
                            continue;
                        }
                        let sp = match tracks[ti].speed_at(f, fps, screen_win) {
                            Some(s) if s >= 4.5 => s,
                            _ => continue,
                        };
                        let _ = sp;
                        let later = tracks[ti].pos_at(
                            f + (0.6 * fps / stride.max(1) as f64).round() as i64,
                            max_dt,
                        );
                        if let Some(l) = later {
                            if l.1 < pz - 1.0 && pz < 10.0 {
                                add_action(
                                    &mut actions,
                                    f,
                                    f + (0.8 * fps / stride.max(1) as f64).round() as i64,
                                    "corte",
                                    &team,
                                    "Corte hacia el aro",
                                    0.4,
                                    json!({"courtX": round_n(px, 2), "courtZ": round_n(pz, 2)}),
                                );
                                cut_done = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    // On-ball defence: an opponent stays close to the ball handler.
    let defend_win = ((0.5 * fps / stride.max(1) as f64).round_ties_even() as i64).max(2);
    for seg in &merged {
        let (i0, i1) = (seg.i0, seg.i1);
        if i1 - i0 < 3 {
            continue;
        }
        let handler = match seg.track {
            Some(ti) => ti,
            None => continue,
        };
        let team = match &seg.team {
            Some(t) => t.clone(),
            None => continue,
        };
        let mut run_start: Option<i64> = None;
        let mut run_pos: Option<(f64, f64)> = None;
        for i in i0..=i1 {
            let (f, bx, bz) = ball_court[i];
            let (hx, hz) = tracks[handler].pos_at(f, max_dt).unwrap_or((bx, bz));
            let mut best: Option<(f64, f64)> = None;
            let mut best_d = 1.8;
            if let Some(list) = track_by_frame.get(&f) {
                for &(ti, px, pz) in list {
                    if ti == handler
                        || tracks[ti].team.is_none()
                        || tracks[ti].team.as_deref() == Some(team.as_str())
                    {
                        continue;
                    }
                    let d = ((px - hx).powi(2) + (pz - hz).powi(2)).sqrt();
                    if d < best_d {
                        best_d = d;
                        best = Some((px, pz));
                    }
                }
            }
            let Some((px, pz)) = best else {
                run_start = None;
                run_pos = None;
                continue;
            };
            if run_start.is_none() {
                run_start = Some(f);
                run_pos = Some((px, pz));
            } else if f - run_start.unwrap_or(f) >= defend_win * stride.max(1) {
                let (rx, rz) = run_pos.unwrap_or((px, pz));
                add_action(
                    &mut actions,
                    run_start.unwrap_or(f),
                    f,
                    "defensa",
                    &team,
                    "Defensa al balón",
                    0.45,
                    json!({"courtX": round_n(rx, 2), "courtZ": round_n(rz, 2)}),
                );
                break;
            }
        }
    }

    // Passes: fast ball movement between two different owners.
    for k in 1..ball_court.len() {
        let (f, x, z) = ball_court[k];
        let (pf, px, pz) = ball_court[k - 1];
        let dt = (f - pf) as f64 / fps;
        if dt <= 0.0 {
            continue;
        }
        let speed = ((x - px).powi(2) + (z - pz).powi(2)).sqrt() / dt;
        if speed < 7.0 {
            continue;
        }
        let a = smooth[k - 1];
        let b = smooth[k];
        let (a, b) = match (a, b) {
            (Some(a), Some(b)) if a != b => (a, b),
            _ => continue,
        };
        let _ = b;
        if shot_between(pf - max_dt, f + max_dt).is_some() {
            continue;
        }
        if out_events.iter().any(|oe| {
            let of = oe["frame"].as_i64().unwrap_or(0);
            of >= pf - max_dt && of <= f + max_dt
        }) {
            continue;
        }
        let team = tracks[a]
            .team
            .clone()
            .unwrap_or_else(|| team_at(pf as f64 / fps, attacking, switch_half, duration));
        add_action(
            &mut actions,
            pf,
            f,
            "pase",
            &team,
            "Pase",
            0.4,
            json!({"courtX": round_n(px, 2), "courtZ": round_n(pz, 2)}),
        );
    }

    actions.sort_by(|a, b| {
        let ta = a["t"].as_f64().unwrap_or(0.0);
        let tb = b["t"].as_f64().unwrap_or(0.0);
        ta.partial_cmp(&tb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let ka = a["kind"].as_str().unwrap_or("");
                let kb = b["kind"].as_str().unwrap_or("");
                ka.cmp(kb)
            })
    });
    actions
}
