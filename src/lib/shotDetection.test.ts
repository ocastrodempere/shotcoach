import { describe, expect, it } from 'vitest';
import { BallDetector } from './ballDetection';
import type { RgbaFrame } from './cameraGuidance';
import type { RimEllipse } from './cameraGuidance';
import {
  BallTracker,
  LiveShotTracker,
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

  it('accepts a desaturated ball colour learned from calibration', () => {
    const base = solidFrame(W, H, BG);
    const dull: Rgb = [185, 140, 100]; // fails the warm-orange gate
    const plain = new BallDetector();
    plain.detect(base);
    expect(plain.detect(frameWithSquare(base, 80, 50, 1, dull))).toEqual([]);

    const learned = new BallDetector({ ballColor: { r: 185, g: 140, b: 100 } });
    learned.detect(base);
    const candidates = learned.detect(frameWithSquare(base, 80, 50, 1, dull));
    expect(candidates).toHaveLength(1);
    expect(candidates[0].x).toBeCloseTo(80 / W, 2);

    // A far colour still does not pass.
    const grey = new BallDetector({ ballColor: { r: 185, g: 140, b: 100 } });
    grey.detect(base);
    expect(grey.detect(frameWithSquare(base, 80, 50, 1, [90, 90, 90]))).toEqual([]);
  });

  it('flags a large foreground occlusion and freezes the background', () => {
    const detector = new BallDetector();
    const base = solidFrame(W, H, BG);
    detector.detect(base);
    // A white rectangle covering ~29% of the frame (a passer-by close to the lens).
    const occluded = frameWithSquare(base, W / 2, H / 2, 40, [240, 240, 240]);
    for (let i = 0; i < 10; i++) expect(detector.detect(occluded)).toEqual([]);
    expect(detector.lastFrameOccluded).toBe(true);

    // Background was frozen: returning to the original scene is clean again,
    // and a small orange ball is detected immediately.
    expect(detector.detect(base)).toEqual([]);
    expect(detector.lastFrameOccluded).toBe(false);
    const withBall = frameWithSquare(base, 80, 50, 1, ORANGE);
    const candidates = detector.detect(withBall);
    expect(candidates).toHaveLength(1);
    expect(detector.lastFrameOccluded).toBe(false);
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

  it('classifies a front-rim bounce as missed even though it crosses near centre', () => {
    // Ball crosses the rim row near centre, hits the front rim and exits
    // back toward the shooter (x decreasing past the net-exit depth).
    const rim = { cx: 0.5, cy: 0.4, rx: 0.02, ry: 0.01 };
    const bounce: TrackPoint[] = [
      [0, 0.3, 0.62],
      [100, 0.37, 0.46],
      [200, 0.43, 0.33],
      [300, 0.47, 0.25],
      [400, 0.495, 0.245],
      [500, 0.52, 0.3],
      [600, 0.535, 0.38],
      [650, 0.515, 0.395],
      [700, 0.5, 0.42],
      [750, 0.5, 0.44],
      [800, 0.47, 0.52],
      [900, 0.44, 0.58],
    ].map(([t, x, y]) => ({ t: t as number, x: x as number, y: y as number }));
    const shot = analyseTrack(bounce, rim);
    expect(shot).not.toBeNull();
    expect(shot!.outcome).toBe('miss');

    // Same flight dropping through the net keeps moving forward at the rim.
    const through = bounce.map((p, i) => (i >= 6 ? { ...p, x: 0.512 } : p));
    expect(analyseTrack(through, rim)?.outcome).toBe('made');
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

describe('LiveShotTracker multi-ball robustness', () => {
  const cand = (x: number, y: number) => ({ x, y, area: 20 });

  it('stitches a flight split by an 800 ms occlusion', () => {
    const tracker = new LiveShotTracker(RIM, { gapMs: 300, stitch: true });
    const shots: string[] = [];
    const pre = arcPoints(RIM.cx).filter((p) => p.t <= 400);
    for (let t = 0; t <= 1400; t += 33) {
      const p = pre.find((q) => Math.abs(q.t - t) < 17);
      const post =
        t >= 1200
          ? [
              { t: 1200, x: 0.52, y: 0.55 },
              { t: 1333, x: 0.525, y: 0.68 },
              { t: 1466, x: 0.53, y: 0.85 },
            ].find((q) => Math.abs(q.t - t) < 17)
          : undefined;
      const point = p ?? post;
      const shot = tracker.update(point ? [cand(point.x, point.y)] : [], t);
      if (shot) shots.push(shot.outcome);
    }
    for (let k = 1; k <= 8; k++) {
      const shot = tracker.update([], 1500 + k * 200);
      if (shot) shots.push(shot.outcome);
    }
    expect(shots).toEqual(['made']);
  });

  it('evicts junk static tracks to admit a real flight when slots are full', () => {
    const tracker = new LiveShotTracker(RIM, { gapMs: 300, maxTracks: 4 });
    const junk = [
      [0.1, 0.2],
      [0.2, 0.2],
      [0.3, 0.25],
      [0.15, 0.3],
    ] as const;
    for (let k = 0; k < 10; k++) {
      tracker.update(junk.map(([x, y]) => cand(x, y)), k * 33);
    }
    const shots: string[] = [];
    for (const p of arcPoints(RIM.cx)) {
      const shot = tracker.update([cand(p.x, p.y)], 330 + p.t);
      if (shot) shots.push(shot.outcome);
    }
    for (let k = 1; k <= 8; k++) {
      const shot = tracker.update([], 1500 + k * 200);
      if (shot) shots.push(shot.outcome);
    }
    expect(shots).toEqual(['made']);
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
