import { describe, expect, it } from 'vitest';
import type { BallCandidate } from './ballDetection';
import type { RimEllipse } from './cameraGuidance';
import wideAngle from './__fixtures__/wideAngleShot.json';
import { LiveShotTracker, type DetectedShot } from './shotDetection';

interface WideAngleFixture {
  fps: number;
  width: number;
  height: number;
  frames: number;
  rim: RimEllipse;
  candidates: number[][];
}

const fixture = wideAngle as unknown as WideAngleFixture;

/**
 * Real-live-clip regression: candidates extracted at 640×360/30 Hz from a
 * gym recording made by the app itself (phone on the floor, low diagonal
 * view, hoop small in the top-right, one shot taken at ~32 s). The ball
 * disappears against the backboard/lights for ~0.4 s and merges with the rim
 * blob on entry, so the live hook's 700 ms gap tolerance is required, and
 * the apparent apex sits below the rim top — the classifier must still
 * count exactly that one made shot and nothing else (rim flicker, the
 * player walking/dribbling and the retrieval generate no shots).
 */
function runClip(every = 1): DetectedShot[] {
  const tracker = new LiveShotTracker(fixture.rim, { gapMs: 700 });
  const byFrame = new Map<number, BallCandidate[]>();
  for (const [frame, x, y, area] of fixture.candidates) {
    if (frame % every !== 0) continue;
    const list = byFrame.get(frame);
    const candidate = { x, y, area };
    if (list) list.push(candidate);
    else byFrame.set(frame, [candidate]);
  }
  const shots: DetectedShot[] = [];
  for (let frame = 0; frame < fixture.frames; frame += every) {
    const shot = tracker.update(byFrame.get(frame) ?? [], (frame * 1000) / fixture.fps);
    if (shot) shots.push(shot);
  }
  const endMs = (fixture.frames * 1000) / fixture.fps;
  for (let extra = 0; extra < 8; extra++) {
    const shot = tracker.update([], endMs + extra * 200);
    if (shot) shots.push(shot);
  }
  return shots;
}

describe('wide-angle live clip (shotcoach-20261215170742)', () => {
  it('counts exactly one made shot', () => {
    const shots = runClip();
    expect(shots).toHaveLength(1);
    expect(shots[0].outcome).toBe('made');
    // Confirmed as the ball emerges below the rim at ~33.1 s.
    expect(shots[0].tMs).toBeGreaterThan(32_900);
    expect(shots[0].tMs).toBeLessThan(33_300);
  });

  it('still counts the shot when analysis runs at ~5 fps (busy phone)', () => {
    const shots = runClip(6);
    expect(shots).toHaveLength(1);
    expect(shots[0].outcome).toBe('made');
  });
});
