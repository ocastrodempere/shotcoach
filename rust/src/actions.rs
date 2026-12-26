//! Play / action detection from the ball track, player tracks and shots.
//!
//! All geometry is in court metres (x across, z from the baseline to
//! half-court), so it is independent of the camera. Detected events
//! (`type: "action"`): ataque, banda, fondo, bloqueo_directo,
//! bloqueo_indirecto, defensa, corte, pase, rebote, perdida.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::geom::{clamp, court_uv, quarter_clock, Camera, COURT_HALF_WIDTH, COURT_LENGTH};

pub const _ATTACK_Z: f64 = COURT_LENGTH;
const OUT_MARGIN: f64 = 0.25;

pub trait CourtMap {
    fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64);
}

impl CourtMap for Camera {
    fn court_at(&mut self, px: f64, py: f64, height: f64) -> (f64, f64) {
        Camera::court_at(self, px, py, height)
    }
}

#[derive(Clone, Debug)]
pub struct PersonObs {
    pub x: f64,
    pub z: f64,
    pub hue: Option<f64>,
    pub conf: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ShotRef {
    pub release_frame: Option<i32>,
    pub end_frame: Option<i32>,
    pub team: Option<String>,
    pub outcome: Option<String>,
    pub court_x: f64,
    pub court_z: f64,
}

pub struct Params<'a> {
    pub ball_track: &'a [(i32, f64, f64)],
    pub person_obs: &'a [(i32, Vec<PersonObs>)],
    pub shots: &'a [ShotRef],
    pub fps: f64,
    pub stride: i64,
    pub q_seconds: f64,
    pub quarters: i64,
    pub attacking: &'a str,
    pub switch_half: bool,
    pub duration: f64,
}

fn other(side: &str) -> &'static str {
    if side == "away" { "home" } else { "away" }
}

fn team_at(t: f64, attacking: &str, switch_half: bool, duration: f64) -> &'static str {
    if switch_half && duration > 0.0 && t >= duration / 2.0 { other(attacking) } else { if attacking == "away" { "away" } else { "home" } }
}

struct PersonTrack {
    id: i32,
    frames: Vec<i32>,
    xs: Vec<f64>,
    zs: Vec<f64>,
    hues: Vec<f64>,
    team: Option<&'static str>,
    last_frame: i32,
}

impl PersonTrack {
    fn new(tid: i32, frame: i32, x: f64, z: f64, hue: Option<f64>) -> Self {
        PersonTrack {
            id: tid,
            frames: vec![frame],
            xs: vec![x],
            zs: vec![z],
            hues: hue.into_iter().collect(),
            team: None,
            last_frame: frame,
        }
    }
    fn add(&mut self, frame: i32, x: f64, z: f64, hue: Option<f64>) {
        self.frames.push(frame);
        self.xs.push(x);
        self.zs.push(z);
        if let Some(h) = hue {
            self.hues.push(h);
        }
        self.last_frame = frame;
    }
    fn pos_at(&self, frame: i32, max_dt: i32) -> Option<(f64, f64)> {
        if self.frames.is_empty() {
            return None;
        }
        if frame < self.frames[0] - max_dt || frame > *self.frames.last().unwrap() + max_dt {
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
    fn speed_at(&self, frame: i32, fps: f64, max_dt: i32) -> Option<f64> {
        let a = self.pos_at(frame - max_dt, max_dt)?;
        let b = self.pos_at(frame, max_dt)?;
        let dt = max_dt as f64 / fps;
        if dt <= 0.0 {
            return None;
        }
        Some(((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / dt)
    }
    fn median_hue(&self) -> Option<f64> {
        if self.hues.is_empty() {
            return None;
        }
        let mut v = self.hues.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(v[v.len() / 2])
    }
}

fn track_persons(person_obs: &[(i32, Vec<PersonObs>)], fps: f64, stride: i64) -> Vec<PersonTrack> {
    let mut tracks: Vec<PersonTrack> = Vec::new();
    let gate = (9.0 * stride as f64 / fps).max(1.2);
    let max_gap = (1.2 * fps / stride.max(1) as f64).round() as i32;
    let mut next_id = 1;
    for (frame, obs) in person_obs {
        let active: Vec<usize> = (0..tracks.len()).filter(|&i| *frame - tracks[i].last_frame <= max_gap).collect();
        let mut used: HashSet<i32> = HashSet::new();
        for ob in obs {
            let mut best: Option<usize> = None;
            let mut best_d = gate;
            for &ti in &active {
                let t = &tracks[ti];
                if used.contains(&t.id) {
                    continue;
                }
                let d = ((ob.x - *t.xs.last().unwrap()).powi(2) + (ob.z - *t.zs.last().unwrap()).powi(2)).sqrt();
                if d < best_d {
                    best_d = d;
                    best = Some(ti);
                }
            }
            if let Some(ti) = best {
                let id = tracks[ti].id;
                tracks[ti].add(*frame, ob.x, ob.z, ob.hue);
                used.insert(id);
            } else {
                let t = PersonTrack::new(next_id, *frame, ob.x, ob.z, ob.hue);
                used.insert(next_id);
                next_id += 1;
                tracks.push(t);
            }
        }
    }
    tracks
}

/// Split track torso hues into two clusters (0/1). Returns None when the two
/// clusters are not clearly separated on the hue circle (white/black kits,
/// similar colours): colour cannot tell the teams apart there.
fn cluster_hues(tracks: &[PersonTrack]) -> Option<HashMap<i32, u8>> {
    let hues: Vec<(i32, f64)> = tracks
        .iter()
        .filter(|t| t.frames.len() >= 4)
        .filter_map(|t| t.median_hue().map(|h| (t.id, h)))
        .collect();
    if hues.len() < 2 {
        return None;
    }
    let ang: Vec<f64> = hues.iter().map(|&(_, h)| h * 2.0 * std::f64::consts::PI / 180.0).collect();
    let mut c0 = ang[0];
    let mut c1 = ang[ang.len() / 2];
    for _ in 0..12 {
        let mut sum0 = (0.0, 0.0);
        let mut sum1 = (0.0, 0.0);
        let mut n0 = 0;
        let mut n1 = 0;
        for &a in &ang {
            let d0 = circ_dist(a, c0);
            let d1 = circ_dist(a, c1);
            if d0 <= d1 {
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
    let sep = circ_dist(c0, c1);
    // Less than ~30° on the hue circle (15 OpenCV hue units): same colour.
    if sep < 0.52 {
        return None;
    }
    let mut out = HashMap::new();
    for (&(tid, _), &a) in hues.iter().zip(ang.iter()) {
        out.insert(tid, if circ_dist(a, c0) <= circ_dist(a, c1) { 0u8 } else { 1u8 });
    }
    Some(out)
}

fn circ_dist(a: f64, b: f64) -> f64 {
    let d = (a - b).sin().atan2((a - b).cos());
    d.abs()
}

struct TeamAssignment<'a> {
    attacking: &'a str,
    switch_half: bool,
    duration: f64,
    fps: f64,
    stride: i64,
}

fn assign_teams(
    tracks: &mut [PersonTrack],
    clusters: Option<&HashMap<i32, u8>>,
    shots: &[ShotRef],
    ball_court: &[(i32, f64, f64)],
    ctx: &TeamAssignment,
) {
    let max_dt = ((0.5 * ctx.fps / ctx.stride.max(1) as f64).round() as i32).max(2);
    if let Some(clusters) = clusters {
        let mut votes: HashMap<(u8, &'static str), i32> = HashMap::new();
        for sh in shots {
            let (Some(f), Some(team)) = (sh.release_frame, sh.team.as_deref()) else { continue };
            if team != "home" && team != "away" {
                continue;
            }
            let team: &'static str = if team == "away" { "away" } else { "home" };
            let mut best: Option<(i32, f64)> = None;
            for t in tracks.iter() {
                if let Some((x, z)) = t.pos_at(f, max_dt) {
                    let d = ((x - sh.court_x).powi(2) + (z - sh.court_z).powi(2)).sqrt();
                    if d < 2.5 && (best.is_none() || d < best.unwrap().1) {
                        best = Some((t.id, d));
                    }
                }
            }
            if let Some((tid, _)) = best {
                if let Some(&c) = clusters.get(&tid) {
                    *votes.entry((c, team)).or_insert(0) += 1;
                }
            }
        }
        let mut cluster_team: HashMap<u8, &'static str> = HashMap::new();
        for c in [0u8, 1u8] {
            let vh = votes.get(&(c, "home")).copied().unwrap_or(0);
            let va = votes.get(&(c, "away")).copied().unwrap_or(0);
            if vh > 0 || va > 0 {
                cluster_team.insert(c, if vh >= va { "home" } else { "away" });
            }
        }
        if cluster_team.len() == 1 {
            let (&c, &tm) = cluster_team.iter().next().unwrap();
            cluster_team.insert(1 - c, other(tm));
        }
        if cluster_team.is_empty() {
            // no shots to anchor: the cluster with more time near the ball attacks
            let mut near = [0i32; 2];
            for &(f, x, z) in ball_court {
                for t in tracks.iter() {
                    let Some(&c) = clusters.get(&t.id) else { continue };
                    if let Some((px, pz)) = t.pos_at(f, max_dt) {
                        if ((px - x).powi(2) + (pz - z).powi(2)).sqrt() < 1.8 {
                            near[c as usize] += 1;
                        }
                    }
                }
            }
            let first = if near[0] >= near[1] { team_at(0.0, ctx.attacking, ctx.switch_half, ctx.duration) } else { other(team_at(0.0, ctx.attacking, ctx.switch_half, ctx.duration)) };
            cluster_team.insert(0, first);
            cluster_team.insert(1, other(first));
        }
        for t in tracks.iter_mut() {
            if let Some(c) = clusters.get(&t.id) {
                t.team = cluster_team.get(c).copied();
            }
        }
    }
    // Anchors for tracks the hue clustering could not label (missing colour,
    // white/black kits or indistinguishable clusters): the ball handler at
    // each shot belongs to the shooting team; then nearby players inherit the
    // opposite team (they are guarding); finally the attack schedule.
    if tracks.iter().all(|t| t.team.is_none()) || tracks.iter().any(|t| t.team.is_none()) {
        let mut votes: HashMap<i32, (i32, i32)> = HashMap::new();
        for sh in shots {
            let (Some(f), Some(team)) = (sh.release_frame, sh.team.as_deref()) else { continue };
            if team != "home" && team != "away" {
                continue;
            }
            let home = team == "home";
            for back in [0i32, 1, 2, 3, 4, 5, 6] {
                let ff = f - back * ctx.stride as i32;
                let mut best: Option<(i32, f64)> = None;
                for t in tracks.iter() {
                    if t.team.is_some() {
                        continue;
                    }
                    if let Some((x, z)) = t.pos_at(ff, max_dt) {
                        let d = ((x - sh.court_x).powi(2) + (z - sh.court_z).powi(2)).sqrt();
                        if d < 2.5 && (best.is_none() || d < best.unwrap().1) {
                            best = Some((t.id, d));
                        }
                    }
                }
                if let Some((tid, d)) = best {
                    let e = votes.entry(tid).or_insert((0, 0));
                    if d < 1.5 {
                        if home { e.0 += 2 } else { e.1 += 2 }
                    } else if home { e.0 += 1 } else { e.1 += 1 }
                }
            }
        }
        for t in tracks.iter_mut() {
            if t.team.is_none() {
                if let Some(&(h, a)) = votes.get(&t.id) {
                    if h != a {
                        t.team = Some(if h > a { "home" } else { "away" });
                    }
                }
            }
        }
        // Proximity propagation: an unlabelled player who spends time next to
        // a labelled player is most likely his defender.
        for _ in 0..2 {
            let mut pv: HashMap<i32, (i32, i32)> = HashMap::new();
            for a in tracks.iter() {
                let Some(ta) = a.team else { continue };
                for b in tracks.iter() {
                    if b.team.is_some() || a.id == b.id {
                        continue;
                    }
                    let mut close = 0;
                    let mut total = 0;
                    for (f, x, z) in a.frames.iter().zip(a.xs.iter()).zip(a.zs.iter()).map(|((f, x), z)| (*f, *x, *z)) {
                        if let Some((bx, bz)) = b.pos_at(f, max_dt) {
                            total += 1;
                            if ((bx - x).powi(2) + (bz - z).powi(2)).sqrt() < 2.0 {
                                close += 1;
                            }
                        }
                    }
                    if total >= 5 && close as f64 / total as f64 >= 0.35 {
                        let e = pv.entry(b.id).or_insert((0, 0));
                        if ta == "home" { e.1 += close } else { e.0 += close }
                    }
                }
            }
            for t in tracks.iter_mut() {
                if t.team.is_none() {
                    if let Some(&(h, a)) = pv.get(&t.id) {
                        if h != a {
                            t.team = Some(if h > a { "home" } else { "away" });
                        }
                    }
                }
            }
        }
        for t in tracks.iter_mut() {
            if t.team.is_none() && !t.frames.is_empty() {
                let mid = t.frames[t.frames.len() / 2] as f64 / ctx.fps;
                t.team = Some(team_at(mid, ctx.attacking, ctx.switch_half, ctx.duration));
            }
        }
    }
}

struct Seg {
    i0: usize,
    i1: usize,
    team: Option<&'static str>,
    track_idx: usize,
    frames: Vec<i32>,
}

/// Detect play actions from the ball track, player observations and shots.
pub fn detect_actions(params: &Params, cam: &mut dyn CourtMap) -> Vec<Value> {
    if params.ball_track.is_empty() {
        return Vec::new();
    }
    let fps = params.fps;
    let stride = params.stride.max(1);
    let max_dt = ((0.5 * fps / stride as f64).round() as i32).max(2);

    let mut ball_court: Vec<(i32, f64, f64)> = Vec::with_capacity(params.ball_track.len());
    for &(f, rx, ry) in params.ball_track {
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

    let mut tracks = track_persons(params.person_obs, fps, stride);
    let clusters = cluster_hues(&tracks);
    let ctx = TeamAssignment { attacking: params.attacking, switch_half: params.switch_half, duration: params.duration, fps, stride };
    assign_teams(&mut tracks, clusters.as_ref(), params.shots, &ball_court, &ctx);

    // Index track indices by frame for quick nearest-player queries.
    let mut track_by_frame: HashMap<i32, Vec<(usize, f64, f64)>> = HashMap::new();
    for (ti, t) in tracks.iter().enumerate() {
        for (f, x, z) in t.frames.iter().zip(t.xs.iter()).zip(t.zs.iter()).map(|((f, x), z)| (*f, *x, *z)) {
            track_by_frame.entry(f).or_default().push((ti, x, z));
        }
    }

    let nearest_player = |frame: i32, x: f64, z: f64, radius: f64| -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        if let Some(list) = track_by_frame.get(&frame) {
            for &(ti, px, pz) in list {
                let d = ((px - x).powi(2) + (pz - z).powi(2)).sqrt();
                if d < radius && (best.is_none() || d < best.unwrap().1) {
                    best = Some((ti, d));
                }
            }
        }
        best.map(|b| b.0)
    };

    // ── Ball owner per sample ────────────────────────────────────────────────
    let owner: Vec<Option<usize>> = ball_court.iter().map(|&(f, x, z)| nearest_player(f, x, z, 2.2)).collect();
    let win = ((0.25 * fps / stride as f64).round() as i32).max(1) as usize;
    let mut smooth: Vec<Option<usize>> = Vec::with_capacity(owner.len());
    for i in 0..owner.len() {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        let lo = i.saturating_sub(win);
        let hi = (i + win + 1).min(owner.len());
        for j in lo..hi {
            if let Some(t) = owner[j] {
                *counts.entry(t).or_insert(0) += 1;
            }
        }
        if let Some((&best_id, &cnt)) = counts.iter().max_by_key(|(_, c)| **c) {
            smooth.push(if cnt >= 2 { Some(best_id) } else { owner[i] });
        } else {
            smooth.push(None);
        }
    }

    // ── Out of bounds (banda / fondo) ────────────────────────────────────────
    struct OutEv {
        frame: i32,
        frame_end: i32,
        kind: &'static str,
        x: f64,
        z: f64,
    }
    let mut out_events: Vec<OutEv> = Vec::new();
    let mut out_run: Vec<(i32, f64, f64, &'static str)> = Vec::new();
    let flush_out = |out_run: &mut Vec<(i32, f64, f64, &'static str)>, out_events: &mut Vec<OutEv>| {
        if out_run.len() >= 2 {
            let (f0, x0, z0, side) = out_run[0];
            out_events.push(OutEv { frame: f0, frame_end: out_run.last().unwrap().0, kind: if side == "banda" { "banda" } else { "fondo" }, x: x0, z: z0 });
        }
        out_run.clear();
    };
    for &(f, x, z) in &ball_court {
        let side = if x.abs() > COURT_HALF_WIDTH + OUT_MARGIN {
            Some("banda")
        } else if z < -OUT_MARGIN {
            Some("fondo")
        } else {
            None
        };
        if let Some(side) = side {
            if let Some(last) = out_run.last() {
                if last.3 != side {
                    flush_out(&mut out_run, &mut out_events);
                }
            }
            out_run.push((f, x, z, side));
        } else {
            let gap = out_run.last().map(|l| f - l.0).unwrap_or(0);
            if !out_run.is_empty() && gap > (0.6 * fps / stride as f64).round().max(3.0) as i32 {
                flush_out(&mut out_run, &mut out_events);
            } else if out_run.len() >= 2 {
                flush_out(&mut out_run, &mut out_events);
            }
        }
    }

    // ── Shots ────────────────────────────────────────────────────────────────
    let mut shot_frames: Vec<(i32, usize)> = params
        .shots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.release_frame.map(|f| (f, i)))
        .collect();
    shot_frames.sort_by_key(|x| x.0);
    let mut shot_end_frames: Vec<(i32, usize)> = params
        .shots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.release_frame.map(|_| (s.end_frame.unwrap_or(s.release_frame.unwrap_or(0)), i)))
        .collect();
    shot_end_frames.sort_by_key(|x| x.0);

    let shot_between = |f0: i32, f1: i32| -> Option<usize> {
        shot_frames.iter().find(|(sf, _)| *sf >= f0 - max_dt && *sf <= f1 + max_dt).map(|x| x.1)
    };
    let shot_ending_before = |f: i32, window: i32| -> Option<usize> {
        let mut best = None;
        for &(ef, idx) in &shot_end_frames {
            if ef >= f - window && ef <= f {
                best = Some(idx);
            }
        }
        best
    };

    // ── Possession segments ──────────────────────────────────────────────────
    let mut segments: Vec<Seg> = Vec::new();
    let mut cur: Option<Seg> = None;
    let gap_limit = (0.8 * fps / stride as f64).round().max(4.0) as i32;
    for (i, &(f, _x, _z)) in ball_court.iter().enumerate() {
        let t = smooth[i];
        let team = t.and_then(|ti| tracks[ti].team);
        match cur.as_mut() {
            None => {
                if let Some(ti) = t {
                    cur = Some(Seg { i0: i, i1: i, team, track_idx: ti, frames: vec![f] });
                }
            }
            Some(c) => {
                let same = (t.is_some() && t == Some(c.track_idx)) || (team.is_some() && team == c.team && t.is_none());
                let gap = f - *c.frames.last().unwrap();
                if same && gap <= gap_limit {
                    c.i1 = i;
                    c.frames.push(f);
                    if team.is_some() {
                        c.team = team;
                    }
                    if let Some(ti) = t {
                        c.track_idx = ti;
                    }
                } else {
                    segments.push(cur.take().unwrap());
                    cur = if let Some(ti) = t {
                        Some(Seg { i0: i, i1: i, team, track_idx: ti, frames: vec![f] })
                    } else {
                        None
                    };
                }
            }
        }
    }
    if let Some(c) = cur {
        segments.push(c);
    }

    // Merge same-team segments across passes and across shots; drop tiny ones.
    let mut merged: Vec<Seg> = Vec::new();
    let shot_bridge = (6.0 * fps / stride as f64).round() as i32;
    let pass_bridge = (1.5 * fps / stride as f64).round() as i32;
    let mut prev_single: Vec<Seg> = Vec::new();
    for seg in segments {
        if seg.i1 - seg.i0 < 1 {
            prev_single.push(seg);
            continue;
        }
        if let Some(prev) = merged.last_mut() {
            let gap_frames = ball_court[seg.i0].0 - ball_court[prev.i1].0;
            let same_team = prev.team.is_some() && prev.team == seg.team;
            if same_team {
                let across_shot = shot_between(ball_court[prev.i1].0, ball_court[seg.i0].0).is_some() && gap_frames <= shot_bridge;
                // A pass or hand-off inside the same possession: one attack.
                if across_shot || gap_frames <= pass_bridge {
                    prev.i1 = seg.i1;
                    prev.frames.extend(seg.frames);
                    continue;
                }
            }
        }
        merged.push(seg);
    }
    let _ = prev_single;

    let mut actions: Vec<Value> = Vec::new();
    #[allow(clippy::too_many_arguments)]
    fn add_action(
        actions: &mut Vec<Value>,
        fps: f64,
        q_seconds: f64,
        quarters: i64,
        frame: i32,
        frame_end: i32,
        kind: &str,
        team: &str,
        detail: &str,
        confidence: f64,
        extra: Vec<(&str, Value)>,
    ) {
        let t = (frame as f64 / fps).max(0.0);
        let t_end = (frame_end as f64 / fps).max(t);
        let (q, clock) = quarter_clock(t, q_seconds, quarters);
        let mut obj = serde_json::Map::new();
        obj.insert("id".into(), json!(""));
        obj.insert("type".into(), json!("action"));
        obj.insert("kind".into(), json!(kind));
        obj.insert("t".into(), json!(crate::geom::round_to(t, 2)));
        obj.insert("tEnd".into(), json!(crate::geom::round_to(t_end, 2)));
        obj.insert("q".into(), json!(q));
        obj.insert("clock".into(), json!(crate::geom::round_to(clock, 1)));
        obj.insert("team".into(), json!(team));
        obj.insert("player".into(), json!(format!("{team}-unassigned")));
        obj.insert("detail".into(), json!(detail));
        obj.insert("confidence".into(), json!(crate::geom::round_to(clamp(confidence, 0.0, 1.0), 2)));
        obj.insert("scoreAfter".into(), json!({"home": 0, "away": 0}));
        for (k, v) in extra {
            obj.insert(k.to_string(), v);
        }
        actions.push(Value::Object(obj));
    }

    // ── Possession / attack events ───────────────────────────────────────────
    for seg in &merged {
        let f0 = ball_court[seg.i0].0;
        let f1 = ball_court[seg.i1].0;
        let dur = (f1 - f0) as f64 / fps;
        let team = seg.team.unwrap_or_else(|| team_at(f0 as f64 / fps, params.attacking, params.switch_half, params.duration));
        let x0 = ball_court[seg.i0].1;
        let z0 = ball_court[seg.i0].2;
        let sh = shot_between(f0, f1);
        let out_after = out_events.iter().rev().find(|oe| oe.frame >= f1 - max_dt && oe.frame <= f1 + (2.0 * fps / stride as f64).round() as i32);
        let (outcome, end_frame): (&str, i32) = if let Some(si) = sh {
            ("tiro", params.shots[si].end_frame.unwrap_or(f1))
        } else if let Some(oe) = out_after {
            ("saque", oe.frame)
        } else {
            (if dur >= 1.0 { "perdida" } else { "fin" }, f1)
        };
        let detail = match outcome {
            "tiro" => {
                if dur <= 8.0 && (z0 > _ATTACK_Z - 1.0 || x0.abs() > 4.0) {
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
        let conf = 0.55 + if sh.is_some() { 0.2 } else { 0.0 } + if tracks[seg.track_idx].team.is_some() { 0.1 } else { 0.0 };
        let (u, v) = court_uv(x0, z0);
        add_action(
            &mut actions,
            fps,
            params.q_seconds,
            params.quarters,
            f0,
            end_frame,
            "ataque",
            team,
            detail,
            conf,
            vec![("outcome", json!(outcome)), ("courtX", json!(crate::geom::round_to(x0, 2))), ("courtZ", json!(crate::geom::round_to(z0, 2))), ("u", json!(u)), ("v", json!(v))],
        );
    }

    // ── Inbounds (banda / fondo) ─────────────────────────────────────────────
    for oe in &out_events {
        let next_team = merged
            .iter()
            .find(|seg| ball_court[seg.i0].0 >= oe.frame_end - max_dt)
            .and_then(|seg| seg.team)
            .unwrap_or_else(|| team_at(oe.frame as f64 / fps, params.attacking, params.switch_half, params.duration));
        let label = if oe.kind == "banda" { "Saque de banda" } else { "Saque de fondo" };
        add_action(
            &mut actions,
            fps,
            params.q_seconds,
            params.quarters,
            oe.frame,
            oe.frame_end,
            oe.kind,
            next_team,
            label,
            0.6,
            vec![("courtX", json!(crate::geom::round_to(oe.x, 2))), ("courtZ", json!(crate::geom::round_to(oe.z, 2)))],
        );
    }

    // Saque de fondo after a made basket.
    for &(sf, si) in &shot_frames {
        let sh = &params.shots[si];
        if sh.outcome.as_deref() != Some("made") {
            continue;
        }
        let ef = sh.end_frame.unwrap_or(sf);
        for seg in &merged {
            let f0 = ball_court[seg.i0].0;
            let f1 = ball_court[seg.i1].0;
            if f1 < ef {
                continue;
            }
            if f0 > ef + (7.0 * fps / stride as f64).round() as i32 {
                break;
            }
            let x0 = ball_court[seg.i0].1;
            let z0 = ball_court[seg.i0].2;
            if z0 < 2.5 && x0.abs() < 8.0 {
                let team = seg.team.unwrap_or_else(|| other(sh.team.as_deref().unwrap_or(params.attacking)));
                add_action(
                    &mut actions,
                    fps,
                    params.q_seconds,
                    params.quarters,
                    f0.max(ef),
                    f1,
                    "fondo",
                    team,
                    "Saque de fondo tras canasta",
                    0.55,
                    vec![("courtX", json!(crate::geom::round_to(x0, 2))), ("courtZ", json!(crate::geom::round_to(z0, 2)))],
                );
            }
            break;
        }
    }

    // ── Rebounds after missed shots ──────────────────────────────────────────
    for &(sf, si) in &shot_frames {
        let sh = &params.shots[si];
        if sh.outcome.as_deref() != Some("miss") {
            continue;
        }
        let ef = sh.end_frame.unwrap_or(sf);
        for seg in &merged {
            let f0 = ball_court[seg.i0].0;
            let f1 = ball_court[seg.i1].0;
            if f1 < ef {
                continue;
            }
            if f0 > ef + (5.0 * fps / stride as f64).round() as i32 {
                break;
            }
            let Some(reb_team) = seg.team else { break };
            let off = sh.team.as_deref() == Some(reb_team);
            add_action(
                &mut actions,
                fps,
                params.q_seconds,
                params.quarters,
                f0.max(ef),
                f1,
                "rebote",
                reb_team,
                if off { "Rebote ofensivo" } else { "Rebote defensivo" },
                0.5,
                vec![("courtX", json!(crate::geom::round_to(ball_court[seg.i0].1, 2))), ("courtZ", json!(crate::geom::round_to(ball_court[seg.i0].2, 2)))],
            );
            break;
        }
    }

    // ── Turnovers ────────────────────────────────────────────────────────────
    for k in 1..merged.len() {
        let prev = &merged[k - 1];
        let seg = &merged[k];
        let f_prev_end = ball_court[prev.i1].0;
        let f_start = ball_court[seg.i0].0;
        if f_start - f_prev_end > (3.0 * fps / stride as f64).round() as i32 {
            continue;
        }
        if shot_between(f_prev_end, f_start).is_some() {
            continue;
        }
        if shot_ending_before(f_prev_end, (2.5 * fps / stride as f64).round() as i32).is_some() {
            continue;
        }
        if out_events.iter().any(|oe| oe.frame >= f_prev_end - max_dt && oe.frame <= f_start + max_dt) {
            continue;
        }
        if let (Some(pt), Some(st)) = (prev.team, seg.team) {
            if pt != st {
                add_action(
                    &mut actions,
                    fps,
                    params.q_seconds,
                    params.quarters,
                    f_prev_end,
                    f_start,
                    "perdida",
                    pt,
                    "Pérdida de balón",
                    0.45,
                    vec![("courtX", json!(crate::geom::round_to(ball_court[prev.i1].1, 2))), ("courtZ", json!(crate::geom::round_to(ball_court[prev.i1].2, 2)))],
                );
            }
        }
    }

    // ── Screens (bloqueo directo / indirecto) and cuts ───────────────────────
    let screen_win = ((0.4 * fps / stride as f64).round() as i32).max(2);
    let one_sec = (1.0 * fps / stride as f64).round() as i32;
    let later_12 = (1.2 * fps / stride as f64).round() as i32;
    let later_06 = (0.6 * fps / stride as f64).round() as i32;
    for seg in &merged {
        let (i0, i1) = (seg.i0, seg.i1);
        if i1 - i0 < 3 {
            continue;
        }
        let handler = seg.track_idx;
        let Some(team) = seg.team else { continue };
        let (mut direct_done, mut indirect_done, mut cut_done) = (false, false, false);
        for i in i0..=i1 {
            let (f, bx, bz) = ball_court[i];
            let (hx, hz) = tracks[handler].pos_at(f, max_dt).unwrap_or((bx, bz));
            let hspeed = tracks[handler].speed_at(f, fps, screen_win).unwrap_or(0.0);
            let players_here: Vec<(usize, f64, f64)> = track_by_frame.get(&f).cloned().unwrap_or_default();
            for &(ti, px, pz) in &players_here {
                if ti == handler || tracks[ti].team != Some(team) {
                    continue;
                }
                let d = ((px - hx).powi(2) + (pz - hz).powi(2)).sqrt();
                if d > 1.8 {
                    continue;
                }
                let Some(sp) = tracks[ti].speed_at(f, fps, screen_win) else { continue };
                if !direct_done && sp < 1.0 && hspeed > 1.2 && d < 1.5 {
                    // the handler must then move towards the hoop past the screen
                    if let Some(later) = tracks[handler].pos_at(f + later_12, max_dt) {
                        if later.1 < hz - 0.4 {
                            add_action(
                                &mut actions,
                                fps,
                                params.q_seconds,
                                params.quarters,
                                f,
                                f + one_sec,
                                "bloqueo_directo",
                                team,
                                "Bloqueo directo (pantalla al balón)",
                                0.5,
                                vec![("courtX", json!(crate::geom::round_to(px, 2))), ("courtZ", json!(crate::geom::round_to(pz, 2))), ("screenPlayer", json!(tracks[ti].id))],
                            );
                            direct_done = true;
                            break;
                        }
                    }
                }
                if !indirect_done && !direct_done && sp < 0.8 && d > 1.5 {
                    // stationary player next to a moving teammate (not the handler)
                    let mut hit = None;
                    for &(t2, qx, qz) in &players_here {
                        if t2 == handler || t2 == ti || tracks[t2].team != Some(team) {
                            continue;
                        }
                        let d2 = ((qx - px).powi(2) + (qz - pz).powi(2)).sqrt();
                        if d2 < 1.5 {
                            let sp2 = tracks[t2].speed_at(f, fps, screen_win).unwrap_or(0.0);
                            if sp2 > 1.5 {
                                hit = Some((t2, qx, qz));
                                break;
                            }
                        }
                    }
                    if hit.is_some() {
                        add_action(
                            &mut actions,
                            fps,
                            params.q_seconds,
                            params.quarters,
                            f,
                            f + one_sec,
                            "bloqueo_indirecto",
                            team,
                            "Bloqueo indirecto (pantalla sin balón)",
                            0.4,
                            vec![("courtX", json!(crate::geom::round_to(px, 2))), ("courtZ", json!(crate::geom::round_to(pz, 2)))],
                        );
                        indirect_done = true;
                        break;
                    }
                }
            }
            if !cut_done && team == team_at(f as f64 / fps, params.attacking, params.switch_half, params.duration) {
                for &(ti, px, pz) in &players_here {
                    if ti == handler || tracks[ti].team != Some(team) {
                        continue;
                    }
                    let Some(sp) = tracks[ti].speed_at(f, fps, screen_win) else { continue };
                    if sp < 4.5 {
                        continue;
                    }
                    if let Some(later) = tracks[ti].pos_at(f + later_06, max_dt) {
                        if later.1 < pz - 1.0 && pz < 10.0 {
                            add_action(
                                &mut actions,
                                fps,
                                params.q_seconds,
                                params.quarters,
                                f,
                                f + (0.8 * fps / stride as f64).round() as i32,
                                "corte",
                                team,
                                "Corte hacia el aro",
                                0.4,
                                vec![("courtX", json!(crate::geom::round_to(px, 2))), ("courtZ", json!(crate::geom::round_to(pz, 2)))],
                            );
                            cut_done = true;
                            break;
                        }
                    }
                }
            }
        }
    }

    // ── On-ball defence: an opponent stays close to the ball handler ─────────
    let defend_win = ((0.5 * fps / stride as f64).round() as i32).max(2);
    for seg in &merged {
        let (i0, i1) = (seg.i0, seg.i1);
        if i1 - i0 < 3 {
            continue;
        }
        let handler = seg.track_idx;
        let Some(team) = seg.team else { continue };
        let def_team = other(team);
        let mut run_def: Option<usize> = None;
        let mut run_start: Option<i32> = None;
        let mut run_pos: Option<(f64, f64)> = None;
        let mut last_f = 0i32;
        for i in i0..=i1 {
            let (f, bx, bz) = ball_court[i];
            last_f = f;
            let (hx, hz) = tracks[handler].pos_at(f, max_dt).unwrap_or((bx, bz));
            let mut best: Option<(usize, f64, f64, f64)> = None;
            if let Some(list) = track_by_frame.get(&f) {
                for &(ti, px, pz) in list {
                    if ti == handler || tracks[ti].team.is_none() || tracks[ti].team == Some(team) {
                        continue;
                    }
                    let d = ((px - hx).powi(2) + (pz - hz).powi(2)).sqrt();
                    if d < 1.8 && (best.is_none() || d < best.unwrap().3) {
                        best = Some((ti, px, pz, d));
                    }
                }
            }
            match best {
                None => {
                    run_def = None;
                    run_start = None;
                }
                Some((ti, px, pz, _)) => {
                    if run_def != Some(ti) {
                        run_def = Some(ti);
                        run_start = Some(f);
                        run_pos = Some((px, pz));
                    } else if let Some(start) = run_start {
                        if f - start >= defend_win * stride as i32 {
                            let (rx, rz) = run_pos.unwrap_or((px, pz));
                            add_action(
                                &mut actions,
                                fps,
                                params.q_seconds,
                                params.quarters,
                                start,
                                f,
                                "defensa",
                                def_team,
                                "Defensa al balón",
                                0.45,
                                vec![
                                    ("courtX", json!(crate::geom::round_to(rx, 2))),
                                    ("courtZ", json!(crate::geom::round_to(rz, 2))),
                                    ("defender", json!(tracks[ti].id)),
                                    ("against", json!(formation_team(team))),
                                ],
                            );
                            break;
                        }
                    }
                }
            }
        }
        let _ = last_f;
    }

    // ── Passes: fast ball movement between two different owners ──────────────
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
        let (Some(a), Some(b)) = (smooth[k - 1], smooth[k]) else { continue };
        if a == b {
            continue;
        }
        if shot_between(pf - max_dt, f + max_dt).is_some() {
            continue;
        }
        if out_events.iter().any(|oe| oe.frame >= pf - max_dt && oe.frame <= f + max_dt) {
            continue;
        }
        let team = tracks[a].team.unwrap_or_else(|| team_at(pf as f64 / fps, params.attacking, params.switch_half, params.duration));
        add_action(
            &mut actions,
            fps,
            params.q_seconds,
            params.quarters,
            pf,
            f,
            "pase",
            team,
            "Pase",
            0.4,
            vec![("courtX", json!(crate::geom::round_to(px, 2))), ("courtZ", json!(crate::geom::round_to(pz, 2))), ("toPlayer", json!(tracks[b].id))],
        );
    }

    actions.sort_by(|a, b| {
        let ta = a["t"].as_f64().unwrap_or(0.0);
        let tb = b["t"].as_f64().unwrap_or(0.0);
        ta.partial_cmp(&tb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a["kind"].as_str().unwrap_or("").cmp(b["kind"].as_str().unwrap_or("")))
    });
    actions
}

fn formation_team(team: &str) -> &'static str {
    if team == "away" { "away" } else { "home" }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FlatCam;
    impl CourtMap for FlatCam {
        fn court_at(&mut self, px: f64, py: f64, _height: f64) -> (f64, f64) {
            (px, py)
        }
    }

    fn scenario() -> (Vec<(i32, f64, f64)>, Vec<(i32, Vec<PersonObs>)>, Vec<ShotRef>) {
        let fps = 25.0f64;
        let n = (7.5 * fps) as i32;
        let mut ball = Vec::new();
        let mut persons = Vec::new();
        for f in 0..n {
            let t = f as f64 / fps;
            let mut obs: Vec<PersonObs> = Vec::new();
            let push = |obs: &mut Vec<PersonObs>, x: f64, z: f64, hue: f64| {
                obs.push(PersonObs { x, z, hue: Some(hue), conf: 0.9 });
            };
            let (bx, bz);
            if t < 2.0 {
                let ax = 0.0;
                let az = 9.0 - 2.0 * t;
                push(&mut obs, ax, az, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 0.2, 5.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
                bx = ax;
                bz = az;
            } else if t < 2.6 {
                let u = (t - 2.0) / 0.6;
                bx = if u < 0.5 { 0.0 } else { (u - 0.5) * 2.0 };
                bz = if u < 0.5 { 5.0 - 3.4 * (std::f64::consts::PI * u).sin() } else { 1.6 + (u - 0.5) * 4.8 };
                push(&mut obs, 0.0, 5.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 1.0, 4.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
            } else if t < 4.0 {
                push(&mut obs, 0.0, 5.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 1.0, 4.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
                bx = 1.0;
                bz = 4.0;
            } else if t < 4.6 {
                push(&mut obs, 0.0, 5.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 7.0, 6.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
                bx = 8.2;
                bz = 6.0;
            } else if t < 5.6 {
                push(&mut obs, 0.0, 5.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 7.0, 6.0, 110.0);
                push(&mut obs, 2.0, 5.0, 110.0);
                bx = 2.0;
                bz = 5.0;
            } else if t < 6.1 {
                push(&mut obs, 0.0, 5.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 2.0, 5.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
                bx = 0.0;
                bz = -0.6;
            } else {
                push(&mut obs, 0.0, 6.0, 10.0);
                push(&mut obs, 0.8, 7.0, 10.0);
                push(&mut obs, 2.0, 5.0, 110.0);
                push(&mut obs, -3.0, 4.0, 110.0);
                bx = 0.0;
                bz = 6.0;
            }
            ball.push((f, bx, bz));
            persons.push((f, obs));
        }
        let shots = vec![ShotRef {
            release_frame: Some(50),
            end_frame: Some(57),
            team: Some("home".into()),
            outcome: Some("miss".into()),
            court_x: 0.0,
            court_z: 5.0,
        }];
        (ball, persons, shots)
    }

    fn run() -> Vec<Value> {
        let (ball, persons, shots) = scenario();
        let params = Params {
            ball_track: &ball,
            person_obs: &persons,
            shots: &shots,
            fps: 25.0,
            stride: 1,
            q_seconds: 600.0,
            quarters: 4,
            attacking: "home",
            switch_half: false,
            duration: 600.0,
        };
        detect_actions(&params, &mut FlatCam)
    }

    fn kind<'a>(a: &'a [Value], k: &str) -> Vec<&'a Value> {
        a.iter().filter(|v| v["kind"] == k).collect()
    }

    #[test]
    fn detects_attack_pick_and_roll_and_defence() {
        let actions = run();
        let atk = kind(&actions, "ataque");
        assert!(!atk.is_empty());
        assert!(atk.iter().all(|a| a["type"] == "action"));
        assert!(atk.iter().any(|a| a["team"] == "home"));
        assert!(atk.iter().any(|a| a["team"] == "away"));
        let blk = kind(&actions, "bloqueo_directo");
        assert!(!blk.is_empty(), "bloqueo directo no detectado");
        assert_eq!(blk[0]["team"], "home");
        let t = blk[0]["t"].as_f64().unwrap();
        assert!((0.3..=1.6).contains(&t), "t={t}");
        // possession grouped: passes do not multiply ataque events
        let home_attacks: Vec<_> = atk.iter().filter(|a| a["team"] == "home").collect();
        assert!(home_attacks.len() <= 2, "ataques fragmentados: {}", home_attacks.len());
        let def = kind(&actions, "defensa");
        assert!(!def.is_empty(), "defensa no detectada");
        assert_eq!(def[0]["team"], "away");
    }

    #[test]
    fn detects_inbounds_and_rebound() {
        let actions = run();
        let bandas = kind(&actions, "banda");
        let fondos = kind(&actions, "fondo");
        assert!(!bandas.is_empty());
        assert!(!fondos.is_empty());
        let bt = bandas[0]["t"].as_f64().unwrap();
        assert!((4.0..=4.7).contains(&bt), "banda t={bt}");
        assert!(fondos.iter().any(|f| {
            let t = f["t"].as_f64().unwrap();
            (5.5..=6.2).contains(&t)
        }));
        assert!(bandas.iter().all(|b| b["detail"] == "Saque de banda"));
        let reb = kind(&actions, "rebote");
        assert!(!reb.is_empty());
        assert_eq!(reb[0]["team"], "away");
        assert!(reb[0]["detail"].as_str().unwrap().contains("defensivo"));
        let rt = reb[0]["t"].as_f64().unwrap();
        assert!((2.2..=3.2).contains(&rt), "rebote t={rt}");
    }

    #[test]
    fn events_are_sorted_and_well_formed() {
        let actions = run();
        for i in 1..actions.len() {
            let a = (actions[i - 1]["t"].as_f64().unwrap(), actions[i - 1]["kind"].as_str().unwrap());
            let b = (actions[i]["t"].as_f64().unwrap(), actions[i]["kind"].as_str().unwrap());
            assert!(a <= b, "unsorted {a:?} > {b:?}");
        }
        for a in &actions {
            assert_eq!(a["type"], "action");
            let team = a["team"].as_str().unwrap();
            assert!(team == "home" || team == "away");
            assert_eq!(a["player"], format!("{team}-unassigned"));
            let c = a["confidence"].as_f64().unwrap();
            assert!((0.0..=1.0).contains(&c));
            assert!(a["tEnd"].as_f64().unwrap() >= a["t"].as_f64().unwrap());
            assert!(a["q"].as_i64().unwrap() >= 1);
            assert!(a.get("scoreAfter").is_some());
        }
    }

    #[test]
    fn no_actions_without_ball() {
        let shots: Vec<ShotRef> = Vec::new();
        let params = Params {
            ball_track: &[],
            person_obs: &[],
            shots: &shots,
            fps: 25.0,
            stride: 1,
            q_seconds: 600.0,
            quarters: 4,
            attacking: "home",
            switch_half: false,
            duration: 600.0,
        };
        assert!(detect_actions(&params, &mut FlatCam).is_empty());
    }

    #[test]
    fn actions_work_without_player_colours() {
        // No hues at all: teams come from the shot anchor + tracking heuristics.
        let (ball, persons, shots) = scenario();
        let persons_no_hue: Vec<(i32, Vec<PersonObs>)> = persons
            .into_iter()
            .map(|(f, obs)| (f, obs.into_iter().map(|o| PersonObs { hue: None, ..o }).collect()))
            .collect();
        let params = Params {
            ball_track: &ball,
            person_obs: &persons_no_hue,
            shots: &shots,
            fps: 25.0,
            stride: 1,
            q_seconds: 600.0,
            quarters: 4,
            attacking: "home",
            switch_half: false,
            duration: 600.0,
        };
        let actions = detect_actions(&params, &mut FlatCam);
        let atk = kind(&actions, "ataque");
        assert!(!atk.is_empty(), "ataque sin colores");
        assert!(atk.iter().any(|a| a["team"] == "home"));
    }
}
