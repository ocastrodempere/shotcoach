use super::ball::BallCandidate;
use super::guidance::RimEllipse;
use super::session::ShotOutcome;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackPoint {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub area: Option<f64>,
}

impl TrackPoint {
    pub fn new(t: f64, x: f64, y: f64) -> Self {
        TrackPoint {
            t,
            x,
            y,
            area: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TrackerStep {
    pub point: Option<TrackPoint>,
    pub finished: Option<Vec<TrackPoint>>,
}

#[derive(Clone, Debug)]
pub struct BallTrackerOptions {
    pub gap_ms: f64,
    pub base_gate: f64,
    pub max_gate: f64,
    pub max_points: usize,
}

impl Default for BallTrackerOptions {
    fn default() -> Self {
        BallTrackerOptions {
            gap_ms: 220.0,
            base_gate: 0.035,
            max_gate: 0.2,
            max_points: 160,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BallTracker {
    gap_ms: f64,
    base_gate: f64,
    max_gate: f64,
    max_points: usize,
    track: Vec<TrackPoint>,
    vx: f64,
    vy: f64,
}

impl Default for BallTracker {
    fn default() -> Self {
        Self::new(BallTrackerOptions::default())
    }
}

impl BallTracker {
    pub fn new(options: BallTrackerOptions) -> Self {
        BallTracker {
            gap_ms: options.gap_ms,
            base_gate: options.base_gate,
            max_gate: options.max_gate,
            max_points: options.max_points,
            track: Vec::new(),
            vx: 0.0,
            vy: 0.0,
        }
    }

    pub fn update(&mut self, candidates: &[BallCandidate], t_ms: f64) -> TrackerStep {
        let mut finished: Option<Vec<TrackPoint>> = None;
        if let Some(last) = self.track.last() {
            if t_ms - last.t > self.gap_ms {
                finished = Some(std::mem::take(&mut self.track));
                self.vx = 0.0;
                self.vy = 0.0;
            }
        }

        if self.track.is_empty() {
            if candidates.is_empty() {
                return TrackerStep {
                    point: None,
                    finished,
                };
            }
            let mut best = &candidates[0];
            for candidate in candidates {
                if candidate.area > best.area {
                    best = candidate;
                }
            }
            let point = TrackPoint::new(t_ms, best.x, best.y);
            self.track.push(point);
            return TrackerStep {
                point: Some(point),
                finished,
            };
        }

        let prev = *self.track.last().unwrap();
        let dt = 1.0f64.max(t_ms - prev.t);
        let predicted_x = prev.x + self.vx * dt;
        let predicted_y = prev.y + self.vy * dt;
        let speed = (self.vx * self.vx + self.vy * self.vy).sqrt();
        let gate = if self.track.len() < 2 {
            self.max_gate.min(self.base_gate * 3.0)
        } else {
            self.max_gate.min(self.base_gate + speed * dt * 1.5)
        };
        let mut chosen: Option<&BallCandidate> = None;
        let mut best_distance = gate;
        for candidate in candidates {
            let distance = ((candidate.x - predicted_x).powi(2)
                + (candidate.y - predicted_y).powi(2))
            .sqrt();
            if distance <= best_distance {
                best_distance = distance;
                chosen = Some(candidate);
            }
        }
        let Some(chosen) = chosen else {
            return TrackerStep {
                point: None,
                finished,
            };
        };

        let point = TrackPoint::new(t_ms, chosen.x, chosen.y);
        let inst_vx = (point.x - prev.x) / dt;
        let inst_vy = (point.y - prev.y) / dt;
        if self.track.len() >= 2 {
            self.vx = self.vx * 0.5 + inst_vx * 0.5;
            self.vy = self.vy * 0.5 + inst_vy * 0.5;
        } else {
            self.vx = inst_vx;
            self.vy = inst_vy;
        }
        self.track.push(point);
        if self.track.len() > self.max_points {
            let excess = self.track.len() - self.max_points;
            self.track.drain(0..excess);
        }
        TrackerStep {
            point: Some(point),
            finished,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShotAnalysisOptions {
    pub min_points: usize,
    pub min_rise: f64,
    pub make_radius: f64,
    pub near_rim_factor: f64,
    pub below_rim_factor: f64,
    pub track_ended: bool,
    pub frame_aspect: Option<f64>,
}

impl Default for ShotAnalysisOptions {
    fn default() -> Self {
        ShotAnalysisOptions {
            min_points: 6,
            min_rise: 0.035,
            make_radius: 0.85,
            near_rim_factor: 3.2,
            below_rim_factor: 2.5,
            track_ended: true,
            frame_aspect: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectedShot {
    pub outcome: ShotOutcome,
    pub t_ms: f64,
    pub rim_distance: f64,
    pub row_offset: f64,
    pub release_x: f64,
    pub release_y: f64,
    pub apex_x: f64,
    pub apex_y: f64,
}

pub fn ellipse_distance(x: f64, y: f64, rim: &RimEllipse) -> f64 {
    (((x - rim.cx) / rim.rx).powi(2) + ((y - rim.cy) / rim.ry).powi(2)).sqrt()
}

const RISE_WINDOW_MS: f64 = 1300.0;
const RISE_SLOPE_EPS: f64 = 0.003;
const MIN_PROMINENCE: f64 = 0.05;
const MIN_RISE_TIME_MS: f64 = 180.0;
const MAX_DESCENT_MS: f64 = 1900.0;
const LOST_IN_NET_MARGIN_RY: f64 = 1.5;
const LOST_IN_NET_DELAY_MS: f64 = 120.0;

fn smooth_y(ys: &[f64], window: usize) -> Vec<f64> {
    let n = ys.len();
    let half = window >> 1;
    let mut out = vec![0.0; n];
    for i in 0..n {
        let from = i.saturating_sub(half);
        let to = (i + half + 1).min(n);
        let mut sum = 0.0;
        for j in from..to {
            sum += ys[j];
        }
        out[i] = sum / (to - from) as f64;
    }
    out
}

pub fn analyse_track(
    raw_points: &[TrackPoint],
    rim: Option<&RimEllipse>,
    options: &ShotAnalysisOptions,
) -> Option<DetectedShot> {
    let rim = rim?;
    if rim.rx <= 0.0 || rim.ry <= 0.0 {
        return None;
    }
    let min_points = options.min_points;
    let min_rise = options.min_rise;
    let make_radius = options.make_radius;
    let near_rim_factor = options.near_rim_factor;
    let below_rim_factor = options.below_rim_factor;
    let track_ended = options.track_ended;
    let n = raw_points.len();
    if n < min_points {
        return None;
    }

    let ts: Vec<f64> = raw_points.iter().map(|p| p.t).collect();
    let xs: Vec<f64> = raw_points.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = raw_points.iter().map(|p| p.y).collect();
    let mut diffs: Vec<f64> = Vec::new();
    for k in 1..n {
        if ts[k] > ts[k - 1] {
            diffs.push(ts[k] - ts[k - 1]);
        }
    }
    diffs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_dt = if diffs.is_empty() {
        33.0
    } else {
        diffs[diffs.len() / 2]
    };
    let smooth_window = if median_dt <= 45.0 {
        5
    } else if median_dt <= 110.0 {
        3
    } else {
        1
    };
    let sy = if smooth_window > 1 {
        smooth_y(&ys, smooth_window)
    } else {
        ys.clone()
    };
    let below_y = rim.cy + below_rim_factor * rim.ry;

    for i in 2..n {
        if sy[i] > rim.cy + 4.0 * rim.ry {
            continue;
        }

        let mut from = i;
        while from > 0 && ts[i] - ts[from - 1] <= 300.0 {
            from -= 1;
        }
        let mut to = i + 1;
        while to < n && ts[to] - ts[i] <= 300.0 {
            to += 1;
        }
        let mut local_min = sy[i];
        for k in from..to {
            if sy[k] < local_min {
                local_min = sy[k];
            }
        }
        if sy[i] > local_min + 1e-12 {
            continue;
        }

        let mut prominence = f64::NEG_INFINITY;
        let mut k = i as isize;
        while k >= 0 && ts[i] - ts[k as usize] <= RISE_WINDOW_MS {
            if ys[k as usize] > prominence {
                prominence = ys[k as usize];
            }
            k -= 1;
        }
        if prominence - ys[i] < MIN_PROMINENCE {
            continue;
        }

        let mut j = i;
        while j > 0 && ts[i] - ts[j - 1] <= RISE_WINDOW_MS && sy[j - 1] >= sy[j] - RISE_SLOPE_EPS {
            j -= 1;
        }
        if ts[i] - ts[j] < MIN_RISE_TIME_MS {
            continue;
        }
        if ys[j] - ys[i] < min_rise {
            continue;
        }

        let frame_aspect = match options.frame_aspect {
            Some(a) if a > 0.0 => a,
            _ => 16.0 / 9.0,
        };
        let exit_y = rim.cy + 1.78 * rim.rx * frame_aspect;
        let mut min_d = f64::INFINITY;
        let mut below: Option<usize> = None;
        let mut exit_idx: Option<usize> = None;
        let mut last = i;
        while last < n && ts[last] - ts[i] <= MAX_DESCENT_MS {
            let d = ellipse_distance(xs[last], ys[last], rim);
            if ys[last] < below_y && d < min_d {
                min_d = d;
            }
            if below.is_none() && ys[last] > below_y {
                below = Some(last);
            }
            if below.is_some() && ys[last] >= exit_y {
                exit_idx = Some(last);
                break;
            }
            last += 1;
        }
        if below.is_none() {
            last = last.min(n - 1);
        }

        let mut row_offset: Option<f64> = None;
        let scan_end = below.unwrap_or(last);
        let mut k = i + 1;
        while k <= scan_end {
            if ys[k - 1] < rim.cy && ys[k] >= rim.cy && ys[k] != ys[k - 1] {
                let frac = (rim.cy - ys[k - 1]) / (ys[k] - ys[k - 1]);
                let x_row = xs[k - 1] + frac * (xs[k] - xs[k - 1]);
                let ro = (x_row - rim.cx) / rim.rx;
                row_offset = Some(ro);
                if ro.abs() < min_d {
                    min_d = ro.abs();
                }
                break;
            }
            k += 1;
        }

        let finish = |outcome: ShotOutcome, t_ms: f64, dx: f64, rim_distance: f64| DetectedShot {
            outcome,
            t_ms: t_ms.round(),
            rim_distance,
            row_offset: match row_offset {
                Some(ro) if ro.is_finite() => ro,
                _ => dx,
            },
            release_x: xs[j],
            release_y: ys[j],
            apex_x: xs[i],
            apex_y: ys[i],
        };

        if let Some(below) = below {
            if min_d > near_rim_factor {
                continue;
            }
            let dx = (xs[below] - rim.cx) / rim.rx;
            if let Some(_exit_idx) = exit_idx {
                let mut reversal_rx = 0.0;
                let dir = (rim.cx - xs[j]).signum();
                if dir != 0.0 {
                    if let Some(ro) = row_offset {
                        if ro.is_finite() {
                            let cross_x = rim.cx + ro * rim.rx;
                            let mut extreme = cross_x;
                            for k in j..=below {
                                if ys[k] < rim.cy - 4.0 * rim.ry || ys[k] > below_y {
                                    continue;
                                }
                                extreme = if dir > 0.0 {
                                    extreme.max(xs[k])
                                } else {
                                    extreme.min(xs[k])
                                };
                            }
                            reversal_rx = if dir > 0.0 {
                                (extreme - cross_x) / rim.rx
                            } else {
                                (cross_x - extreme) / rim.rx
                            };
                        }
                    }
                }
                let made = dx.abs() <= make_radius && reversal_rx < 0.8;
                return Some(finish(
                    if made {
                        ShotOutcome::Made
                    } else {
                        ShotOutcome::Miss
                    },
                    ts[below],
                    dx,
                    min_d,
                ));
            }
            if !track_ended && ts[n - 1] - ts[below] <= 600.0 {
                return None;
            }
            return Some(finish(
                if dx.abs() <= make_radius {
                    ShotOutcome::Made
                } else {
                    ShotOutcome::Miss
                },
                ts[below],
                dx,
                min_d,
            ));
        }

        if !track_ended {
            if ts[n - 1] - ts[i] <= MAX_DESCENT_MS {
                return None;
            }
            continue;
        }

        if ts[n - 1] - ts[i] > MAX_DESCENT_MS {
            continue;
        }
        if min_d > near_rim_factor {
            continue;
        }
        let dx_last = (xs[n - 1] - rim.cx) / rim.rx;
        if dx_last.abs() <= make_radius && ys[n - 1] >= rim.cy - LOST_IN_NET_MARGIN_RY * rim.ry {
            return Some(finish(
                ShotOutcome::Made,
                ts[n - 1] + LOST_IN_NET_DELAY_MS,
                dx_last,
                min_d,
            ));
        }
    }
    None
}

pub type TrackUpdateCallback = Box<dyn FnMut(u64, &[TrackPoint], f64)>;

pub struct LiveShotTrackerOptions {
    pub analysis: ShotAnalysisOptions,
    pub gap_ms: f64,
    pub cooldown_ms: f64,
    pub base_gate: f64,
    pub max_gate: f64,
    pub window_ms: f64,
    pub max_tracks: usize,
    pub on_track_update: Option<TrackUpdateCallback>,
    pub stitch: bool,
}

impl Default for LiveShotTrackerOptions {
    fn default() -> Self {
        LiveShotTrackerOptions {
            analysis: ShotAnalysisOptions::default(),
            gap_ms: 150.0,
            cooldown_ms: 1200.0,
            base_gate: 0.045,
            max_gate: 0.12,
            window_ms: 6000.0,
            max_tracks: 6,
            on_track_update: None,
            stitch: false,
        }
    }
}

#[derive(Clone, Debug)]
struct ActiveTrack {
    id: u64,
    born_ms: f64,
    pts: Vec<TrackPoint>,
    vx: f64,
    vy: f64,
    ax: f64,
    ay: f64,
    last_t: f64,
    search_from: usize,
    dirty: bool,
    emitted: bool,
}

const STITCH_WINDOW_MS: f64 = 1200.0;
const MAX_ACCEL: f64 = 1.5e-5;

pub struct LiveShotTracker {
    rim: RimEllipse,
    analysis: ShotAnalysisOptions,
    gap_ms: f64,
    cooldown_ms: f64,
    base_gate: f64,
    max_gate: f64,
    window_ms: f64,
    max_tracks: usize,
    on_track_update: Option<TrackUpdateCallback>,
    stitch: bool,
    tracks: Vec<ActiveTrack>,
    ended_tracks: Vec<ActiveTrack>,
    next_track_id: u64,
    last_emit_ms: f64,
    last_emit_track_id: i64,
    last_emit_release: (f64, f64),
    last_emit_apex: (f64, f64),
    pending: Vec<DetectedShot>,
}

impl LiveShotTracker {
    pub fn new(rim: RimEllipse, options: LiveShotTrackerOptions) -> Self {
        LiveShotTracker {
            rim,
            analysis: options.analysis,
            gap_ms: options.gap_ms,
            cooldown_ms: options.cooldown_ms,
            base_gate: options.base_gate,
            max_gate: options.max_gate,
            window_ms: options.window_ms,
            max_tracks: options.max_tracks,
            on_track_update: options.on_track_update,
            stitch: options.stitch,
            tracks: Vec::new(),
            ended_tracks: Vec::new(),
            next_track_id: 1,
            last_emit_ms: f64::NEG_INFINITY,
            last_emit_track_id: -1,
            last_emit_release: (0.0, 0.0),
            last_emit_apex: (0.0, 0.0),
            pending: Vec::new(),
        }
    }

    fn stitchable(&self, t: &ActiveTrack) -> bool {
        if t.emitted || t.pts.len() < 5 {
            return false;
        }
        let Some(last) = t.pts.last() else {
            return false;
        };
        let min_y = t.pts.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        min_y < self.rim.cy - 2.0 * self.rim.ry
            && ((last.x - self.rim.cx).powi(2) + (last.y - self.rim.cy).powi(2)).sqrt() < 0.3
    }

    pub fn update(&mut self, candidates: &[BallCandidate], t_ms: f64) -> Option<DetectedShot> {
        let ended = std::mem::take(&mut self.ended_tracks);
        self.ended_tracks = ended
            .into_iter()
            .filter(|t| t_ms - t.last_t <= self.gap_ms + STITCH_WINDOW_MS && self.stitchable(t))
            .collect();

        let tracks = std::mem::take(&mut self.tracks);
        let mut active: Vec<ActiveTrack> = Vec::with_capacity(tracks.len());
        for mut track in tracks {
            if t_ms - track.last_t > self.gap_ms {
                self.classify(&mut track, true);
                if self.stitch && self.stitchable(&track) {
                    self.ended_tracks.push(track);
                }
            } else {
                active.push(track);
            }
        }
        self.tracks = active;

        let mut used = vec![false; candidates.len()];

        if self.stitch && !self.ended_tracks.is_empty() {
            let ended = std::mem::take(&mut self.ended_tracks);
            let mut still_ended: Vec<ActiveTrack> = Vec::new();
            for mut track in ended {
                let p = *track.pts.last().unwrap();
                let dt = (t_ms - p.t).min(400.0);
                let preds = [
                    (
                        p.x + track.vx * dt + 0.5 * track.ax * dt * dt,
                        p.y + track.vy * dt + 0.5 * track.ay * dt * dt,
                    ),
                    (p.x + track.vx * dt, p.y + track.vy * dt),
                    (p.x, p.y),
                ];
                let mut best_ci: Option<usize> = None;
                let mut best_dist = 0.2;
                for (ci, c) in candidates.iter().enumerate() {
                    if used[ci] {
                        continue;
                    }
                    let d = preds
                        .iter()
                        .map(|pr| ((c.x - pr.0).powi(2) + (c.y - pr.1).powi(2)).sqrt())
                        .fold(f64::INFINITY, f64::min);
                    if d < best_dist {
                        best_dist = d;
                        best_ci = Some(ci);
                    }
                }
                if let Some(ci) = best_ci {
                    used[ci] = true;
                    let c = candidates[ci];
                    Self::apply_point(&mut track, c, t_ms);
                    self.tracks.push(track);
                } else {
                    still_ended.push(track);
                }
            }
            self.ended_tracks = still_ended;
        }

        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (ti, track) in self.tracks.iter().enumerate() {
            let p = *track.pts.last().unwrap();
            let dt = t_ms - p.t;
            let after_gap = dt > 150.0;
            let predicted_x = if after_gap { p.x } else { p.x + track.vx * dt };
            let predicted_y = if after_gap { p.y } else { p.y + track.vy * dt };
            let speed = (track.vx * track.vx + track.vy * track.vy).sqrt();
            let gate = if dt > 150.0 {
                (self.max_gate + dt * 0.0004).min(0.25)
            } else if track.pts.len() < 2 {
                self.max_gate.min(self.base_gate * 2.5)
            } else {
                self.max_gate.min(self.base_gate + speed * dt)
            };
            for (ci, c) in candidates.iter().enumerate() {
                let dist = ((c.x - predicted_x).powi(2) + (c.y - predicted_y).powi(2)).sqrt();
                if dist <= gate {
                    pairs.push((dist, ti, ci));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut used_tracks = vec![false; self.tracks.len()];
        for (_, ti, ci) in pairs {
            if used_tracks[ti] || used[ci] {
                continue;
            }
            used_tracks[ti] = true;
            used[ci] = true;
            let c = candidates[ci];
            Self::apply_point(&mut self.tracks[ti], c, t_ms);
        }

        for (ci, c) in candidates.iter().enumerate() {
            if used[ci] {
                continue;
            }
            if self.tracks.len() >= self.max_tracks {
                let mut lowest = 0usize;
                let mut lowest_score = f64::INFINITY;
                for (ti, track) in self.tracks.iter().enumerate() {
                    let s = self.track_score(track, t_ms);
                    if s < lowest_score {
                        lowest_score = s;
                        lowest = ti;
                    }
                }
                if self.tracks[lowest].pts.len() > 2 && lowest_score >= 0.45 {
                    break;
                }
                self.tracks.remove(lowest);
            }
            let id = self.next_track_id;
            self.next_track_id += 1;
            self.tracks.push(ActiveTrack {
                id,
                born_ms: t_ms,
                pts: vec![TrackPoint {
                    t: t_ms,
                    x: c.x,
                    y: c.y,
                    area: Some(c.area as f64),
                }],
                vx: 0.0,
                vy: 0.0,
                ax: 0.0,
                ay: 0.0,
                last_t: t_ms,
                search_from: 0,
                dirty: true,
                emitted: false,
            });
        }

        let mut tracks = std::mem::take(&mut self.tracks);
        for track in tracks.iter_mut() {
            self.prune(track, t_ms);
            if !track.dirty {
                continue;
            }
            track.dirty = false;
            self.classify(track, false);
        }
        self.tracks = tracks;

        if let Some(cb) = self.on_track_update.as_mut() {
            for track in &self.tracks {
                cb(track.id, &track.pts, t_ms);
            }
        }

        if self.pending.is_empty() {
            None
        } else {
            Some(self.pending.remove(0))
        }
    }

    fn apply_point(track: &mut ActiveTrack, c: BallCandidate, t_ms: f64) {
        let prev = *track.pts.last().unwrap();
        let dt = 1.0f64.max(t_ms - prev.t);
        let inst_vx = (c.x - prev.x) / dt;
        let inst_vy = (c.y - prev.y) / dt;
        if track.pts.len() >= 2 {
            let clamp_accel = |v: f64| v.clamp(-MAX_ACCEL, MAX_ACCEL);
            track.ax = clamp_accel(track.ax * 0.5 + ((inst_vx - track.vx) / dt) * 0.5);
            track.ay = clamp_accel(track.ay * 0.5 + ((inst_vy - track.vy) / dt) * 0.5);
            track.vx = track.vx * 0.5 + inst_vx * 0.5;
            track.vy = track.vy * 0.5 + inst_vy * 0.5;
        } else {
            track.vx = inst_vx;
            track.vy = inst_vy;
            track.ax = 0.0;
            track.ay = 0.0;
        }
        track.pts.push(TrackPoint {
            t: t_ms,
            x: c.x,
            y: c.y,
            area: Some(c.area as f64),
        });
        track.last_t = t_ms;
        track.dirty = true;
    }

    fn track_score(&self, track: &ActiveTrack, t_ms: f64) -> f64 {
        let Some(first) = track.pts.first() else {
            return 0.0;
        };
        let Some(last) = track.pts.last() else {
            return 0.0;
        };
        let mut score = (track.pts.len().min(20) as f64 / 20.0) * 0.35;
        let travel = ((last.x - first.x).powi(2) + (last.y - first.y).powi(2)).sqrt();
        score += (travel / 0.25).min(1.0) * 0.3;
        let age = t_ms - last.t;
        if age <= 700.0 {
            score += 0.15 * (1.0 - age / 700.0);
        }
        if track.pts.len() >= 6 {
            score += 0.1;
        }
        let start = track.pts.len().saturating_sub(5);
        for p in &track.pts[start..] {
            if ellipse_distance(p.x, p.y, &self.rim) < 6.0 {
                score += 0.35;
                break;
            }
        }
        score
    }

    fn prune(&self, track: &mut ActiveTrack, now_ms: f64) {
        let cutoff = now_ms - self.window_ms;
        let mut remove = 0usize;
        while remove < track.pts.len() && track.pts[remove].t < cutoff {
            remove += 1;
        }
        if remove == 0 {
            return;
        }
        track.pts.drain(0..remove);
        track.search_from = track.search_from.saturating_sub(remove);
    }

    fn classify(&mut self, track: &mut ActiveTrack, ended: bool) {
        let mut guard = 0;
        while guard < 8 {
            guard += 1;
            if track.pts.len() - track.search_from < 6 {
                break;
            }
            if track.search_from > 0 && track.search_from > track.pts.len() - 6 {
                break;
            }
            let suffix: &[TrackPoint] = if track.search_from > 0 {
                &track.pts[track.search_from..]
            } else {
                &track.pts
            };
            let mut opts = self.analysis.clone();
            opts.track_ended = ended;
            let Some(shot) = analyse_track(suffix, Some(&self.rim), &opts) else {
                break;
            };

            let mut advance = track.pts.len();
            for k in track.search_from..track.pts.len() {
                if track.pts[k].t > shot.t_ms {
                    advance = k;
                    break;
                }
            }
            if advance <= track.search_from {
                advance = track.search_from + 1;
            }
            track.search_from = advance;

            let simultaneous_other_track =
                track.id as i64 != self.last_emit_track_id && track.born_ms <= self.last_emit_ms;
            let duplicate = shot.t_ms - self.last_emit_ms < self.cooldown_ms
                && (((shot.release_x - self.last_emit_release.0).powi(2)
                    + (shot.release_y - self.last_emit_release.1).powi(2))
                .sqrt()
                    < 0.06
                    || ((shot.apex_x - self.last_emit_apex.0).powi(2)
                        + (shot.apex_y - self.last_emit_apex.1).powi(2))
                    .sqrt()
                        < 0.06);
            if !duplicate
                && (shot.t_ms - self.last_emit_ms >= self.cooldown_ms || simultaneous_other_track)
            {
                track.emitted = true;
                self.last_emit_ms = shot.t_ms;
                self.last_emit_track_id = track.id as i64;
                self.last_emit_release = (shot.release_x, shot.release_y);
                self.last_emit_apex = (shot.apex_x, shot.apex_y);
                self.pending.push(shot);
            }
        }
    }
}
