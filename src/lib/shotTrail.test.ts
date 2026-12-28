import { describe, expect, it, vi } from 'vitest';
import type { DetectedShot, TrackPoint } from './shotDetection';
import { LiveShotTracker } from './shotDetection';
import {
  ShotTrailStore,
  TRAIL_FADE_MS,
  drawShotTrails,
  mapCoverPoint,
} from './shotTrail';

const pts = (list: Array<[number, number, number]>): TrackPoint[] =>
  list.map(([t, x, y]) => ({ t, x, y }));

function shot(partial: Partial<DetectedShot>): DetectedShot {
  return {
    outcome: 'made',
    tMs: 1000,
    rimDistance: 0.4,
    rowOffset: 0.1,
    releaseX: 0.4,
    releaseY: 0.6,
    apexX: 0.55,
    apexY: 0.3,
    ...partial,
  };
}

describe('ShotTrailStore live trail', () => {
  it('shows the recent flight points with alpha growing towards the head', () => {
    const store = new ShotTrailStore();
    store.ingest(1, pts([[0, 0.4, 0.6], [500, 0.5, 0.35], [1000, 0.58, 0.42]]), 1000);
    const items = store.drawItems(1000);
    expect(items).toHaveLength(1);
    expect(items[0].outcome).toBeUndefined();
    expect(items[0].points).toHaveLength(3);
    expect(items[0].points[0].alpha).toBeLessThan(items[0].points[2].alpha);
    // No ball marker: only the trajectory itself is drawn.
    expect('head' in items[0]).toBe(false);
  });

  it('drops live points older than the live window', () => {
    const store = new ShotTrailStore();
    store.ingest(1, pts([[0, 0.4, 0.6], [1000, 0.58, 0.42]]), 1000);
    // At t=2500 the t=0 point is 2.5 s old (gone) and only one point remains.
    expect(store.drawItems(2500)).toHaveLength(0);
  });
});

describe('ShotTrailStore frozen shot trail', () => {
  const flight = pts([
    [0, 0.2, 0.7],     // dribble before release
    [400, 0.3, 0.68],  // still pre-release wandering
    [600, 0.4, 0.6],   // release point
    [800, 0.55, 0.3],  // apex
    [1000, 0.6, 0.45], // rim crossing, classification time
    [1200, 0.62, 0.7], // bounce after the shot
  ]);

  it('freezes release..crossing on classification and fades it over 2 s', () => {
    const store = new ShotTrailStore();
    store.ingest(7, flight, 1200);
    store.onShot(shot({ tMs: 1000 }));

    const atShot = store.drawItems(1000);
    expect(atShot).toHaveLength(1);
    expect(atShot[0].outcome).toBe('made');
    // Frozen segment starts at release (no dribble) and ends at the crossing.
    expect(atShot[0].points[0]).toMatchObject({ x: 0.4, y: 0.6 });
    expect(atShot[0].points.at(-1)).toMatchObject({ x: 0.6, y: 0.45 });
    const headAlpha = Math.max(...atShot[0].points.map((p) => p.alpha));

    const midFade = store.drawItems(1000 + TRAIL_FADE_MS / 2);
    expect(midFade).toHaveLength(1);
    const midAlpha = Math.max(...midFade[0].points.map((p) => p.alpha));
    expect(midAlpha).toBeGreaterThan(0);
    expect(midAlpha).toBeLessThan(headAlpha * 0.75);

    expect(store.drawItems(1000 + TRAIL_FADE_MS + 1)).toHaveLength(0);
  });

  it('does not draw the frozen points again as a live trail', () => {
    const store = new ShotTrailStore();
    store.ingest(7, flight, 1200);
    store.onShot(shot({ tMs: 1000, outcome: 'miss' }));
    const items = store.drawItems(1100);
    expect(items).toHaveLength(1);
    expect(items[0].outcome).toBe('miss');
  });
});

describe('mapCoverPoint', () => {
  it('maps normalised points like object-fit: cover (4:3 source in 16:9 box)', () => {
    // Source 640x480 into 1600x900: scale 2.5, drawn 1600x1200, y offset -150.
    expect(mapCoverPoint(0.5, 0.5, 640, 480, 1600, 900)).toEqual({ x: 800, y: 450 });
    expect(mapCoverPoint(0, 0, 640, 480, 1600, 900)).toEqual({ x: 0, y: -150 });
    expect(mapCoverPoint(1, 1, 640, 480, 1600, 900)).toEqual({ x: 1600, y: 1050 });
  });

  it('is identity mapping when aspects match', () => {
    expect(mapCoverPoint(0.25, 0.75, 1280, 720, 1280, 720)).toEqual({ x: 320, y: 540 });
  });
});

describe('drawShotTrails', () => {
  it('strokes segments with varying alpha/width over a fake context', () => {
    const calls: Array<{ strokeStyle: string; lineWidth: number }> = [];
    const ctx = {
      strokeStyle: '',
      fillStyle: '',
      lineWidth: 0,
      lineCap: 'round',
      lineJoin: 'round',
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      stroke: vi.fn(function (this: { strokeStyle: string; lineWidth: number }) {
        calls.push({ strokeStyle: this.strokeStyle, lineWidth: this.lineWidth });
      }),
      arc: vi.fn(),
      fill: vi.fn(),
    };
    const store = new ShotTrailStore();
    store.ingest(1, pts([[0, 0.4, 0.6], [500, 0.5, 0.35], [1000, 0.58, 0.42]]), 1000);
    drawShotTrails(ctx, store.drawItems(1000), {
      srcWidth: 1280,
      srcHeight: 720,
      dstWidth: 1280,
      dstHeight: 720,
    });
    expect(calls.length).toBeGreaterThan(0);
    const widths = calls.map((c) => c.lineWidth);
    expect(Math.max(...widths)).toBeGreaterThan(Math.min(...widths));
    // Ion Cyan -> Nebula gradient only, regardless of outcome, and no head dot.
    const rgbs = calls.map((c) => c.strokeStyle.match(/^rgba\((\d+),(\d+),(\d+),/)?.slice(1).map(Number));
    expect(rgbs.every((rgb) => rgb && rgb[2] === 255 && rgb[0] >= 92 && rgb[0] <= 124 && rgb[1] >= 77)).toBe(true);
    expect(ctx.arc).not.toHaveBeenCalled();
    expect(ctx.fill).not.toHaveBeenCalled();
  });
});

describe('LiveShotTracker trail callback', () => {
  it('reports active track points through onTrackUpdate', () => {
    const seen: Array<{ id: number; last: TrackPoint | undefined }> = [];
    const rim = { cx: 0.6, cy: 0.4, rx: 0.02, ry: 0.01 };
    const tracker = new LiveShotTracker(rim, {
      onTrackUpdate: (id, points) => seen.push({ id, last: points.at(-1) }),
    });
    tracker.update([{ x: 0.4, y: 0.6, area: 20 }], 0);
    tracker.update([{ x: 0.42, y: 0.55, area: 20 }], 33);
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.at(-1)?.id).toBeGreaterThan(0);
    expect(seen.at(-1)?.last).toMatchObject({ x: 0.42, y: 0.55 });
  });
});
