import { describe, expect, it } from 'vitest';
import {
  HoopTracker,
  StabilityTracker,
  detectHoop,
  estimateLightStability,
  estimateShift,
  refineRimCx,
  isRimPixel,
  isWarmOrangePixel,
  rimFromTwoTaps,
  toCoverPoint,
  toCoverRect,
  toGrayscale,
  type HoopBox,
  type RgbaFrame,
} from './cameraGuidance';

const W = 320;
const H = 180;

const RIM: [number, number, number] = [228, 116, 32];

function makeFrame(paint: (x: number, y: number) => [number, number, number] | null): RgbaFrame {
  const data = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const rgb = paint(x, y) ?? [24, 28, 36];
      const i = (y * W + x) * 4;
      data[i] = rgb[0];
      data[i + 1] = rgb[1];
      data[i + 2] = rgb[2];
      data[i + 3] = 255;
    }
  }
  return { width: W, height: H, data };
}

/** Orange ellipse ring like a rim seen from the side: outer 96x24, inner hollow. */
function rimPaint(cx: number, cy: number) {
  return (x: number, y: number): [number, number, number] | null => {
    const dx = (x - cx) / 48;
    const dy = (y - cy) / 12;
    const d = dx * dx + dy * dy;
    return d <= 1 && d >= 0.35 ? RIM : null;
  };
}

const rim = rimPaint(190, 60);

describe('isRimPixel', () => {
  it('accepts orange rim paint', () => {
    expect(isRimPixel(...RIM)).toBe(true);
  });

  it('rejects skin, wood floor and white board', () => {
    expect(isRimPixel(210, 160, 130)).toBe(false);
    expect(isRimPixel(184, 132, 84)).toBe(false);
    expect(isRimPixel(240, 240, 238)).toBe(false);
  });

  it('rejects terracotta brick and terracotta paint that fooled absolute thresholds', () => {
    expect(isWarmOrangePixel(196, 136, 84)).toBe(false);
    expect(isWarmOrangePixel(170, 105, 70)).toBe(false);
    expect(isWarmOrangePixel(228, 116, 32)).toBe(true);
    expect(isWarmOrangePixel(230, 120, 40)).toBe(true);
  });
});

describe('estimateLightStability', () => {
  it('accepts a steady luminance series', () => {
    const r = estimateLightStability(Array.from({ length: 20 }, (_, i) => 100 + (i % 3)));
    expect(r.stable).toBe(true);
    expect(r.mean).toBeGreaterThan(99);
  });

  it('rejects flickering luminance', () => {
    const r = estimateLightStability(Array.from({ length: 20 }, (_, i) => (i % 2 ? 150 : 85)));
    expect(r.stable).toBe(false);
  });

  it('needs a minimum number of samples', () => {
    expect(estimateLightStability([100, 100, 100]).stable).toBe(false);
  });
});

describe('detectHoop', () => {
  it('finds an orange rim ring', () => {
    const box = detectHoop(makeFrame(rim));
    expect(box).not.toBeNull();
    const cx = box!.x + box!.width / 2;
    const cy = box!.y + box!.height / 2;
    expect(cx).toBeCloseTo(190 / W, 1);
    expect(cy).toBeCloseTo(60 / H, 1);
  });

  it('finds the rim with a bright backboard above it', () => {
    const board = (x: number, y: number): [number, number, number] | null =>
      x >= 100 && x <= 280 && y >= 8 && y < 58 ? [238, 240, 242] : null;
    const frame = makeFrame((x, y) => board(x, y) ?? rim(x, y));
    expect(detectHoop(frame)).not.toBeNull();
  });

  it('rejects a round orange ball', () => {
    const ball = (x: number, y: number): [number, number, number] | null => {
      const dx = x - 160;
      const dy = y - 90;
      return dx * dx + dy * dy <= 30 * 30 ? RIM : null;
    };
    expect(detectHoop(makeFrame(ball))).toBeNull();
  });

  it('rejects an orange square painted on a board', () => {
    const square = (x: number, y: number): [number, number, number] | null =>
      x >= 150 && x <= 190 && y >= 40 && y <= 80 ? RIM : null;
    expect(detectHoop(makeFrame(square))).toBeNull();
  });

  it('returns null on an empty scene', () => {
    expect(detectHoop(makeFrame(() => null))).toBeNull();
  });

  it('rejects a wide tall orange grid like a ball rack', () => {
    const rack = (x: number, y: number): [number, number, number] | null =>
      x >= 100 && x < 172 && y >= 60 && y < 108 && (Math.floor(x / 9) + Math.floor(y / 9)) % 2 === 0
        ? RIM
        : null;
    expect(detectHoop(makeFrame(rack))).toBeNull();
  });

  it('rejects a wide terracotta brick-like band and beige wall', () => {
    const brick = (x: number, y: number): [number, number, number] | null =>
      x >= 40 && x <= 200 && y >= 30 && y <= 75 ? [190, 120, 80] : null;
    expect(detectHoop(makeFrame(brick))).toBeNull();
  });
});

describe('refineRimCx', () => {
  const rim = { cx: 0.447, cy: 0.343, rx: 0.0156, ry: 0.0097 };

  it('moves the centre to the crossing point of a real shot', () => {
    // Auto-detected rim biased +0.04 right by the backboard mount; the shot
    // crossed the rim row 2.6 radii left of the biased centre.
    const refined = refineRimCx(rim, { rowOffset: -2.6 });
    expect(refined.cx).toBeCloseTo(0.447 - 2.6 * 0.0156, 6);
    expect(refined.cy).toBe(rim.cy);
  });

  it('ignores shots that passed far from the rim', () => {
    expect(refineRimCx(rim, { rowOffset: 4.5 })).toBe(rim);
    expect(refineRimCx(rim, { rowOffset: Number.NaN })).toBe(rim);
  });
});

describe('rim calibration ellipse', () => {
  it('captures the rim centre and semi-axes in normalised frame coordinates', () => {
    const box = detectHoop(makeFrame(rim));
    expect(box?.rim).toBeDefined();
    expect(box!.rim!.cx).toBeCloseTo(190 / W, 2);
    expect(box!.rim!.cy).toBeCloseTo(60 / H, 2);
    expect(box!.rim!.rx).toBeCloseTo(48 / W, 2);
    expect(box!.rim!.ry).toBeCloseTo(12 / H, 2);
  });

  it('keeps and smooths the rim ellipse while the hoop is tracked', () => {
    const base: HoopBox = {
      x: 0.4,
      y: 0.3,
      width: 0.3,
      height: 0.13,
      score: 0.8,
      rim: { cx: 0.5, cy: 0.33, rx: 0.15, ry: 0.0667 },
    };
    const tracker = new HoopTracker(2);
    tracker.update(base);
    const confirmed = tracker.update({ ...base, rim: { ...base.rim!, cx: 0.52 } });
    expect(confirmed?.rim?.cx).toBeCloseTo(0.51, 5);
    expect(confirmed?.rim?.rx).toBeCloseTo(0.15, 5);
  });
});

function hashGray(x: number, y: number): number {
  let h = (x * 374761393 + y * 668265263) | 0;
  h = (h ^ (h >> 13)) * 1274126177;
  return ((h ^ (h >> 16)) >>> 0) % 256;
}

function grayFrame(shiftX: number, shiftY: number): Float32Array {
  const out = new Float32Array(W * H);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      out[y * W + x] = hashGray(x - shiftX, y - shiftY);
    }
  }
  return out;
}

describe('estimateShift', () => {
  it('is zero for identical frames', () => {
    const a = grayFrame(0, 0);
    expect(estimateShift(a, a, W, H)).toBeLessThan(0.5);
  });

  it('recovers a 2,-1 px camera shift', () => {
    const magnitude = estimateShift(grayFrame(0, 0), grayFrame(2, -1), W, H);
    expect(magnitude).toBeGreaterThan(1.6);
    expect(magnitude).toBeLessThan(2.8);
  });

  it('reports Infinity when the scene has no trackable texture', () => {
    const flat = new Float32Array(W * H).fill(128);
    expect(estimateShift(flat, flat, W, H)).toBe(Infinity);
  });
});

describe('toGrayscale', () => {
  it('computes luminance', () => {
    const frame: RgbaFrame = { width: 1, height: 1, data: new Uint8ClampedArray([255, 0, 0, 255]) };
    expect(toGrayscale(frame)[0]).toBeCloseTo(0.299 * 255, 0);
  });
});

describe('StabilityTracker', () => {
  it('needs the threshold held for the full required time', () => {
    const tracker = new StabilityTracker(2000, 0.75);
    expect(tracker.update(0.2, 1000)).toBe(false);
    expect(tracker.update(0.2, 2999)).toBe(false);
    expect(tracker.update(0.2, 3000)).toBe(true);
    expect(tracker.progressAt(3000)).toBe(1);
  });

  it('resets on a movement spike', () => {
    const tracker = new StabilityTracker(2000, 0.75);
    tracker.update(0.2, 0);
    expect(tracker.update(3, 1000)).toBe(false);
    expect(tracker.update(0.2, 2000)).toBe(false);
    expect(tracker.update(0.2, 3999)).toBe(false);
    expect(tracker.update(0.2, 4000)).toBe(true);
  });

  it('treats unknown magnitude as unstable', () => {
    const tracker = new StabilityTracker(2000, 0.75);
    expect(tracker.update(Infinity, 0)).toBe(false);
    expect(tracker.progressAt(5000)).toBe(0);
  });
});

describe('HoopTracker', () => {
  const box: HoopBox = { x: 0.4, y: 0.3, width: 0.3, height: 0.13, score: 0.8 };

  it('confirms after the required consecutive samples', () => {
    const tracker = new HoopTracker(5);
    for (let i = 0; i < 4; i++) expect(tracker.update(box)).toBeNull();
    expect(tracker.update(box)).not.toBeNull();
  });

  it('resets the streak on a missing candidate', () => {
    const tracker = new HoopTracker(3);
    tracker.update(box);
    tracker.update(box);
    expect(tracker.update(null)).toBeNull();
    expect(tracker.update(box)).toBeNull();
    expect(tracker.update(box)).toBeNull();
    expect(tracker.update(box)).not.toBeNull();
  });

  it('resets when the candidate jumps to a new place', () => {
    const tracker = new HoopTracker(3);
    tracker.update(box);
    tracker.update(box);
    const elsewhere: HoopBox = { ...box, x: 0.05 };
    expect(tracker.update(elsewhere)).toBeNull();
    expect(tracker.update(elsewhere)).toBeNull();
    expect(tracker.update(elsewhere)).not.toBeNull();
  });

  it('holds a confirmed box through a short miss budget, then releases it', () => {
    const tracker = new HoopTracker(2, 0.06, 1);
    tracker.update(box);
    expect(tracker.update(box)).not.toBeNull();
    expect(tracker.update(null)).not.toBeNull();
    expect(tracker.update(null)).toBeNull();
  });
});

describe('rimFromTwoTaps', () => {
  it('builds the phone rim ellipse from centre and edge taps in 16:9', () => {
    const rim = rimFromTwoTaps({ x: 0.5965, y: 0.4183 }, { x: 0.6115, y: 0.45 }, 16 / 9);
    expect(rim.cx).toBeCloseTo(0.5965, 6);
    expect(rim.cy).toBeCloseTo(0.4183, 6);
    expect(rim.rx).toBeCloseTo(0.015, 6);
    expect(rim.ry).toBeCloseTo(0.015 * (16 / 9) * 0.25, 6);
  });

  it('keeps a minimum size and clamps the centre to the frame', () => {
    const rim = rimFromTwoTaps({ x: 1.2, y: -0.1 }, { x: 1.2, y: 0.1 }, 0);
    expect(rim.cx).toBe(1);
    expect(rim.cy).toBe(0);
    expect(rim.rx).toBeGreaterThanOrEqual(0.004);
    expect(rim.ry).toBeGreaterThanOrEqual(0.003);
  });
});

describe('toCoverPoint', () => {
  it('inverts toCoverRect for centred frames and letterbox offsets', () => {
    const point = toCoverPoint(500, 250, 1000, 500, 1600, 900);
    expect(point.x).toBeCloseTo(0.5, 5);
    expect(point.y).toBeCloseTo(0.5, 5);
    // Container 1000×500 with a 4:3 video covers it at 1.25× (750 px tall, 125 px cropped).
    const topLeft = toCoverPoint(0, 0, 1000, 500, 800, 600);
    expect(topLeft.x).toBeCloseTo(0, 5);
    expect(topLeft.y).toBeCloseTo(125 / 750, 5);
    expect(toCoverPoint(0, 0, 0, 0, 800, 600)).toEqual({ x: 0, y: 0 });
  });
});

describe('toCoverRect', () => {
  it('is the identity mapping when aspect ratios match', () => {
    const rect = toCoverRect({ x: 0.1, y: 0.2, width: 0.3, height: 0.15, score: 1 }, 320, 180, 1920, 1080);
    expect(rect.left).toBeCloseTo(10, 5);
    expect(rect.top).toBeCloseTo(20, 5);
    expect(rect.width).toBeCloseTo(30, 5);
    expect(rect.height).toBeCloseTo(15, 5);
  });

  it('accounts for cover cropping offsets', () => {
    const rect = toCoverRect({ x: 0.5, y: 0.5, width: 0.2, height: 0.2, score: 1 }, 1000, 500, 1600, 900);
    expect(rect.left).toBeCloseTo(50, 5);
    expect(rect.top).toBeCloseTo(50, 5);
    expect(rect.width).toBeCloseTo(20, 5);
    expect(rect.height).toBeCloseTo(22.5, 5);
  });
});
