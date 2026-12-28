import { describe, expect, it } from 'vitest';
import type { RgbaFrame, RimEllipse } from './cameraGuidance';
import {
  LiveShotAnalysis,
  cropAroundRim,
  remapCandidates,
  rimFromCropHoop,
} from './liveShotAnalysis';

type Rgb = [number, number, number];

const BG: Rgb = [24, 28, 36];
const ORANGE: Rgb = [230, 120, 40];
const W = 200;
const H = 112;
const RIM: RimEllipse = { cx: 0.5, cy: 0.4, rx: 0.08, ry: 0.02 };

function baseFrame(): RgbaFrame {
  const data = new Uint8ClampedArray(W * H * 4);
  for (let i = 0; i < W * H; i++) {
    const p = i * 4;
    data[p] = BG[0];
    data[p + 1] = BG[1];
    data[p + 2] = BG[2];
    data[p + 3] = 255;
  }
  return { width: W, height: H, data };
}

function frameWithBlob(base: RgbaFrame, cx: number, cy: number): RgbaFrame {
  const data = new Uint8ClampedArray(base.data);
  for (let y = cy - 1; y <= cy + 1; y++) {
    for (let x = cx - 1; x <= cx + 1; x++) {
      if (x < 0 || y < 0 || x >= W || y >= H) continue;
      const p = (y * W + x) * 4;
      data[p] = ORANGE[0];
      data[p + 1] = ORANGE[1];
      data[p + 2] = ORANGE[2];
      data[p + 3] = 255;
    }
  }
  return { width: W, height: H, data };
}

/** Feeds one synthetic flight (plus missing frames) into the emitter callback. */
function fly(
  startMs: number,
  crossX: number,
  emit: (frame: RgbaFrame, tMs: number) => void,
): void {
  const base = baseFrame();
  const apexT = 0.4;
  const apexY = 0.15;
  const a = 2.5;
  const vx = 0.1;
  const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
  const x0 = crossX - vx * crossT;

  for (let k = 0; k <= 27; k++) {
    const tMs = startMs + (k * 1000) / 30;
    const t = (k * 1000) / 30 / 1000;
    const x = x0 + vx * t;
    const y = apexY + a * (t - apexT) ** 2;
    emit(frameWithBlob(base, Math.round(x * W), Math.round(y * H)), tMs);
  }
  for (let k = 1; k <= 8; k++) {
    emit(base, startMs + 900 + k * 33);
  }
}

describe('LiveShotAnalysis', () => {
  it('emits one made shot for a synthetic flight and stays quiet during it', () => {
    const analysis = new LiveShotAnalysis(RIM);
    const shots: string[] = [];
    fly(0, RIM.cx, (frame, tMs) => {
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    });
    expect(shots).toEqual(['made']);
  });

  it('suppresses a second shot inside the cooldown window', () => {
    const analysis = new LiveShotAnalysis(RIM, { cooldownMs: 5000 });
    const shots: string[] = [];
    fly(0, RIM.cx, (frame, tMs) => {
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    });
    // Second flight starts right after the first ends, well inside 5 s.
    fly(1500, RIM.cx + 1.5 * RIM.rx, (frame, tMs) => {
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    });
    expect(shots).toEqual(['made']);
  });

  it('emits a miss for a flight that lands outside the rim', () => {
    const analysis = new LiveShotAnalysis(RIM);
    const shots: string[] = [];
    fly(0, RIM.cx + 1.5 * RIM.rx, (frame, tMs) => {
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    });
    expect(shots).toEqual(['miss']);
  });

  it('emits two flights separated by more than the cooldown', () => {
    const analysis = new LiveShotAnalysis(RIM);
    const shots: string[] = [];
    const push = (frame: RgbaFrame, tMs: number) => {
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    };
    fly(0, RIM.cx, push);
    fly(2500, RIM.cx + 1.5 * RIM.rx, push);
    expect(shots).toEqual(['made', 'miss']);
  });

  it('emits a made shot when the ball is lost in the net at the rim', () => {
    const analysis = new LiveShotAnalysis(RIM);
    const shots: string[] = [];
    const base = baseFrame();
    const apexT = 0.4;
    const apexY = 0.15;
    const a = 2.5;
    const vx = 0.1;
    const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
    const x0 = RIM.cx - vx * crossT;
    // Stop tracking just as the ball reaches the rim (before going below it).
    for (let k = 0; k <= 22; k++) {
      const tMs = (k * 1000) / 30;
      const t = tMs / 1000;
      const x = x0 + vx * t;
      const y = apexY + a * (t - apexT) ** 2;
      const shot = analysis.pushFrame(
        frameWithBlob(base, Math.round(x * W), Math.round(y * H)),
        tMs,
      );
      if (shot) shots.push(shot.outcome);
    }
    const lastMs = (22 * 1000) / 30;
    for (let k = 1; k <= 10; k++) {
      const shot = analysis.pushFrame(base, lastMs + k * 33);
      if (shot) shots.push(shot.outcome);
    }
    expect(shots).toEqual(['made']);
  });

  it('still classifies a flight with a 230 ms candidate gap when gapMs allows', () => {
    const analysis = new LiveShotAnalysis(RIM, { tracker: { gapMs: 300 } });
    const shots: string[] = [];
    const base = baseFrame();
    const apexT = 0.4;
    const apexY = 0.15;
    const a = 2.5;
    const vx = 0.1;
    const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
    const x0 = RIM.cx - vx * crossT;
    for (let k = 0; k <= 27; k++) {
      const tMs = (k * 1000) / 30;
      const t = tMs / 1000;
      const x = x0 + vx * t;
      const y = apexY + a * (t - apexT) ** 2;
      // No ball candidate between k=6..11: a ~230 ms gap mid-flight.
      const frame =
        k >= 6 && k <= 11 ? base : frameWithBlob(base, Math.round(x * W), Math.round(y * H));
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    }
    for (let k = 1; k <= 8; k++) {
      const shot = analysis.pushFrame(base, 900 + k * 33);
      if (shot) shots.push(shot.outcome);
    }
    expect(shots).toEqual(['made']);
  });

  it('stitches the same flight across the gap when stitching is enabled', () => {
    const analysis = new LiveShotAnalysis(RIM, { tracker: { stitch: true } });
    const shots: string[] = [];
    const base = baseFrame();
    const apexT = 0.4;
    const apexY = 0.15;
    const a = 2.5;
    const vx = 0.1;
    const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
    const x0 = RIM.cx - vx * crossT;
    for (let k = 0; k <= 27; k++) {
      const tMs = (k * 1000) / 30;
      const t = tMs / 1000;
      const x = x0 + vx * t;
      const y = apexY + a * (t - apexT) ** 2;
      const frame =
        k >= 6 && k <= 11 ? base : frameWithBlob(base, Math.round(x * W), Math.round(y * H));
      const shot = analysis.pushFrame(frame, tMs);
      if (shot) shots.push(shot.outcome);
    }
    for (let k = 1; k <= 8; k++) {
      const shot = analysis.pushFrame(base, 900 + k * 33);
      if (shot) shots.push(shot.outcome);
    }
    expect(shots).toEqual(['made']);
  });
});

describe('simultaneous flights', () => {
  it('emits both shots when two balls fly at the same time', () => {
    const analysis = new LiveShotAnalysis(RIM);
    const shots: string[] = [];
    const base = baseFrame();
    const apexT = 0.4;
    const apexY = 0.15;
    const a = 2.5;
    {
      // two trajectories, same timing: one centred (made), one wide (miss)
      const crossT = apexT + Math.sqrt((RIM.cy - apexY) / a);
      for (let k = 0; k <= 27; k++) {
        const tMs = (k * 1000) / 30;
        const t = (k * 1000) / 30 / 1000;
        const y = apexY + a * (t - apexT) ** 2;
        const vx = 0.1;
        const xA = RIM.cx - vx * crossT + vx * t;
        const xB = RIM.cx + 3 * RIM.rx - vx * crossT + vx * t;
        let frame = frameWithBlob(base, Math.round(xA * W), Math.round(y * H));
        frame = frameWithBlob(frame, Math.round(xB * W), Math.round(y * H));
        const shot = analysis.pushFrame(frame, tMs);
        if (shot) shots.push(shot.outcome);
      }
      for (let k = 1; k <= 8; k++) {
        const shot = analysis.pushFrame(base, 900 + k * 33);
        if (shot) shots.push(shot.outcome);
      }
    }
    expect([...shots].sort()).toEqual(['made', 'miss']);
  });
});

describe('cropAroundRim / remapCandidates', () => {
  it('centres a 75% crop left of the rim, clamped inside the frame', () => {
    const crop = cropAroundRim({ cx: 0.6, cy: 0.4, rx: 0.02, ry: 0.01 });
    expect(crop.width).toBeCloseTo(0.75, 6);
    expect(crop.x0).toBeCloseTo(0.1, 6);
    // Rim well inside the crop after remapping crop-space centre.
    expect(remapCandidates([{ x: 0.5, y: 0.4, area: 10 }], crop)[0].x).toBeCloseTo(0.475, 6);
    const edge = cropAroundRim({ cx: 0.95, cy: 0.4, rx: 0.02, ry: 0.01 });
    expect(edge.x0 + edge.width).toBeLessThanOrEqual(1.0001);
  });

  it('maps a hoop found in crop coordinates back to full-frame rim coordinates', () => {
    const rim = rimFromCropHoop(
      { x: 0.4, y: 0.35, width: 0.2, height: 0.1, score: 0.8, rim: { cx: 0.5, cy: 0.4, rx: 0.1, ry: 0.05 } },
      { x0: 0.25, width: 0.75 },
    );
    expect(rim.cx).toBeCloseTo(0.625, 6);
    expect(rim.cy).toBeCloseTo(0.4, 6);
    expect(rim.rx).toBeCloseTo(0.075, 6);
    expect(rim.ry).toBeCloseTo(0.05, 6);
  });
});
