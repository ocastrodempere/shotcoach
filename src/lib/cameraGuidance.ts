// Camera-placement guidance: stability + hoop detection over downscaled video frames.
// Pure functions over RGBA pixels so they stay testable without a camera.
// shortcut: the hoop detector is a colour/shape heuristic (orange rim ring + bright
// backboard support), not a trained model. It can miss on harsh backlight or exotic
// rim colours; the UI keeps a manual override for exactly that case. Upgrade path:
// swap detectHoop for a trained detector and keep the trackers/gate unchanged.

export interface RgbaFrame {
  width: number;
  height: number;
  data: ArrayLike<number>;
}

export interface RimEllipse {
  /** Normalised frame coordinates, 0..1. */
  cx: number;
  cy: number;
  rx: number;
  ry: number;
}

export interface HoopBox {
  /** Normalised top-left corner, 0..1. */
  x: number;
  y: number;
  /** Normalised size, 0..1. */
  width: number;
  height: number;
  score: number;
  /** Outer rim ellipse captured for make/miss geometry. */
  rim?: RimEllipse;
}

export interface CoverRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Maps a normalised frame box to % coordinates inside an object-fit: cover container. */
export function toCoverRect(
  box: HoopBox,
  containerW: number,
  containerH: number,
  videoW: number,
  videoH: number,
): CoverRect {
  const scale = Math.max(containerW / videoW, containerH / videoH);
  const displayedW = videoW * scale;
  const displayedH = videoH * scale;
  const offsetX = (containerW - displayedW) / 2;
  const offsetY = (containerH - displayedH) / 2;
  return {
    left: ((offsetX + box.x * displayedW) / containerW) * 100,
    top: ((offsetY + box.y * displayedH) / containerH) * 100,
    width: ((box.width * displayedW) / containerW) * 100,
    height: ((box.height * displayedH) / containerH) * 100,
  };
}

export interface LightStability {
  stable: boolean;
  mean: number;
  range: number;
}

/**
 * Judge lighting stability from per-sample mean luminance: floodlight/LED
 * flicker and auto-exposure hunting show up as a wide range over ~2 s.
 */
export function estimateLightStability(means: readonly number[]): LightStability {
  if (means.length === 0) return { stable: false, mean: 0, range: 0 };
  let min = Infinity;
  let max = -Infinity;
  let sum = 0;
  for (const m of means) {
    if (m < min) min = m;
    if (m > max) max = m;
    sum += m;
  }
  const range = max - min;
  return { stable: means.length >= 8 && range <= 14, mean: sum / means.length, range };
}

export function toGrayscale(frame: RgbaFrame): Float32Array {
  const { width, height, data } = frame;
  const out = new Float32Array(width * height);
  for (let i = 0; i < width * height; i++) {
    const p = i * 4;
    out[i] = 0.299 * data[p] + 0.587 * data[p + 1] + 0.114 * data[p + 2];
  }
  return out;
}

/**
 * Warm orange/red paint or ball leather. Proportional gates reject brick,
 * terracotta walls, wood floor and skin that the old absolute thresholds let
 * through on real footage.
 */
export function isWarmOrangePixel(r: number, g: number, b: number): boolean {
  return r > 110 && r - g > 0.38 * r && r - b > 0.6 * r;
}

/** Orange/red rim paint. The blue-channel cap rejects skin and wood floor. */
export function isRimPixel(r: number, g: number, b: number): boolean {
  return isWarmOrangePixel(r, g, b);
}

function isBoardPixel(r: number, g: number, b: number): boolean {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  // Bright, nearly neutral backboard/glass; beige brick walls must not count.
  return min >= 165 && max - min <= 35;
}

/** Maps a pointer position inside an object-fit: cover container back to normalised frame coordinates. */
export function toCoverPoint(
  px: number,
  py: number,
  containerW: number,
  containerH: number,
  videoW: number,
  videoH: number,
): { x: number; y: number } {
  if (containerW <= 0 || containerH <= 0 || videoW <= 0 || videoH <= 0) {
    return { x: 0, y: 0 };
  }
  const scale = Math.max(containerW / videoW, containerH / videoH);
  const displayedW = videoW * scale;
  const displayedH = videoH * scale;
  const offsetX = (containerW - displayedW) / 2;
  const offsetY = (containerH - displayedH) / 2;
  return {
    x: clamp01((px - offsetX) / displayedW),
    y: clamp01((py - offsetY) / displayedH),
  };
}

/**
 * Build a rim ellipse from two taps on the setup preview: the rim centre and
 * a point on the rim edge (horizontal radius). A rim seen from the side is
 * about a quarter as tall as it is wide in pixels, so ry follows from rx and
 * the video aspect ratio. Used when automatic hoop detection fails on real
 * footage (e.g. small or washed-out rims).
 */
export function rimFromTwoTaps(
  center: { x: number; y: number },
  edge: { x: number; y: number },
  videoAspect: number,
): RimEllipse {
  const aspect = videoAspect > 0 ? videoAspect : 16 / 9;
  const rx = Math.max(0.004, Math.abs(edge.x - center.x));
  const ry = Math.max(0.003, rx * aspect * 0.25);
  return { cx: clamp01(center.x), cy: clamp01(center.y), rx, ry };
}

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

/**
 * Refine a rim ellipse from one real shot (e.g. a free throw taken during
 * setup): the ball's x position where it crosses the rim row, expressed by
 * the classifier as rowOffset in rim-rx units, is where the rim centre must
 * be — auto-detected rims are often biased sideways by the backboard mount
 * merging into the ring component. Shots that passed far from the rim
 * (|rowOffset| > 3.2) carry no usable centre information and are ignored.
 */
export function refineRimCx(
  rim: RimEllipse,
  shot: { rowOffset: number },
): RimEllipse {
  if (!Number.isFinite(shot.rowOffset) || Math.abs(shot.rowOffset) > 3.2) return rim;
  return { ...rim, cx: clamp01(rim.cx + shot.rowOffset * rim.rx) };
}

const SCORE_THRESHOLD = 0.52;

export function detectHoop(frame: RgbaFrame): HoopBox | null {
  const { width: w, height: h, data } = frame;
  const mask = new Uint8Array(w * h);
  for (let i = 0; i < w * h; i++) {
    const p = i * 4;
    if (isRimPixel(data[p], data[p + 1], data[p + 2])) mask[i] = 1;
  }

  const visited = new Uint8Array(w * h);
  const stack = new Int32Array(w * h);
  let best: HoopBox | null = null;

  for (let start = 0; start < w * h; start++) {
    if (!mask[start] || visited[start]) continue;
    let sp = 0;
    stack[sp++] = start;
    visited[start] = 1;
    let count = 0;
    let minX = w, maxX = -1, minY = h, maxY = -1;
    while (sp > 0) {
      const idx = stack[--sp];
      const x = idx % w;
      const y = (idx / w) | 0;
      count++;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (x > 0 && mask[idx - 1] && !visited[idx - 1]) { visited[idx - 1] = 1; stack[sp++] = idx - 1; }
      if (x < w - 1 && mask[idx + 1] && !visited[idx + 1]) { visited[idx + 1] = 1; stack[sp++] = idx + 1; }
      if (y > 0 && mask[idx - w] && !visited[idx - w]) { visited[idx - w] = 1; stack[sp++] = idx - w; }
      if (y < h - 1 && mask[idx + w] && !visited[idx + w]) { visited[idx + w] = 1; stack[sp++] = idx + w; }
    }

    const bw = maxX - minX + 1;
    const bh = maxY - minY + 1;
    const wn = bw / w;
    const hn = bh / h;
    const aspect = bw / bh;
    const fill = count / (bw * bh);
    const cyNorm = (minY + maxY) / 2 / h;

    if (count < 8 || wn < 0.008 || wn > 0.4 || hn < 0.004 || hn > 0.18) continue;
    if (aspect < 1.2 || aspect > 9 || fill < 0.08 || fill > 0.85) continue;
    // A large blob that is not shallow cannot be a rim ring from any normal
    // court-level setup view (ball racks, lit windows): reject outright
    // instead of letting board-brightness points out-score the real rim.
    if (wn > 0.09 && aspect < 2) continue;
    if (cyNorm < 0.03 || cyNorm > 0.8) continue;

    const cx = (minX + maxX) / 2;
    const boardSupport = brightFractionAbove(data, w, cx, minY, bw);

    // Aspect centre 2.6 (a rim seen from a low camera is a shallow ellipse,
    // not 4:1 in pixels).
    const aspectQ = clamp01(1 - Math.abs(Math.log2(aspect / 2.6)) / 1.5);
    const fillQ = fill >= 0.12 && fill <= 0.65 ? 1 : clamp01(fill < 0.12 ? fill / 0.12 : 1 - (fill - 0.65) / 0.35);
    const shapeQ = 0.65 * aspectQ + 0.35 * fillQ;
    const sizeQ = wn >= 0.04 && wn <= 0.32 ? 1 : clamp01(wn < 0.04 ? wn / 0.04 : 1 - (wn - 0.32) / 0.1);
    const score = 0.5 * shapeQ + 0.2 * sizeQ + 0.3 * clamp01(boardSupport / 0.25);
    if (score < SCORE_THRESHOLD) continue;

    const padX = bw * 0.08;
    const padY = bh * 0.3;
    const boxW = (bw + padX * 2) / w;
    const boxH = (bh + padY * 2) / h;
    const rim: RimEllipse = {
      cx: (minX + maxX) / 2 / w,
      cy: (minY + maxY) / 2 / h,
      rx: Math.max(maxX - minX, 1) / (2 * w),
      ry: Math.max(maxY - minY, 1) / (2 * h),
    };
    const box: HoopBox = {
      x: Math.min(Math.max((minX - padX) / w, 0), 1 - boxW),
      y: Math.min(Math.max((minY - padY) / h, 0), 1 - boxH),
      width: boxW,
      height: boxH,
      score,
      rim,
    };
    if (!best || box.score > best.score) best = box;
  }
  return best;
}

function brightFractionAbove(data: ArrayLike<number>, w: number, cx: number, rimTop: number, rimWidthPx: number): number {
  const x0 = Math.max(0, Math.floor(cx - rimWidthPx * 1.5));
  const x1 = Math.min(w - 1, Math.ceil(cx + rimWidthPx * 1.5));
  const y0 = Math.max(0, Math.floor(rimTop - rimWidthPx * 0.9));
  const y1 = rimTop - 1;
  if (x1 <= x0 || y1 < y0) return 0;
  let bright = 0;
  let total = 0;
  for (let y = y0; y <= y1; y++) {
    for (let x = x0; x <= x1; x++) {
      const p = (y * w + x) * 4;
      total++;
      if (isBoardPixel(data[p], data[p + 1], data[p + 2])) bright++;
    }
  }
  return total === 0 ? 0 : bright / total;
}

const SEARCH_RADIUS = 3;
const PATCH = 12;
const PATCH_STEP = 24;
const MIN_VALID_PATCHES = 6;
const MIN_PATCH_VARIANCE = 25;
const MAX_PATCH_SAD = 18;

/**
 * Median global displacement (px) between two grayscale frames, via block matching
 * on a coarse grid. The median makes moving subjects (the shooter) outliers instead
 * of signal. Returns Infinity when there is not enough trackable texture.
 */
export function estimateShift(prev: Float32Array, curr: Float32Array, width: number, height: number): number {
  if (prev.length !== curr.length || prev.length !== width * height) return Infinity;
  const dxs: number[] = [];
  const dys: number[] = [];

  for (let py = SEARCH_RADIUS; py + PATCH + SEARCH_RADIUS <= height; py += PATCH_STEP) {
    for (let px = SEARCH_RADIUS; px + PATCH + SEARCH_RADIUS <= width; px += PATCH_STEP) {
      let mean = 0;
      for (let y = 0; y < PATCH; y++) {
        for (let x = 0; x < PATCH; x++) mean += prev[(py + y) * width + px + x];
      }
      mean /= PATCH * PATCH;
      let variance = 0;
      for (let y = 0; y < PATCH; y++) {
        for (let x = 0; x < PATCH; x++) {
          const d = prev[(py + y) * width + px + x] - mean;
          variance += d * d;
        }
      }
      if (variance / (PATCH * PATCH) < MIN_PATCH_VARIANCE) continue;

      let bestSad = Infinity;
      let bestDx = 0;
      let bestDy = 0;
      for (let dy = -SEARCH_RADIUS; dy <= SEARCH_RADIUS; dy++) {
        for (let dx = -SEARCH_RADIUS; dx <= SEARCH_RADIUS; dx++) {
          let sad = 0;
          for (let y = 0; y < PATCH; y++) {
            const prevRow = (py + y) * width + px;
            const currRow = (py + dy + y) * width + px + dx;
            for (let x = 0; x < PATCH; x++) sad += Math.abs(prev[prevRow + x] - curr[currRow + x]);
          }
          sad /= PATCH * PATCH;
          if (sad < bestSad) {
            bestSad = sad;
            bestDx = dx;
            bestDy = dy;
          }
        }
      }
      if (bestSad <= MAX_PATCH_SAD) {
        dxs.push(bestDx);
        dys.push(bestDy);
      }
    }
  }

  if (dxs.length < MIN_VALID_PATCHES) return Infinity;
  return Math.hypot(median(dxs), median(dys));
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length >> 1;
  return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
}

/** Stable only while the shift stays under the threshold for the whole required window. */
export class StabilityTracker {
  private since: number | null = null;
  private stable = false;

  constructor(
    private readonly requiredMs = 2000,
    private readonly thresholdPx = 0.75,
  ) {}

  get isStable(): boolean {
    return this.stable;
  }

  update(magnitudePx: number, nowMs: number): boolean {
    if (!Number.isFinite(magnitudePx) || magnitudePx > this.thresholdPx) {
      this.since = null;
      this.stable = false;
      return false;
    }
    if (this.since === null) this.since = nowMs;
    this.stable = nowMs - this.since >= this.requiredMs;
    return this.stable;
  }

  progressAt(nowMs: number): number {
    if (this.stable) return 1;
    if (this.since === null) return 0;
    return clamp01((nowMs - this.since) / this.requiredMs);
  }

  reset(): void {
    this.since = null;
    this.stable = false;
  }
}

/** Confirms a hoop only after it persists in (roughly) the same place for N samples. */
export class HoopTracker {
  private streak = 0;
  private last: HoopBox | null = null;
  private misses = 0;

  constructor(
    private readonly requiredSamples = 5,
    private readonly tolerance = 0.06,
    private readonly maxMisses = 0,
  ) {}

  update(candidate: HoopBox | null): HoopBox | null {
    if (!candidate) {
      this.misses++;
      if (this.misses <= this.maxMisses && this.last) {
        return this.streak >= this.requiredSamples ? { ...this.last } : null;
      }
      this.streak = 0;
      this.last = null;
      this.misses = 0;
      return null;
    }
    this.misses = 0;
    if (this.last && centerDistance(this.last, candidate) <= this.tolerance) {
      this.streak++;
      this.last = {
        x: ema(this.last.x, candidate.x),
        y: ema(this.last.y, candidate.y),
        width: ema(this.last.width, candidate.width),
        height: ema(this.last.height, candidate.height),
        score: candidate.score,
        rim: emaRim(this.last.rim, candidate.rim),
      };
    } else {
      this.streak = 1;
      this.last = { ...candidate };
    }
    return this.streak >= this.requiredSamples ? { ...this.last } : null;
  }

  reset(): void {
    this.streak = 0;
    this.last = null;
    this.misses = 0;
  }
}

function centerDistance(a: HoopBox, b: HoopBox): number {
  const dx = a.x + a.width / 2 - (b.x + b.width / 2);
  const dy = a.y + a.height / 2 - (b.y + b.height / 2);
  return Math.hypot(dx, dy);
}

const ema = (prev: number, next: number) => prev + (next - prev) * 0.5;

function emaRim(prev: RimEllipse | undefined, next: RimEllipse | undefined): RimEllipse | undefined {
  if (!prev || !next) return next ?? prev;
  return {
    cx: ema(prev.cx, next.cx),
    cy: ema(prev.cy, next.cy),
    rx: ema(prev.rx, next.rx),
    ry: ema(prev.ry, next.ry),
  };
}
