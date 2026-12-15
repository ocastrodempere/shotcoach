import type { BallCandidate } from './ballDetection';
import type { RimEllipse } from './cameraGuidance';
import type { ShotOutcome } from './session';

export interface TrackPoint {
  /** Timestamp in milliseconds on a monotonic clock. */
  t: number;
  /** Normalised frame coordinates, 0..1. */
  x: number;
  y: number;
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
 * Greedy constant-velocity tracker for tiny ball candidates. It emits a track
 * when the ball has been unseen for longer than the gap budget.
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
  minPoints?: number;
  /** Minimum image rise from release to apex, fraction of frame height. */
  minRise?: number;
  minFlightMs?: number;
  maxFlightMs?: number;
  maxRiseMs?: number;
  /** Trajectory counts as crossing the rim when inside this rim-ellipse radius. */
  makeRadius?: number;
  /** Misses are reported only when the trajectory comes within this many rim radii. */
  nearRimFactor?: number;
  /** Fraction of rim ry below the rim centre needed to confirm the ball fell through. */
  belowMargin?: number;
}

export interface DetectedShot {
  outcome: ShotOutcome;
  /** Time of closest approach to the rim on the same clock as TrackPoint.t. */
  tMs: number;
  /** Closest fitted distance to the rim centre in rim-ellipse radii (1 = rim edge). */
  rimDistance: number;
  /** Horizontal offset where the fitted arc meets the rim row, in rim radii. */
  rowOffset: number;
}

/** Normalised distance to the rim centre: <= 1 is inside the rim ellipse. */
export function ellipseDistance(x: number, y: number, rim: RimEllipse): number {
  return Math.hypot((x - rim.cx) / rim.rx, (y - rim.cy) / rim.ry);
}

interface FlightFit {
  /** y(tau) = a*tau^2 + b*tau + c, tau in seconds from release. */
  a: number;
  b: number;
  c: number;
  /** x(tau) = slope*tau + intercept. */
  slope: number;
  intercept: number;
}

function solveLinear(matrix: number[][], rhs: number[]): number[] | null {
  const n = rhs.length;
  const aug = matrix.map((row, i) => [...row, rhs[i]]);
  for (let col = 0; col < n; col++) {
    let pivot = col;
    for (let row = col + 1; row < n; row++) {
      if (Math.abs(aug[row][col]) > Math.abs(aug[pivot][col])) pivot = row;
    }
    if (Math.abs(aug[pivot][col]) < 1e-12) return null;
    [aug[col], aug[pivot]] = [aug[pivot], aug[col]];
    const divisor = aug[col][col];
    for (let c = col; c <= n; c++) aug[col][c] /= divisor;
    for (let row = 0; row < n; row++) {
      if (row === col) continue;
      const factor = aug[row][col];
      if (factor === 0) continue;
      for (let c = col; c <= n; c++) aug[row][c] -= factor * aug[col][c];
    }
  }
  return aug.map((row) => row[n]);
}

function fitFlight(points: readonly TrackPoint[]): FlightFit | null {
  const n = points.length;
  if (n < 3) return null;
  const t0 = points[0].t;
  let s0 = 0;
  let s1 = 0;
  let s2 = 0;
  let s3 = 0;
  let s4 = 0;
  let sy = 0;
  let syT = 0;
  let syT2 = 0;
  let sx = 0;
  let sxT = 0;
  for (const point of points) {
    const tau = (point.t - t0) / 1000;
    const tau2 = tau * tau;
    s0 += 1;
    s1 += tau;
    s2 += tau2;
    s3 += tau2 * tau;
    s4 += tau2 * tau2;
    sy += point.y;
    syT += point.y * tau;
    syT2 += point.y * tau2;
    sx += point.x;
    sxT += point.x * tau;
  }
  const yCoef = solveLinear(
    [
      [s4, s3, s2],
      [s3, s2, s1],
      [s2, s1, s0],
    ],
    [syT2, syT, sy],
  );
  const xCoef = solveLinear(
    [
      [s2, s1],
      [s1, s0],
    ],
    [sxT, sx],
  );
  if (!yCoef || !xCoef) return null;
  return { a: yCoef[0], b: yCoef[1], c: yCoef[2], slope: xCoef[0], intercept: xCoef[1] };
}

function smooth(points: readonly TrackPoint[]): TrackPoint[] {
  if (points.length < 3) return [...points];
  const out: TrackPoint[] = [];
  for (let i = 0; i < points.length; i++) {
    const from = Math.max(0, i - 1);
    const to = Math.min(points.length - 1, i + 1);
    let x = 0;
    let y = 0;
    let count = 0;
    for (let j = from; j <= to; j++) {
      x += points[j].x;
      y += points[j].y;
      count++;
    }
    out.push({ t: points[i].t, x: x / count, y: y / count });
  }
  return out;
}

/**
 * Classify one tracked ball trajectory against the calibrated rim ellipse.
 *
 * Fit the free-fall arc, then decide:
 * - made: descending fitted arc enters the rim ellipse (closest approach <=
 *   makeRadius) and tracked points afterwards confirm the ball fell below the rim;
 * - miss: the arc reaches the expanded rim zone but does not satisfy the make test;
 * - null: no shot-like arc near this hoop.
 */
export function analyseTrack(
  rawPoints: readonly TrackPoint[],
  rim: RimEllipse | null | undefined,
  options: ShotAnalysisOptions = {},
): DetectedShot | null {
  if (!rim || rim.rx <= 0 || rim.ry <= 0) return null;
  const minPoints = options.minPoints ?? 5;
  const minRise = options.minRise ?? 0.03;
  const minFlightMs = options.minFlightMs ?? 250;
  const maxFlightMs = options.maxFlightMs ?? 2500;
  const maxRiseMs = options.maxRiseMs ?? 1600;
  const makeRadius = options.makeRadius ?? 1;
  const nearRimFactor = options.nearRimFactor ?? 3.5;
  const belowMargin = options.belowMargin ?? 0.6;
  if (rawPoints.length < minPoints) return null;

  const points = smooth(rawPoints);

  let apex = 0;
  for (let i = 1; i < points.length; i++) {
    if (points[i].y < points[apex].y) apex = i;
  }
  if (apex <= 0 || apex >= points.length - 1) return null;

  let release = apex;
  while (
    release > 0 &&
    points[release - 1].y > points[release].y &&
    points[apex].t - points[release - 1].t <= maxRiseMs
  ) {
    release--;
  }
  if (apex - release < 1) return null;
  if (points[release].y - points[apex].y < minRise) return null;

  let end = points.length - 1;
  while (end > apex && points[end].t - points[release].t > maxFlightMs) end--;
  const flight = points.slice(release, end + 1);
  if (flight.length < minPoints) return null;
  const durationMs = flight[flight.length - 1].t - flight[0].t;
  if (durationMs < minFlightMs) return null;

  const fit = fitFlight(flight);
  if (!fit) return null;

  const t0 = flight[0].t;
  const tauApex = (points[apex].t - t0) / 1000;
  const tauEnd = (flight[flight.length - 1].t - t0) / 1000;
  if (!(tauEnd > tauApex)) return null;

  let minE = Infinity;
  let minTau = tauApex;
  const steps = 32;
  for (let step = 0; step <= steps; step++) {
    const tau = tauApex + ((tauEnd - tauApex) * step) / steps;
    const x = fit.slope * tau + fit.intercept;
    const y = fit.a * tau * tau + fit.b * tau + fit.c;
    const distance = ellipseDistance(x, y, rim);
    if (distance < minE) {
      minE = distance;
      minTau = tau;
    }
  }
  const descending = 2 * fit.a * minTau + fit.b >= -0.02;
  const through = minE <= makeRadius && descending;

  let crossingTau = NaN;
  const qa = fit.a;
  const qb = fit.b;
  const qc = fit.c - rim.cy;
  if (Math.abs(qa) < 1e-9) {
    if (Math.abs(qb) > 1e-9) {
      const tau = -qc / qb;
      if (tau >= tauApex - 1e-6) crossingTau = tau;
    }
  } else {
    const discriminant = qb * qb - 4 * qa * qc;
    if (discriminant >= 0) {
      const root = Math.sqrt(discriminant);
      const roots = [(-qb - root) / (2 * qa), (-qb + root) / (2 * qa)].sort((p, q) => p - q);
      const candidate = roots.find((tau) => tau >= tauApex - 1e-6 && tau >= 0);
      if (candidate !== undefined) crossingTau = candidate;
    }
  }
  const rowOffset = Number.isFinite(crossingTau)
    ? (fit.slope * crossingTau + fit.intercept - rim.cx) / rim.rx
    : NaN;

  const nearRim =
    minE <= nearRimFactor || (Number.isFinite(rowOffset) && Math.abs(rowOffset) <= nearRimFactor);
  if (!nearRim) return null;

  const tMinMs = t0 + minTau * 1000;
  const apexIndex = apex - release;
  const lastIndex = flight.length - 1;
  let below = false;
  for (let i = apexIndex; i < flight.length; i++) {
    const point = flight[i];
    if (point.t < tMinMs - 30) continue;
    const ex = (point.x - rim.cx) / rim.rx;
    if (point.y >= rim.cy + rim.ry * belowMargin && Math.abs(ex) <= 1.6) {
      below = true;
      break;
    }
    if (i === lastIndex && point.t - tMinMs <= 140) {
      const ey = (point.y - rim.cy) / rim.ry;
      const descendingLast = point.y >= flight[Math.max(0, i - 1)].y;
      if (ey > 0 && ellipseDistance(point.x, point.y, rim) <= 1.2 && descendingLast) {
        below = true;
        break;
      }
    }
  }

  const outcome: ShotOutcome = through && below ? 'made' : 'miss';
  return {
    outcome,
    tMs: Math.round(tMinMs),
    rimDistance: minE,
    rowOffset,
  };
}
