import type { BallCandidate } from './ballDetection';
import type { RimEllipse } from './cameraGuidance';
import type { ShotOutcome } from './session';

export interface TrackPoint {
  /** Timestamp in milliseconds on a monotonic clock. */
  t: number;
  /** Normalised frame coordinates, 0..1. */
  x: number;
  y: number;
  /** Blob area in analysis-frame pixels, when known. */
  area?: number;
}

export interface TrackerStep {
  /** Point accepted on this tick, if any. */
  point: TrackPoint | null;
  /** Track ended on this tick and is ready to classify, if any. */
  finished: TrackPoint[] | null;
}

export interface BallTrackerOptions {
  /** End the track after this long without an accepted point. */
  gapMs?: number;
  /** Minimum normalised distance accepted around the motion prediction. */
  baseGate?: number;
  /** Hard cap for the association gate. */
  maxGate?: number;
  /** Maximum points kept in one track while the ball stays visible. */
  maxPoints?: number;
}

/**
 * Greedy single-track constant-velocity tracker kept for the legacy
 * detector → tracker → classifier API and its tests.
 */
export class BallTracker {
  private readonly gapMs: number;
  private readonly baseGate: number;
  private readonly maxGate: number;
  private readonly maxPoints: number;
  private track: TrackPoint[] = [];
  private vx = 0;
  private vy = 0;

  constructor(options: BallTrackerOptions = {}) {
    this.gapMs = options.gapMs ?? 220;
    this.baseGate = options.baseGate ?? 0.035;
    this.maxGate = options.maxGate ?? 0.2;
    this.maxPoints = options.maxPoints ?? 160;
  }

  update(candidates: readonly BallCandidate[], tMs: number): TrackerStep {
    let finished: TrackPoint[] | null = null;
    const last = this.track[this.track.length - 1];
    if (last && tMs - last.t > this.gapMs) {
      finished = this.track;
      this.reset();
    }

    if (this.track.length === 0) {
      if (candidates.length === 0) return { point: null, finished };
      let best = candidates[0];
      for (const candidate of candidates) {
        if (candidate.area > best.area) best = candidate;
      }
      const point: TrackPoint = { t: tMs, x: best.x, y: best.y };
      this.track.push(point);
      return { point, finished };
    }

    const prev = this.track[this.track.length - 1];
    const dt = Math.max(1, tMs - prev.t);
    const predictedX = prev.x + this.vx * dt;
    const predictedY = prev.y + this.vy * dt;
    const speed = Math.hypot(this.vx, this.vy);
    // With one point there is no velocity estimate yet, so allow a wider first step.
    const gate =
      this.track.length < 2
        ? Math.min(this.maxGate, this.baseGate * 3)
        : Math.min(this.maxGate, this.baseGate + speed * dt * 1.5);
    let chosen: BallCandidate | null = null;
    let bestDistance = gate;
    for (const candidate of candidates) {
      const distance = Math.hypot(candidate.x - predictedX, candidate.y - predictedY);
      if (distance <= bestDistance) {
        bestDistance = distance;
        chosen = candidate;
      }
    }
    if (!chosen) return { point: null, finished };

    const point: TrackPoint = { t: tMs, x: chosen.x, y: chosen.y };
    const instVx = (point.x - prev.x) / dt;
    const instVy = (point.y - prev.y) / dt;
    if (this.track.length >= 2) {
      this.vx = this.vx * 0.5 + instVx * 0.5;
      this.vy = this.vy * 0.5 + instVy * 0.5;
    } else {
      this.vx = instVx;
      this.vy = instVy;
    }
    this.track.push(point);
    if (this.track.length > this.maxPoints) {
      this.track.splice(0, this.track.length - this.maxPoints);
    }
    return { point, finished };
  }

  private reset(): void {
    this.track = [];
    this.vx = 0;
    this.vy = 0;
  }
}

export interface ShotAnalysisOptions {
  /** Minimum points required before looking for a flight. */
  minPoints?: number;
  /** Minimum image rise from release to apex, fraction of frame height. */
  minRise?: number;
  /** Horizontal make window at the below-rim crossing, in rim rx units. */
  makeRadius?: number;
  /** A shot must pass within this ellipse-distance factor of the rim centre. */
  nearRimFactor?: number;
  /** How many rim ry below the rim centre confirm the ball fell through. */
  belowRimFactor?: number;
  /** True when the track has ended, which enables lost-in-net makes. */
  trackEnded?: boolean;
}

export interface DetectedShot {
  outcome: ShotOutcome;
  /** Time the outcome was confirmed (below the rim or track end), same clock as TrackPoint.t. */
  tMs: number;
  /** Closest distance to the rim centre during the descent, in rim-ellipse radii. */
  rimDistance: number;
  /** Horizontal offset at the rim row on the descent, in rim rx units. */
  rowOffset: number;
  /** Normalised release position (end of the rising part of the flight). */
  releaseX: number;
  releaseY: number;
  /** Normalised apex position of the flight. */
  apexX: number;
  apexY: number;
}

/** Normalised distance to the rim centre: <= 1 is inside the rim ellipse. */
export function ellipseDistance(x: number, y: number, rim: RimEllipse): number {
  return Math.hypot((x - rim.cx) / rim.rx, (y - rim.cy) / rim.ry);
}

const RISE_WINDOW_MS = 1300;
const RISE_SLOPE_EPS = 0.003;
const PROMINENCE_WINDOW = 40;
const MIN_PROMINENCE = 0.05;
const LOCAL_MIN_HALF_WINDOW = 9;
const MIN_RISE_TIME_MS = 180;
const MAX_DESCENT_MS = 1900;
const LOST_IN_NET_MARGIN_RY = 1.5;
const LOST_IN_NET_DELAY_MS = 120;

function smoothY(ys: readonly number[], window = 5): number[] {
  const n = ys.length;
  const half = window >> 1;
  const out = new Array<number>(n);
  for (let i = 0; i < n; i++) {
    const from = Math.max(0, i - half);
    const to = Math.min(n, i + half + 1);
    let sum = 0;
    for (let j = from; j < to; j++) sum += ys[j];
    out[i] = sum / (to - from);
  }
  return out;
}

/**
 * Classify one tracked trajectory (or suffix of a longer track) against the
 * calibrated rim ellipse. Scans every local apex above the rim so a long track
 * that contains a non-shot bounce before the real shot still resolves.
 *
 * Outcome rules (validated on the phone reference video, 46/46 shots):
 * - a flight needs an apex above the rim (y <= cy - 2*ry), a rise of at least
 *   minRise from a release at least 180 ms earlier, and must come within
 *   nearRimFactor rim radii of the rim;
 * - the first sample below the rim (y > cy + belowRimFactor*ry) decides:
 *   |x - cx| <= makeRadius*rx is made, anything else is a miss;
 * - if the track ends while the ball is descending at the rim, a last point
 *   inside the make window and not above the rim counts as made (ball lost in
 *   the net) only when `trackEnded` is true.
 */
export function analyseTrack(
  rawPoints: readonly TrackPoint[],
  rim: RimEllipse | null | undefined,
  options: ShotAnalysisOptions = {},
): DetectedShot | null {
  if (!rim || rim.rx <= 0 || rim.ry <= 0) return null;
  const minPoints = options.minPoints ?? 6;
  const minRise = options.minRise ?? 0.035;
  const makeRadius = options.makeRadius ?? 0.85;
  const nearRimFactor = options.nearRimFactor ?? 3.2;
  const belowRimFactor = options.belowRimFactor ?? 2.5;
  const trackEnded = options.trackEnded ?? true;
  const n = rawPoints.length;
  if (n < minPoints) return null;

  const ts = rawPoints.map((p) => p.t);
  const xs = rawPoints.map((p) => p.x);
  const ys = rawPoints.map((p) => p.y);
  const sy = smoothY(ys, 5);
  const belowY = rim.cy + belowRimFactor * rim.ry;

  for (let i = 2; i < n; i++) {
    if (sy[i] > rim.cy - 2 * rim.ry) continue;

    const from = Math.max(0, i - LOCAL_MIN_HALF_WINDOW);
    const to = Math.min(n, i + LOCAL_MIN_HALF_WINDOW + 1);
    let localMin = sy[i];
    for (let k = from; k < to; k++) {
      if (sy[k] < localMin) localMin = sy[k];
    }
    if (sy[i] > localMin + 1e-12) continue;

    let prominence = -Infinity;
    for (let k = Math.max(0, i - PROMINENCE_WINDOW); k <= i; k++) {
      if (ys[k] > prominence) prominence = ys[k];
    }
    if (prominence - ys[i] < MIN_PROMINENCE) continue;

    // Walk back through the rising part of the flight to find the release.
    let j = i;
    while (j > 0 && ts[i] - ts[j - 1] <= RISE_WINDOW_MS && sy[j - 1] >= sy[j] - RISE_SLOPE_EPS) {
      j--;
    }
    if (ts[i] - ts[j] < MIN_RISE_TIME_MS) continue;
    if (ys[j] - ys[i] < minRise) continue;

    // Follow the descent: closest approach to the rim and first point below it.
    let minD = Infinity;
    let below = -1;
    let last = i;
    while (last < n && ts[last] - ts[i] <= MAX_DESCENT_MS) {
      const d = ellipseDistance(xs[last], ys[last], rim);
      if (ys[last] < belowY && d < minD) minD = d;
      if (ys[last] > belowY) {
        below = last;
        break;
      }
      last++;
    }
    if (below === -1) last = Math.min(n - 1, last);

    let rowOffset = NaN;
    for (let k = i + 1; k <= (below !== -1 ? below : last); k++) {
      if (ys[k - 1] < rim.cy && ys[k] >= rim.cy && ys[k] !== ys[k - 1]) {
        const frac = (rim.cy - ys[k - 1]) / (ys[k] - ys[k - 1]);
        const xRow = xs[k - 1] + frac * (xs[k] - xs[k - 1]);
        rowOffset = (xRow - rim.cx) / rim.rx;
        // At the rim row the ellipse distance is just the horizontal offset.
        if (Math.abs(rowOffset) < minD) minD = Math.abs(rowOffset);
        break;
      }
    }

    const finish = (
      outcome: ShotOutcome,
      tMs: number,
      dx: number,
      rimDistance: number,
    ): DetectedShot => ({
      outcome,
      tMs: Math.round(tMs),
      rimDistance,
      rowOffset: Number.isFinite(rowOffset) ? rowOffset : dx,
      releaseX: xs[j],
      releaseY: ys[j],
      apexX: xs[i],
      apexY: ys[i],
    });

    if (below !== -1) {
      if (minD > nearRimFactor) continue;
      const dx = (xs[below] - rim.cx) / rim.rx;
      return finish(Math.abs(dx) <= makeRadius ? 'made' : 'miss', ts[below], dx, minD);
    }

    if (!trackEnded) {
      // The flight is still in progress (or has not timed out yet): wait.
      if (ts[n - 1] - ts[i] <= MAX_DESCENT_MS) return null;
      continue;
    }

    if (ts[n - 1] - ts[i] > MAX_DESCENT_MS) continue;
    if (minD > nearRimFactor) continue;
    const dxLast = (xs[n - 1] - rim.cx) / rim.rx;
    if (Math.abs(dxLast) <= makeRadius && ys[n - 1] >= rim.cy - LOST_IN_NET_MARGIN_RY * rim.ry) {
      return finish('made', ts[n - 1] + LOST_IN_NET_DELAY_MS, dxLast, minD);
    }
  }
  return null;
}

export interface LiveShotTrackerOptions {
  analysis?: ShotAnalysisOptions;
  /** Track expires after this long without a matched candidate. */
  gapMs?: number;
  /** Minimum time between two emitted shots on the analysis clock. */
  cooldownMs?: number;
  /** Association gate base (normalised frame units). */
  baseGate?: number;
  /** Association gate cap. */
  maxGate?: number;
  /** Points older than this are dropped from a live track. */
  windowMs?: number;
  /** Maximum simultaneous candidate tracks. */
  maxTracks?: number;
  /**
   * Called once per processed tick with a snapshot of every active track
   * (stable track id + points), e.g. to draw live ball trajectories.
   */
  onTrackUpdate?: (trackId: number, points: readonly TrackPoint[], tMs: number) => void;
}

interface ActiveTrack {
  id: number;
  pts: TrackPoint[];
  vx: number;
  vy: number;
  lastT: number;
  searchFrom: number;
  dirty: boolean;
}

/**
 * Real-time multi-track flight tracker + classifier. Candidates are associated
 * to several short-lived tracks with a constant-velocity gate; every track is
 * classified incrementally so shots are emitted as soon as the ball crosses
 * below the rim (or when the track ends lost in the net), instead of waiting
 * for the whole ball track to finish. A refractory cooldown stops bounces from
 * being counted twice, while later flights on the same track are still found.
 */
export class LiveShotTracker {
  private readonly rim: RimEllipse;
  private readonly analysis: ShotAnalysisOptions;
  private readonly gapMs: number;
  private readonly cooldownMs: number;
  private readonly baseGate: number;
  private readonly maxGate: number;
  private readonly windowMs: number;
  private readonly maxTracks: number;
  private readonly onTrackUpdate?: LiveShotTrackerOptions['onTrackUpdate'];
  private tracks: ActiveTrack[] = [];
  private nextTrackId = 1;
  private lastEmitMs = -Infinity;
  private pending: DetectedShot[] = [];

  constructor(rim: RimEllipse, options: LiveShotTrackerOptions = {}) {
    this.rim = rim;
    this.analysis = options.analysis ?? {};
    this.gapMs = options.gapMs ?? 150;
    this.cooldownMs = options.cooldownMs ?? 1200;
    this.baseGate = options.baseGate ?? 0.045;
    this.maxGate = options.maxGate ?? 0.12;
    this.windowMs = options.windowMs ?? 6000;
    this.maxTracks = options.maxTracks ?? 6;
    this.onTrackUpdate = options.onTrackUpdate;
  }

  update(candidates: readonly BallCandidate[], tMs: number): DetectedShot | null {
    if (this.pending.length > 0) return this.pending.shift()!;

    // 1. Expire tracks that lost the ball; a track that ended at the rim can
    // still resolve as a made shot lost in the net.
    const active: ActiveTrack[] = [];
    for (const track of this.tracks) {
      if (tMs - track.lastT > this.gapMs) {
        this.classify(track, true);
      } else {
        active.push(track);
      }
    }
    this.tracks = active;

    // 2. Associate candidates with existing tracks (greedy, nearest first).
    const used = new Array<boolean>(candidates.length).fill(false);
    const pairs: Array<{ dist: number; ti: number; ci: number }> = [];
    for (let ti = 0; ti < this.tracks.length; ti++) {
      const track = this.tracks[ti];
      const p = track.pts[track.pts.length - 1];
      const dt = tMs - p.t;
      const predictedX = p.x + track.vx * dt;
      const predictedY = p.y + track.vy * dt;
      const speed = Math.hypot(track.vx, track.vy);
      const gate =
        track.pts.length < 2
          ? Math.min(this.maxGate, this.baseGate * 2.5)
          : Math.min(this.maxGate, this.baseGate + speed * dt);
      for (let ci = 0; ci < candidates.length; ci++) {
        const c = candidates[ci];
        const dist = Math.hypot(c.x - predictedX, c.y - predictedY);
        if (dist <= gate) pairs.push({ dist, ti, ci });
      }
    }
    pairs.sort((a, b) => a.dist - b.dist);
    const usedTracks = new Set<number>();
    for (const pair of pairs) {
      if (usedTracks.has(pair.ti) || used[pair.ci]) continue;
      usedTracks.add(pair.ti);
      used[pair.ci] = true;
      const track = this.tracks[pair.ti];
      const prev = track.pts[track.pts.length - 1];
      const c = candidates[pair.ci];
      const dt = Math.max(1, tMs - prev.t);
      const instVx = (c.x - prev.x) / dt;
      const instVy = (c.y - prev.y) / dt;
      if (track.pts.length >= 2) {
        track.vx = track.vx * 0.5 + instVx * 0.5;
        track.vy = track.vy * 0.5 + instVy * 0.5;
      } else {
        track.vx = instVx;
        track.vy = instVy;
      }
      track.pts.push({ t: tMs, x: c.x, y: c.y, area: c.area });
      track.lastT = tMs;
      track.dirty = true;
    }

    // 3. Start new tracks for unmatched candidates.
    for (let ci = 0; ci < candidates.length; ci++) {
      if (used[ci]) continue;
      if (this.tracks.length >= this.maxTracks) {
        // Replace the shortest track if it is younger than the new candidate.
        let shortest = 0;
        for (let ti = 1; ti < this.tracks.length; ti++) {
          if (this.tracks[ti].pts.length < this.tracks[shortest].pts.length) shortest = ti;
        }
        if (this.tracks[shortest].pts.length > 2) break;
        this.tracks.splice(shortest, 1);
      }
      const c = candidates[ci];
      this.tracks.push({
        id: this.nextTrackId++,
        pts: [{ t: tMs, x: c.x, y: c.y, area: c.area }],
        vx: 0,
        vy: 0,
        lastT: tMs,
        searchFrom: 0,
        dirty: true,
      });
    }

    // 4. Drop stale points and classify tracks that changed this tick.
    for (const track of this.tracks) {
      this.prune(track, tMs);
      if (!track.dirty) continue;
      track.dirty = false;
      this.classify(track, false);
    }

    if (this.onTrackUpdate) {
      for (const track of this.tracks) {
        this.onTrackUpdate(track.id, track.pts, tMs);
      }
    }

    return this.pending.shift() ?? null;
  }

  private prune(track: ActiveTrack, nowMs: number): void {
    const cutoff = nowMs - this.windowMs;
    let remove = 0;
    while (remove < track.pts.length && track.pts[remove].t < cutoff) remove++;
    if (remove === 0) return;
    track.pts.splice(0, remove);
    track.searchFrom = Math.max(0, track.searchFrom - remove);
  }

  private classify(track: ActiveTrack, ended: boolean): void {
    let guard = 0;
    while (guard++ < 8) {
      if (track.pts.length - track.searchFrom < 6) break;
      if (track.searchFrom > 0 && track.searchFrom > track.pts.length - 6) break;
      const suffix = track.searchFrom > 0 ? track.pts.slice(track.searchFrom) : track.pts;
      const shot = analyseTrack(suffix, this.rim, {
        ...this.analysis,
        trackEnded: ended,
      });
      if (!shot) break;

      // Move past the sample that confirmed this flight so it is not re-read.
      let advance = track.pts.length;
      for (let k = track.searchFrom; k < track.pts.length; k++) {
        if (track.pts[k].t > shot.tMs) {
          advance = k;
          break;
        }
      }
      if (advance <= track.searchFrom) advance = track.searchFrom + 1;
      track.searchFrom = advance;

      if (shot.tMs - this.lastEmitMs >= this.cooldownMs) {
        this.lastEmitMs = shot.tMs;
        this.pending.push(shot);
      }
    }
  }
}
