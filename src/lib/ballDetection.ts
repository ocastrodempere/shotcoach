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
}

const DEFAULT_ALPHA = 0.03;
const DEFAULT_MOTION_THRESHOLD = 70;

/**
 * Mobile-sized ball detector (v0): motion against a running background plus
 * warm-orange colour gate plus tiny-blob filters. The static rim and orange
 * parquet are rejected because they do not move; a trained single-class ball
 * model can replace this class without touching tracking or shot geometry.
 */
export class BallDetector {
  private readonly alpha: number;
  private readonly threshold: number;
  private background: Float32Array | null = null;
  private mask = new Uint8Array(0);
  private visited = new Uint8Array(0);
  private stack = new Int32Array(0);
  private width = 0;
  private height = 0;

  constructor(options: BallDetectorOptions = {}) {
    this.alpha = options.backgroundAlpha ?? DEFAULT_ALPHA;
    this.threshold = options.motionThreshold ?? DEFAULT_MOTION_THRESHOLD;
  }

  detect(frame: RgbaFrame): BallCandidate[] {
    const { width: w, height: h, data } = frame;
    if (w <= 0 || h <= 0 || data.length < w * h * 4) return [];
    this.ensureBuffers(w, h);

    if (!this.background) {
      const bg = new Float32Array(w * h * 3);
      for (let i = 0; i < w * h; i++) {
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
    const mask = this.mask;
    mask.fill(0);
    for (let i = 0; i < w * h; i++) {
      const p = i * 4;
      const r = data[p];
      const g = data[p + 1];
      const b = data[p + 2];
      const q = i * 3;
      if (isWarmOrangePixel(r, g, b)) {
        const diff = Math.abs(r - bg[q]) + Math.abs(g - bg[q + 1]) + Math.abs(b - bg[q + 2]);
        if (diff >= this.threshold) mask[i] = 1;
      }
      bg[q] += (r - bg[q]) * this.alpha;
      bg[q + 1] += (g - bg[q + 1]) * this.alpha;
      bg[q + 2] += (b - bg[q + 2]) * this.alpha;
    }

    const visited = this.visited;
    visited.fill(0);
    const stack = this.stack;
    const total = w * h;
    const minArea = Math.max(3, Math.round(total * 0.00004));
    const maxArea = Math.max(40, Math.round(total * 0.003));
    const candidates: BallCandidate[] = [];

    for (let start = 0; start < total; start++) {
      if (!mask[start] || visited[start]) continue;
      let sp = 0;
      stack[sp++] = start;
      visited[start] = 1;
      let area = 0;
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
        sumX += x;
        sumY += y;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
        if (x > 0 && mask[idx - 1] && !visited[idx - 1]) {
          visited[idx - 1] = 1;
          stack[sp++] = idx - 1;
        }
        if (x < w - 1 && mask[idx + 1] && !visited[idx + 1]) {
          visited[idx + 1] = 1;
          stack[sp++] = idx + 1;
        }
        if (y > 0 && mask[idx - w] && !visited[idx - w]) {
          visited[idx - w] = 1;
          stack[sp++] = idx - w;
        }
        if (y < h - 1 && mask[idx + w] && !visited[idx + w]) {
          visited[idx + w] = 1;
          stack[sp++] = idx + w;
        }
      }
      if (area < minArea || area > maxArea) continue;
      const bw = maxX - minX + 1;
      const bh = maxY - minY + 1;
      const aspect = bw / bh;
      const fill = area / (bw * bh);
      if (aspect < 0.4 || aspect > 2.5 || fill < 0.25) continue;
      candidates.push({ x: sumX / area / w, y: sumY / area / h, area });
    }
    return candidates;
  }

  private ensureBuffers(w: number, h: number): void {
    if (this.width === w && this.height === h) return;
    this.width = w;
    this.height = h;
    this.background = null;
    this.mask = new Uint8Array(w * h);
    this.visited = new Uint8Array(w * h);
    this.stack = new Int32Array(w * h);
  }
}
