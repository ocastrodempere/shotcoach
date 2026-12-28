import type { DetectedShot, TrackPoint } from './shotDetection';
import type { ShotOutcome } from './session';

/** How long a classified shot's trajectory stays visible after the shot. */
export const TRAIL_FADE_MS = 2000;
/** Rolling window drawn behind the ball while it is still flying. */
export const TRAIL_LIVE_WINDOW_MS = 2000;
/** How long raw track points are retained for segment extraction. */
const RETENTION_MS = 6000;

export interface TrailPointAlpha {
  x: number;
  y: number;
  alpha: number;
}

export interface TrailDrawItem {
  points: TrailPointAlpha[];
  /** Undefined while flying; set once the shot is classified. */
  outcome?: ShotOutcome;
}

interface FrozenSegment {
  points: TrackPoint[];
  outcome: ShotOutcome;
  classifiedAtMs: number;
}

/**
 * Andromeda trail gradient: Ion Cyan at the tail to Nebula Violet at the head
 * (the ball itself stays unmarked). Blue-family hues keep contrast over the
 * warm wooden court, unlike the old diffuse orange.
 */
const TRAIL_TAIL_RGB: readonly [number, number, number] = [92, 214, 255]; // Ion Cyan #5CD6FF
const TRAIL_HEAD_RGB: readonly [number, number, number] = [124, 77, 255]; // Nebula #7C4DFF
/** Soft passes (width multiplier, alpha multiplier) faking a blurred stroke. */
const TRAIL_PASSES: ReadonlyArray<readonly [number, number]> = [
  [3.2, 0.16],
  [1.9, 0.34],
  [1, 0.85],
];

function clamp01(v: number): number {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}

/**
 * Holds ball-track points for the live trajectory overlay. While a flight is
 * in progress it draws a rolling trail (like a contrail) behind the ball; when
 * the tracker classifies a shot, the release..crossing segment is frozen and
 * fades out over TRAIL_FADE_MS instead of disappearing with the track.
 */
export class ShotTrailStore {
  private readonly fadeMs: number;
  private live = new Map<number, TrackPoint[]>();
  private frozen: FrozenSegment[] = [];

  constructor(fadeMs: number = TRAIL_FADE_MS) {
    this.fadeMs = fadeMs;
  }

  /** Merge a tracker's latest snapshot for one track into the store. */
  ingest(trackId: number, points: readonly TrackPoint[], nowMs: number): void {
    const byTime = new Map<number, TrackPoint>();
    for (const p of this.live.get(trackId) ?? []) byTime.set(p.t, p);
    for (const p of points) byTime.set(p.t, { t: p.t, x: p.x, y: p.y });
    const cutoff = nowMs - RETENTION_MS;
    const merged = [...byTime.values()]
      .filter((p) => p.t >= cutoff)
      .sort((a, b) => a.t - b.t);
    if (merged.length) this.live.set(trackId, merged);
    else this.live.delete(trackId);
  }

  /** Freeze the classified flight segment from the best matching live track. */
  onShot(shot: DetectedShot): void {
    let best: { trackId: number; points: TrackPoint[]; releaseIdx: number; dist: number } | null =
      null;
    for (const [trackId, points] of this.live) {
      let releaseIdx = -1;
      let dist = Infinity;
      for (let i = 0; i < points.length; i++) {
        if (points[i].t > shot.tMs) break;
        const d = Math.hypot(points[i].x - shot.releaseX, points[i].y - shot.releaseY);
        if (d <= dist) {
          dist = d;
          releaseIdx = i;
        }
      }
      if (releaseIdx >= 0 && (!best || dist < best.dist)) {
        best = { trackId, points, releaseIdx, dist };
      }
    }
    if (!best || best.dist > 0.1) return;
    let endIdx = best.releaseIdx;
    for (let i = best.releaseIdx; i < best.points.length; i++) {
      if (best.points[i].t <= shot.tMs) endIdx = i;
      else break;
    }
    const segment = best.points.slice(best.releaseIdx, endIdx + 1);
    if (segment.length >= 2) {
      this.frozen.push({ points: segment, outcome: shot.outcome, classifiedAtMs: shot.tMs });
    }
    const rest = best.points.slice(endIdx + 1);
    if (rest.length) this.live.set(best.trackId, rest);
    else this.live.delete(best.trackId);
  }

  drawItems(nowMs: number): TrailDrawItem[] {
    const items: TrailDrawItem[] = [];
    for (const [trackId, points] of this.live) {
      if (!points.length || nowMs - points[points.length - 1].t > RETENTION_MS) {
        this.live.delete(trackId);
        continue;
      }
      const recent = points.filter((p) => nowMs - p.t <= TRAIL_LIVE_WINDOW_MS && p.t <= nowMs);
      if (recent.length < 2) continue;
      items.push({
        points: recent.map((p) => ({
          x: p.x,
          y: p.y,
          alpha: clamp01(1 - Math.max(0, nowMs - p.t) / TRAIL_LIVE_WINDOW_MS),
        })),
      });
    }
    this.frozen = this.frozen.filter((s) => nowMs - s.classifiedAtMs < this.fadeMs);
    for (const seg of this.frozen) {
      const global = clamp01(1 - Math.max(0, nowMs - seg.classifiedAtMs) / this.fadeMs);
      if (global <= 0) continue;
      const n = seg.points.length;
      items.push({
        outcome: seg.outcome,
        points: seg.points.map((p, i) => ({
          x: p.x,
          y: p.y,
          alpha: global * (0.45 + 0.55 * (n <= 1 ? 1 : i / (n - 1))),
        })),
      });
    }
    return items;
  }

  clear(): void {
    this.live.clear();
    this.frozen = [];
  }
}

/** Map a normalised source point to canvas pixels under object-fit: cover. */
export function mapCoverPoint(
  x: number,
  y: number,
  srcWidth: number,
  srcHeight: number,
  dstWidth: number,
  dstHeight: number,
): { x: number; y: number } {
  if (srcWidth <= 0 || srcHeight <= 0 || dstWidth <= 0 || dstHeight <= 0) {
    return { x, y };
  }
  const scale = Math.max(dstWidth / srcWidth, dstHeight / srcHeight);
  const drawnW = srcWidth * scale;
  const drawnH = srcHeight * scale;
  return {
    x: (dstWidth - drawnW) / 2 + x * drawnW,
    y: (dstHeight - drawnH) / 2 + y * drawnH,
  };
}

export interface TrailCanvasContext {
  strokeStyle: string | CanvasGradient | CanvasPattern;
  fillStyle: string | CanvasGradient | CanvasPattern;
  lineWidth: number;
  lineCap: string;
  lineJoin: string;
  beginPath(): void;
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  stroke(): void;
  arc(x: number, y: number, radius: number, startAngle: number, endAngle: number): void;
  fill(): void;
}

export interface TrailViewport {
  srcWidth: number;
  srcHeight: number;
  dstWidth: number;
  dstHeight: number;
}

function rgba(rgb: readonly [number, number, number], alpha: number): string {
  return `rgba(${rgb[0]},${rgb[1]},${rgb[2]},${clamp01(alpha).toFixed(3)})`;
}

/** Trail colour at fraction `t` (0 = tail, 1 = head) of the Cyan->Nebula ramp. */
function trailRgba(t: number, alpha: number): string {
  const c = clamp01(t);
  const rgb: readonly [number, number, number] = [
    Math.round(TRAIL_TAIL_RGB[0] + (TRAIL_HEAD_RGB[0] - TRAIL_TAIL_RGB[0]) * c),
    Math.round(TRAIL_TAIL_RGB[1] + (TRAIL_HEAD_RGB[1] - TRAIL_TAIL_RGB[1]) * c),
    Math.round(TRAIL_TAIL_RGB[2] + (TRAIL_HEAD_RGB[2] - TRAIL_TAIL_RGB[2]) * c),
  ];
  return rgba(rgb, alpha);
}

/**
 * Smooth mapped points before stroking: one moving-average pass (kills
 * centroid jitter, endpoints preserved) plus one Chaikin corner-cutting pass
 * (rounds the remaining kinks). Alpha is interpolated along, so the
 * tail-to-head gradient survives smoothing.
 */
function smoothMappedPoints(
  points: readonly TrailPointAlpha[],
): TrailPointAlpha[] {
  if (points.length < 3) return [...points];
  const averaged = points.map((p, i) => {
    if (i === 0 || i === points.length - 1) return p;
    const prev = points[i - 1];
    const next = points[i + 1];
    return {
      x: (prev.x + p.x + next.x) / 3,
      y: (prev.y + p.y + next.y) / 3,
      alpha: (prev.alpha + p.alpha + next.alpha) / 3,
    };
  });
  const out: TrailPointAlpha[] = [averaged[0]];
  for (let i = 1; i < averaged.length; i++) {
    const a = averaged[i - 1];
    const b = averaged[i];
    out.push({
      x: a.x * 0.75 + b.x * 0.25,
      y: a.y * 0.75 + b.y * 0.25,
      alpha: a.alpha * 0.75 + b.alpha * 0.25,
    });
    out.push({
      x: a.x * 0.25 + b.x * 0.75,
      y: a.y * 0.25 + b.y * 0.75,
      alpha: a.alpha * 0.25 + b.alpha * 0.75,
    });
  }
  out.push(averaged[averaged.length - 1]);
  return out;
}

/** Paint trail items (normalised coords) into a canvas-sized context. */
export function drawShotTrails(
  ctx: TrailCanvasContext,
  items: readonly TrailDrawItem[],
  viewport: TrailViewport,
): void {
  const { srcWidth, srcHeight, dstWidth, dstHeight } = viewport;
  if (dstWidth <= 0 || dstHeight <= 0) return;
  const base = Math.min(8, Math.max(1.8, dstWidth * 0.0055));
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  for (const item of items) {
    const mapped = smoothMappedPoints(
      item.points.map((p) => ({
        ...mapCoverPoint(p.x, p.y, srcWidth, srcHeight, dstWidth, dstHeight),
        alpha: p.alpha,
      })),
    );
    for (let i = 1; i < mapped.length; i++) {
      const a = (mapped[i - 1].alpha + mapped[i].alpha) / 2;
      if (a <= 0.01) continue;
      const width = base * (0.5 + 0.5 * a);
      const t = mapped.length <= 2 ? 0.5 : (i - 1) / (mapped.length - 2);
      for (const [widthMult, alphaMult] of TRAIL_PASSES) {
        ctx.strokeStyle = trailRgba(t, a * alphaMult);
        ctx.lineWidth = width * widthMult;
        ctx.beginPath();
        ctx.moveTo(mapped[i - 1].x, mapped[i - 1].y);
        ctx.lineTo(mapped[i].x, mapped[i].y);
        ctx.stroke();
      }
    }
  }
}
