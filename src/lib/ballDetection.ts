import { isWarmOrangePixel, type RgbaFrame } from './cameraGuidance';

export interface BallCandidate {
  /** Normalised centroid of the blob, 0..1 of the analysis frame. */
  x: number;
  y: number;
  /** Blob area in analysis-frame pixels. */
  area: number;
}

export interface BallDetectorOptions {
  /** Background exponential adaptation per frame (0..1). */
  backgroundAlpha?: number;
  /** Sum of absolute RGB differences from the background that counts as motion. */
  motionThreshold?: number;
  /** Minimum fraction of a colour component that must also be moving. */
  minMotionFraction?: number;
}

const DEFAULT_ALPHA = 0.03;
const DEFAULT_MOTION_THRESHOLD = 40;
const DEFAULT_MIN_MOTION_FRACTION = 0.25;

/**
 * On-device ball detector tuned on the phone reference video: proportional
 * warm-orange colour gate (rejects brick, wood floor and skin) on connected
 * components, per-component motion fraction against a slowly adapting
 * background (static rim/net and slowly changing walls do not move), plus
 * size/aspect/fill limits. A person's close foreground blob is rejected by the
 * area cap; real ball blobs in the reference video are 8–54 px at 640×360.
 */
export class BallDetector {
  private readonly alpha: number;
  private readonly threshold: number;
  private readonly minMotionFraction: number;
  private background: Float32Array | null = null;
  private colorMask = new Uint8Array(0);
  private motionMask = new Uint8Array(0);
  private visited = new Uint8Array(0);
  private stack = new Int32Array(0);
  private width = 0;
  private height = 0;

  constructor(options: BallDetectorOptions = {}) {
    this.alpha = options.backgroundAlpha ?? DEFAULT_ALPHA;
    this.threshold = options.motionThreshold ?? DEFAULT_MOTION_THRESHOLD;
    this.minMotionFraction = options.minMotionFraction ?? DEFAULT_MIN_MOTION_FRACTION;
  }

  detect(frame: RgbaFrame): BallCandidate[] {
    const { width: w, height: h, data } = frame;
    if (w <= 0 || h <= 0 || data.length < w * h * 4) return [];
    this.ensureBuffers(w, h);
    const total = w * h;

    if (!this.background) {
      const bg = new Float32Array(total * 3);
      for (let i = 0; i < total; i++) {
        const p = i * 4;
        const q = i * 3;
        bg[q] = data[p];
        bg[q + 1] = data[p + 1];
        bg[q + 2] = data[p + 2];
      }
      this.background = bg;
      return [];
    }

    const bg = this.background;
    const colorMask = this.colorMask;
    const motionMask = this.motionMask;
    colorMask.fill(0);
    motionMask.fill(0);
    for (let i = 0; i < total; i++) {
      const p = i * 4;
      const r = data[p];
      const g = data[p + 1];
      const b = data[p + 2];
      const q = i * 3;
      if (isWarmOrangePixel(r, g, b)) {
        colorMask[i] = 1;
        const diff = Math.abs(r - bg[q]) + Math.abs(g - bg[q + 1]) + Math.abs(b - bg[q + 2]);
        if (diff >= this.threshold) motionMask[i] = 1;
      }
      bg[q] += (r - bg[q]) * this.alpha;
      bg[q + 1] += (g - bg[q + 1]) * this.alpha;
      bg[q + 2] += (b - bg[q + 2]) * this.alpha;
    }

    const visited = this.visited;
    visited.fill(0);
    const stack = this.stack;
    // At 640×360: minArea 8 px, maxArea 253 px (a close foreground person is larger).
    const minArea = Math.max(6, Math.round(total * 0.000035));
    const maxArea = Math.max(80, Math.round(total * 0.0011));
    const candidates: BallCandidate[] = [];

    for (let start = 0; start < total; start++) {
      if (!colorMask[start] || visited[start]) continue;
      let sp = 0;
      stack[sp++] = start;
      visited[start] = 1;
      let area = 0;
      let moving = 0;
      let minX = w;
      let maxX = -1;
      let minY = h;
      let maxY = -1;
      let sumX = 0;
      let sumY = 0;
      while (sp > 0) {
        const idx = stack[--sp];
        const x = idx % w;
        const y = (idx / w) | 0;
        area++;
        if (motionMask[idx]) moving++;
        sumX += x;
        sumY += y;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        if (x > 0 && colorMask[idx - 1] && !visited[idx - 1]) {
          visited[idx - 1] = 1;
          stack[sp++] = idx - 1;
        }
        if (x < w - 1 && colorMask[idx + 1] && !visited[idx + 1]) {
          visited[idx + 1] = 1;
          stack[sp++] = idx + 1;
        }
        if (y > 0 && colorMask[idx - w] && !visited[idx - w]) {
          visited[idx - w] = 1;
          stack[sp++] = idx - w;
        }
        if (y < h - 1 && colorMask[idx + w] && !visited[idx + w]) {
          visited[idx + w] = 1;
          stack[sp++] = idx + w;
        }
      }
      if (area < minArea || area > maxArea) continue;
      const bw = maxX - minX + 1;
      const bh = maxY - minY + 1;
      if (bw < 2 || bh < 2) continue;
      const aspect = bw / bh;
      const fill = area / (bw * bh);
      if (aspect < 0.35 || aspect > 2.8 || fill < 0.22) continue;
      if (moving / area < this.minMotionFraction) continue;
      candidates.push({ x: sumX / area / w, y: sumY / area / h, area });
    }
    return candidates;
  }

  private ensureBuffers(w: number, h: number): void {
    if (this.width === w && this.height === h) return;
    this.width = w;
    this.height = h;
    this.background = null;
    this.colorMask = new Uint8Array(w * h);
    this.motionMask = new Uint8Array(w * h);
    this.visited = new Uint8Array(w * h);
    this.stack = new Int32Array(w * h);
  }
}
