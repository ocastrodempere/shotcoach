import { describe, expect, it } from 'vitest';
import { BallDetector } from './ballDetection';
import type { RgbaFrame } from './cameraGuidance';
import type { RimEllipse } from './cameraGuidance';
import {
  BallTracker,
  analyseTrack,
  ellipseDistance,
  type TrackPoint,
} from './shotDetection';

type Rgb = [number, number, number];

const BG: Rgb = [24, 28, 36];
const ORANGE: Rgb = [230, 120, 40];
const W = 200;
const H = 112;
const RIM: RimEllipse = { cx: 0.5, cy: 0.4, rx: 0.08, ry: 0.02 };

function solidFrame(width: number, height: number, rgb: Rgb): RgbaFrame {
  const data = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    const p = i * 4;
    data[p] = rgb[0];
    data[p + 1] = rgb[1];
    data[p + 2] = rgb[2];
    data[p + 3] = 255;
  }
  return { width, height, data };
}

function frameWithSquare(
  base: RgbaFrame,
  cx: number,
  cy: number,
  half: number,
  rgb: Rgb,
): RgbaFrame {
  const data = new Uint8ClampedArray(base.data);
  const { width, height } = base;
  for (let y = cy - half; y <= cy + half; y++) {
    for (let x = cx - half; x <= cx + half; x++) {
      if (x < 0 || y < 0 || x >= width || y >= height) continue;
      const p = (y * width + x) * 4;
      data[p] = rgb[0];
      data[p + 1] = rgb[1];
      data[p + 2] = rgb[2];
      data[p + 3] = 255;
    }
  }
  return { width, height, data };
}

describe('BallDetector', () => {
  it('initialises its background on the first frame and reports nothing yet', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    const first = frameWithSquare(base, 60, 40, 1, ORANGE);
    expect(detector.detect(first)).toEqual([]);
  });

  it('finds a moving warm-orange blob and reports its normalised centroid', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    detector.detect(base);
    const moved = frameWithSquare(base, 80, 50, 1, ORANGE);
    const candidates = detector.detect(moved);
    expect(candidates).toHaveLength(1);
    expect(candidates[0].x).toBeCloseTo(80 / W, 3);
    expect(candidates[0].y).toBeCloseTo(50 / H, 3);
    expect(candidates[0].area).toBe(9);
  });

  it('ignores static orange objects such as the rim', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    const rimFrame = frameWithSquare(base, 100, 45, 1, ORANGE);
    detector.detect(rimFrame);
    expect(detector.detect(rimFrame)).toEqual([]);
  });

  it('ignores moving blobs that are not warm orange', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    detector.detect(base);
    const white = frameWithSquare(base, 80, 50, 1, [240, 240, 240]);
    expect(detector.detect(white)).toEqual([]);
    const skin = frameWithSquare(base, 80, 50, 1, [210, 160, 130]);
    expect(detector.detect(skin)).toEqual([]);
  });

  it('rejects orange blobs that are too large to be a ball', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    detector.detect(base);
    const huge = frameWithSquare(base, 100, 56, 5, ORANGE);
    expect(detector.detect(huge)).toEqual([]);
  });
});

describe('BallTracker', () => {
  const point = (x: number, y: number) => ({ x, y, area: 9 });

  it('follows a constant-velocity track and emits it once after the gap budget', () => {
    const tracker = new BallTracker({ gapMs: 200 });
    let finished: TrackPoint[] | null = null;
    for (let i = 0; i <= 5; i++) {
      const step = tracker.update([point(0.1 + i * 0.02, 0.5 + i * 0.03)], i * 33);
      expect(step.point).not.toBeNull();
      expect(step.finished).toBeNull();
    }
    const ended = tracker.update([], 5 * 33 + 201);
    finished = ended.finished;
    expect(finished).toHaveLength(6);
    expect(finished![0].x).toBeCloseTo(0.1, 5);
    expect(finished![5].y).toBeCloseTo(0.65, 5);
    expect(tracker.update([], 5 * 33 + 500).finished).toBeNull();
  });

  it('rejects candidates outside the motion gate', () => {
    const tracker = new BallTracker({ gapMs: 200 });
    tracker.update([point(0.2, 0.2)], 0);
    const outlier = tracker.update([point(0.8, 0.8)], 33);
    expect(outlier.point).toBeNull();
    const finished = tracker.update([], 300).finished;
    expect(finished).toHaveLength(1);
  });

  it('picks the largest candidate when no track is active', () => {
    const tracker = new BallTracker();
    const step = tracker.update([{ x: 0.2, y: 0.2, area: 4 }, { x: 0.6, y: 0.6, area: 20 }], 0);
    expect(step.point).toEqual({ t: 0, x: 0.6, y: 0.6 });
  });
});

function arcPoints(crossX: number): TrackPoint[] {
  const apexT = 0.4;
  const apexY = 0.15;
  const a = 2.5;
  const vx = 0.1;
  const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
  const x0 = crossX - vx * crossT;
  const points: TrackPoint[] = [];
  for (let k = 0; k <= 27; k++) {
    const tMs = (k * 1000) / 30;
    const t = tMs / 1000;
    points.push({
      t: tMs,
      x: x0 + vx * t,
      y: apexY + a * (t - apexT) ** 2,
    });
  }
  return points;
}

describe('ellipseDistance', () => {
  it('is 1 on the rim ellipse edge and 0 at the centre', () => {
    expect(ellipseDistance(RIM.cx, RIM.cy, RIM)).toBe(0);
    expect(ellipseDistance(RIM.cx + RIM.rx, RIM.cy, RIM)).toBeCloseTo(1, 6);
    expect(ellipseDistance(RIM.cx + RIM.rx, RIM.cy + RIM.ry, RIM)).toBeCloseTo(
      Math.SQRT2,
      6,
    );
  });
});

describe('analyseTrack', () => {
  it('classifies a descending arc through the rim as made', () => {
    const shot = analyseTrack(arcPoints(RIM.cx), RIM);
    expect(shot).not.toBeNull();
    expect(shot!.outcome).toBe('made');
    expect(shot!.rimDistance).toBeLessThanOrEqual(1);
    expect(Math.abs(shot!.rowOffset)).toBeLessThan(0.2);
    expect(shot!.tMs).toBeGreaterThan(600);
    expect(shot!.tMs).toBeLessThan(820);
  });

  it('classifies a descending arc hitting outside the rim as missed', () => {
    const shot = analyseTrack(arcPoints(RIM.cx + 1.5 * RIM.rx), RIM);
    expect(shot).not.toBeNull();
    expect(shot!.outcome).toBe('miss');
    expect(shot!.rimDistance).toBeGreaterThan(1);
    expect(shot!.rowOffset).toBeCloseTo(1.5, 1);
  });

  it('ignores a parabola far from the rim zone', () => {
    expect(analyseTrack(arcPoints(RIM.cx - 6 * RIM.rx), RIM)).toBeNull();
  });

  it('ignores flat trajectories, short tracks, and an uncalibrated rim', () => {
    const flat: TrackPoint[] = Array.from({ length: 20 }, (_, k) => ({
      t: (k * 1000) / 30,
      x: 0.4 + k * 0.002,
      y: 0.5 + k * 0.001,
    }));
    expect(analyseTrack(flat, RIM)).toBeNull();
    expect(analyseTrack(arcPoints(RIM.cx).slice(0, 4), RIM)).toBeNull();
    expect(analyseTrack(arcPoints(RIM.cx), null)).toBeNull();
    expect(analyseTrack(arcPoints(RIM.cx), { ...RIM, rx: 0 })).toBeNull();
  });

  it('ignores an arc whose rise is below the shot threshold', () => {
    const low: TrackPoint[] = Array.from({ length: 28 }, (_, k) => {
      const t = (k * 1000) / 30 / 1000;
      return { t: t * 1000, x: 0.45 + t * 0.1, y: 0.45 + 0.15 * (t - 0.4) ** 2 };
    });
    expect(analyseTrack(low, RIM)).toBeNull();
  });
});

describe('detector → tracker → classifier pipeline', () => {
  function runPipeline(crossX: number) {
    const detector = new BallDetector();
    const tracker = new BallTracker();
    const base = solidFrame(W, H, BG);
    const apexT = 0.4;
    const apexY = 0.15;
    const a = 2.5;
    const vx = 0.1;
    const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
    const x0 = crossX - vx * crossT;
    let finished: TrackPoint[] | null = null;

    for (let k = 0; k <= 27; k++) {
      const tMs = (k * 1000) / 30;
      const t = tMs / 1000;
      const x = x0 + vx * t;
      const y = apexY + a * (t - apexT) ** 2;
      const frame = frameWithSquare(base, Math.round(x * W), Math.round(y * H), 1, ORANGE);
      const step = tracker.update(detector.detect(frame), tMs);
      if (step.finished) finished = step.finished;
    }
    for (let k = 1; k <= 8; k++) {
      const step = tracker.update(detector.detect(base), 900 + k * 33);
      if (step.finished) finished = step.finished;
    }
    return finished ? analyseTrack(finished, RIM) : null;
  }

  it('detects and classifies a made shot from synthetic camera frames', () => {
    const shot = runPipeline(RIM.cx);
    expect(shot).not.toBeNull();
    expect(shot!.outcome).toBe('made');
  });

  it('detects and classifies a missed shot from synthetic camera frames', () => {
    const shot = runPipeline(RIM.cx + 1.5 * RIM.rx);
    expect(shot).not.toBeNull();
    expect(shot!.outcome).toBe('miss');
  });
});
