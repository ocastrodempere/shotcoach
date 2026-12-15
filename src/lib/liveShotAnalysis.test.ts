import { describe, expect, it } from 'vitest';
import type { RgbaFrame, RimEllipse } from './cameraGuidance';
import { LiveShotAnalysis } from './liveShotAnalysis';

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
});
