import { describe, expect, it } from 'vitest';
import type { BallCandidate } from './ballDetection';
import type { RimEllipse } from './cameraGuidance';
import phoneCandidates from './__fixtures__/phoneCandidates.json';
import { LiveShotTracker, type DetectedShot } from './shotDetection';

interface PhoneFixture {
  fps: number;
  width: number;
  height: number;
  frames: number;
  rim: RimEllipse;
  candidates: number[][];
}

const fixture = phoneCandidates as unknown as PhoneFixture;

/**
 * Real-footage regression: candidate observations extracted at 640×360 @ 30 Hz
 * from data/videos/IMG_1821.MOV (phone side view, 430 s). The reference run
 * annotated 46 real shots; a foreground person walking close to the camera
 * is not a shot. Counts are 23 made / 23 missed: shot 1 is a front-rim
 * bounce (the ball stalls/reverses on the rim band before crossing, then
 * drops toward the shooter) that the previous crossing-only rule counted
 * as made — confirmed by frame-by-frame review of the rim crossing.
 */
describe('phone reference video (IMG_1821.MOV)', () => {
  it('counts 46 shots: 23 made and 23 missed', () => {
    const tracker = new LiveShotTracker(fixture.rim);
    const byFrame = new Map<number, BallCandidate[]>();
    for (const [frame, x, y, area] of fixture.candidates) {
      const list = byFrame.get(frame);
      const candidate = { x, y, area };
      if (list) list.push(candidate);
      else byFrame.set(frame, [candidate]);
    }

    const shots: DetectedShot[] = [];
    let previous: DetectedShot | null = null;
    for (let frame = 0; frame < fixture.frames; frame++) {
      const shot = tracker.update(byFrame.get(frame) ?? [], (frame * 1000) / fixture.fps);
      if (shot) {
        // Chronological order and at least the 1.2 s cooldown between shots.
        if (previous) expect(shot.tMs - previous.tMs).toBeGreaterThanOrEqual(1200);
        previous = shot;
        shots.push(shot);
      }
    }
    const endMs = (fixture.frames * 1000) / fixture.fps;
    for (let extra = 0; extra < 8; extra++) {
      const shot = tracker.update([], endMs + extra * 200);
      if (shot) shots.push(shot);
    }

    const made = shots.filter((shot) => shot.outcome === 'made');
    const missed = shots.filter((shot) => shot.outcome === 'miss');
    expect({ shots: shots.length, made: made.length, missed: missed.length }).toEqual({
      shots: 46,
      made: 23,
      missed: 23,
    });

    // Every emitted shot carries a plausible release/apex point above the rim
    // and a detection time inside the video.
    for (const shot of shots) {
      expect(shot.releaseX).toBeGreaterThan(0.3);
      expect(shot.releaseX).toBeLessThan(0.65);
      expect(shot.releaseY).toBeGreaterThan(0.4);
      expect(shot.releaseY).toBeLessThan(0.75);
      expect(shot.apexY).toBeLessThan(fixture.rim.cy - fixture.rim.ry);
      expect(shot.tMs).toBeGreaterThan(0);
      expect(shot.tMs).toBeLessThanOrEqual(endMs + 2000);
    }
  });
});
