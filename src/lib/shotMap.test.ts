import { describe, expect, it } from 'vitest';
import type { RimEllipse } from './cameraGuidance';
import {
  DISTANCE_PRESETS,
  MITJA_HOOP_U,
  MITJA_HOOP_V,
  SHOOTING_ZONES,
  buildShotMap,
  calibrationLabel,
  clampToCourtDisplay,
  computeZoneStats,
  projectToCourt,
  releasePointFromEvent,
  zoneFillColor,
  zoneIdAtCourtDisplay,
} from './shotMap';
import type { ShotEvent } from './session';

// Rim calibrated from the phone reference video (3840×2160, 16:9).
const RIM: RimEllipse = { cx: 0.5965, cy: 0.4183, rx: 0.015, ry: 0.0067 };
const ASPECT = 16 / 9;

const shot = (
  id: string,
  outcome: ShotEvent['outcome'],
  elapsedMs: number,
  release?: { x: number; y: number },
): ShotEvent => ({
  id,
  outcome,
  elapsedMs,
  ...(release ? { releaseX: release.x, releaseY: release.y } : {}),
});

/** Build a release point at (distance, lateral) from the rim along a reference ray. */
function releaseFromReference(
  reference: { x: number; y: number },
  referenceDistanceM: number,
  distanceM: number,
  lateralM: number,
): { x: number; y: number } {
  const dx = reference.x - RIM.cx;
  const dyW = (reference.y - RIM.cy) / ASPECT;
  const len = Math.hypot(dx, dyW);
  const ux = dx / len;
  const uy = dyW / len;
  const scale = referenceDistanceM / len;
  // Polar coordinates around the rim, measured from the reference ray.
  const dxImg = (distanceM * ux + lateralM * uy) / scale;
  const dyWImg = (distanceM * uy - lateralM * ux) / scale;
  return { x: RIM.cx + dxImg, y: RIM.cy + dyWImg * ASPECT };
}

describe('shot map geometry', () => {
  it('clamps points to the painted court area', () => {
    expect(clampToCourtDisplay(-1, -1)).toEqual({ u: 0.061, v: 0.14 });
    expect(clampToCourtDisplay(2, 2)).toEqual({ u: 0.933, v: 0.912 });
    expect(clampToCourtDisplay(0.5, 0.5)).toEqual({ u: 0.5, v: 0.5 });
  });

  it('classifies the 11 real-court zones', () => {
    expect(zoneIdAtCourtDisplay(0.5, 0.25)).toBe('paint_center');
    expect(zoneIdAtCourtDisplay(0.5, 0.53)).toBe('paint_center');
    expect(zoneIdAtCourtDisplay(0.5, 0.6)).toBe('mid_center');
    expect(zoneIdAtCourtDisplay(0.5, 0.85)).toBe('three_c');
    expect(zoneIdAtCourtDisplay(0.1, 0.2)).toBe('corner_l');
    expect(zoneIdAtCourtDisplay(0.1, 0.6)).toBe('three_l');
    expect(zoneIdAtCourtDisplay(0.9, 0.2)).toBe('corner_r');
    expect(zoneIdAtCourtDisplay(0.9, 0.6)).toBe('three_r');
    expect(zoneIdAtCourtDisplay(0.25, 0.4)).toBe('wing_l_top');
    expect(zoneIdAtCourtDisplay(0.25, 0.55)).toBe('wing_l_mid');
    expect(zoneIdAtCourtDisplay(0.75, 0.4)).toBe('wing_r_top');
    expect(zoneIdAtCourtDisplay(0.75, 0.55)).toBe('wing_r_mid');
    expect(zoneIdAtCourtDisplay(0.2, 0.75)).toBe('three_l');
    expect(zoneIdAtCourtDisplay(0.8, 0.75)).toBe('three_r');
  });

  it('places every zone label inside its own zone', () => {
    expect(SHOOTING_ZONES).toHaveLength(11);
    for (const zone of SHOOTING_ZONES) {
      expect(zoneIdAtCourtDisplay(zone.labelPos.u, zone.labelPos.v)).toBe(zone.id);
    }
  });

  it('uses the CB Prat colour scale: red <50, amber 50–70, green >70, grey none', () => {
    expect(zoneFillColor(null)).toBe('#64748b');
    expect(zoneFillColor(49.9)).toBe('#ab261d');
    expect(zoneFillColor(50)).toBe('#f2bf56');
    expect(zoneFillColor(70)).toBe('#f2bf56');
    expect(zoneFillColor(70.1)).toBe('#56973b');
  });
});

describe('shot map calibration', () => {
  const reference = { x: 0.411, y: 0.57 };

  it('gives an orientative projection from the rim size when there is no reference', () => {
    const projected = projectToCourt(reference, RIM, ASPECT, null, 0);
    expect(projected.calibrated).toBe(false);
    expect(projected.lateralM).toBe(0);
    expect(projected.u).toBeCloseTo(MITJA_HOOP_U, 5);
    expect(projected.distanceM).toBeGreaterThan(2);
    expect(projected.distanceM).toBeLessThan(5);
    expect(projected.v).toBeGreaterThan(MITJA_HOOP_V);
    expect(projected.v).toBeLessThan(0.7);
    expect(['paint_center', 'mid_center']).toContain(
      zoneIdAtCourtDisplay(projected.u, projected.v),
    );
  });

  it('projects a 4.6 m free throw to the central mid-range, calibrated', () => {
    const projected = projectToCourt(reference, RIM, ASPECT, reference, 4.6);
    expect(projected.calibrated).toBe(true);
    expect(projected.distanceM).toBeCloseTo(4.6, 6);
    expect(projected.lateralM).toBeCloseTo(0, 6);
    expect(projected.u).toBeCloseTo(MITJA_HOOP_U, 6);
    // Inside the drawn arc, scaled from the rim: 4.6/6.75 of the way to the arc apex.
    expect(projected.v).toBeGreaterThan(0.55);
    expect(projected.v).toBeLessThan(0.7);
    expect(zoneIdAtCourtDisplay(projected.u, projected.v)).toBe('mid_center');
  });

  it('maps 6.75 m to the three-point line and longer shots beyond it', () => {
    const three = releaseFromReference(reference, 4.6, 6.75, 0);
    const atArc = projectToCourt(three, RIM, ASPECT, reference, 4.6);
    expect(atArc.distanceM).toBeCloseTo(6.75, 5);
    expect(atArc.v).toBeCloseTo(0.783, 2);
    expect(zoneIdAtCourtDisplay(atArc.u, atArc.v)).toBe('three_c');

    const far = releaseFromReference(reference, 4.6, 9.2, 0);
    const farProjected = projectToCourt(far, RIM, ASPECT, reference, 4.6);
    expect(farProjected.distanceM).toBeCloseTo(9.2, 5);
    expect(farProjected.lateralM).toBeCloseTo(0, 5);
    expect(farProjected.v).toBeGreaterThan(atArc.v);
    expect(zoneIdAtCourtDisplay(farProjected.u, farProjected.v)).toBe('three_c');

    const half = releaseFromReference(reference, 4.6, 12.4, 0);
    const halfProjected = projectToCourt(half, RIM, ASPECT, reference, 4.6);
    expect(halfProjected.v).toBeCloseTo(0.912, 3);
    expect(zoneIdAtCourtDisplay(halfProjected.u, halfProjected.v)).toBe('three_c');
  });

  it('places a laterally shifted shot on the corresponding side', () => {
    const shifted = releaseFromReference(reference, 4.6, 4.6, 1.5);
    const side = projectToCourt(shifted, RIM, ASPECT, reference, 4.6);
    expect(side.distanceM).toBeCloseTo(4.6, 5);
    expect(side.lateralM).toBeCloseTo(1.5, 5);
    expect(side.u).toBeGreaterThan(MITJA_HOOP_U + 0.05);
    expect(zoneIdAtCourtDisplay(side.u, side.v)).toBe('mid_center');

    const wingThree = releaseFromReference(reference, 4.6, 6.75, 2.6);
    const wing = projectToCourt(wingThree, RIM, ASPECT, reference, 4.6);
    expect(wing.u).toBeGreaterThan(MITJA_HOOP_U + 0.1);
    expect(zoneIdAtCourtDisplay(wing.u, wing.v)).toBe('three_r');
  });

  it('offers useful basketball presets including free throw and half court', () => {
    expect(DISTANCE_PRESETS.map((preset) => preset.id)).toEqual(['ft', 'three', 'half', 'custom']);
    expect(DISTANCE_PRESETS.find((preset) => preset.id === 'ft')?.distanceM).toBe(4.6);
    expect(DISTANCE_PRESETS.find((preset) => preset.id === 'half')?.distanceM).toBe(12.4);
  });

  it('labels the calibration source for the UI and PNG export', () => {
    const events = [shot('a', 'made', 1000, reference), shot('b', 'miss', 2000)];
    expect(calibrationLabel({ referenceShotId: 'a', referenceDistanceM: 4.6 }, events)).toBe(
      'Calibrat amb el tir 1 a 4,6 m',
    );
    expect(calibrationLabel({ referenceShotId: null, referenceDistanceM: 0 }, events)).toBe(
      'Calibratge orientatiu (mida del cèrcol)',
    );
  });
});

describe('shot map model and zone stats', () => {
  it('reads release points only from automatically positioned events', () => {
    expect(releasePointFromEvent(shot('manual', 'made', 1000))).toBeNull();
    expect(releasePointFromEvent(shot('auto', 'made', 1000, { x: 0.4, y: 0.55 }))).toEqual({
      x: 0.4,
      y: 0.55,
    });
    expect(releasePointFromEvent(shot('bad', 'made', 1000, { x: NaN, y: 0.5 }))).toBeNull();
  });

  it('places shots on the court, honours drag overrides and excludes manual events', () => {
    const reference = { x: 0.411, y: 0.57 };
    const events: ShotEvent[] = [
      shot('ft1', 'made', 1000, reference),
      shot('ft2', 'miss', 2000, reference),
      shot('far', 'made', 3000, releaseFromReference(reference, 4.6, 7.2, 0)),
      shot('manual', 'made', 4000),
    ];
    const mapped = buildShotMap(events, RIM, ASPECT, { referenceShotId: 'ft1', referenceDistanceM: 4.6 });
    expect(mapped.map((item) => item.event.id)).toEqual(['ft1', 'ft2', 'far']);
    expect(mapped[0].zoneId).toBe('mid_center');
    expect(mapped[2].zoneId).toBe('three_c');

    const dragged = buildShotMap(
      events,
      RIM,
      ASPECT,
      { referenceShotId: 'ft1', referenceDistanceM: 4.6 },
      { ft2: { u: 0.1, v: 0.2 } },
    );
    const moved = dragged.find((item) => item.event.id === 'ft2')!;
    expect(moved.zoneId).toBe('corner_l');
    expect(moved.manualPlacement).toBe(true);
    expect(moved.u).toBeCloseTo(0.1, 6);
  });

  it('returns no map without a calibrated rim', () => {
    expect(buildShotMap([shot('a', 'made', 1000, { x: 0.4, y: 0.55 })], null, ASPECT, {
      referenceShotId: null,
      referenceDistanceM: 0,
    })).toEqual([]);
  });

  it('aggregates made, attempted and percentage per zone', () => {
    const reference = { x: 0.411, y: 0.57 };
    const events: ShotEvent[] = [
      shot('a', 'made', 1000, reference),
      shot('b', 'miss', 2000, reference),
      shot('c', 'made', 3000, releaseFromReference(reference, 4.6, 7.2, 0)),
    ];
    const mapped = buildShotMap(events, RIM, ASPECT, { referenceShotId: 'a', referenceDistanceM: 4.6 });
    const stats = computeZoneStats(mapped);
    expect(stats.get('mid_center')).toEqual({ made: 1, attempted: 2, pct: 50 });
    expect(stats.get('three_c')).toEqual({ made: 1, attempted: 1, pct: 100 });
    expect(stats.get('corner_l')).toEqual({ made: 0, attempted: 0, pct: null });
    expect(stats.size).toBe(11);
  });
});
