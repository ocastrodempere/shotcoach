// Shot map geometry, calibration and zone statistics.
//
// Template + court geometry adapted from CB Prat Lab's plantilla de tirs
// (`shooting-stats.ts`): the half-court artwork `/mitjaPistaNoLogo.webp`
// (1448×1086, hoop at top-centre) and its 11 shooting zones with the club's
// colour scale (<50% red, 50–70% amber, >70% green). Display coordinates are
// (u, v) in 0..1 over the mitja image: u = left→right sideline, v = baseline→
// half-court line.
import type { RimEllipse } from './cameraGuidance';
import type { ShotEvent, ShotOutcome } from './session';

export interface CourtDisplayPoint {
  /** Horizontal position on the mitja image, [0,1] (left → right sideline). */
  u: number;
  /** Vertical position on the mitja image, [0,1] (baseline → half-court line). */
  v: number;
}

// ── Display geometry (mitjaPistaNoLogo.webp) ────────────────────────────────
export const MITJA_BASELINE_V = 0.14;
export const MITJA_HALFCOURT_V = 0.912;
export const MITJA_SIDELINE_LEFT = 0.061;
export const MITJA_SIDELINE_RIGHT = 0.933;
export const MITJA_HOOP_U = (MITJA_SIDELINE_LEFT + MITJA_SIDELINE_RIGHT) / 2;
export const MITJA_HOOP_V = 0.258;
export const MITJA_IMAGE_ASPECT = 1448 / 1086;

const KEY_LEFT = 0.374;
const KEY_RIGHT = 0.622;
const KEY_BOTTOM = 0.552;
const WING_DIAGONAL_SLOPE = 0.95;
const THREE_POINT_CORNER_LEFT = 0.126;
const THREE_POINT_CORNER_RIGHT = 0.87;
const THREE_POINT_ARC_RX = 0.378;
const THREE_POINT_ARC_RY = 0.525;

// ── Real-court dimensions used to turn calibrated metres into court display ──
/** FIBA court width (sideline to sideline). */
export const COURT_WIDTH_M = 15;
/** Distance from the hoop centre to the half-court line (14 m − 1.575 m). */
export const HALF_COURT_FROM_RIM_M = 12.425;
/** Rim radius in metres; gives a fallback scale from the calibrated rim size. */
export const RIM_RADIUS_M = 0.225;

export function clampToCourtDisplay(u: number, v: number): CourtDisplayPoint {
  return {
    u: Math.min(MITJA_SIDELINE_RIGHT, Math.max(MITJA_SIDELINE_LEFT, u)),
    v: Math.min(MITJA_HALFCOURT_V, Math.max(MITJA_BASELINE_V, v)),
  };
}

function tracedArcV(u: number): number {
  const normalized = 1 - ((u - 0.5) / THREE_POINT_ARC_RX) ** 2;
  return 0.258 + THREE_POINT_ARC_RY * Math.sqrt(Math.max(0, normalized));
}

// ── 11 shooting zones ───────────────────────────────────────────────────────
export type ShootingZoneId =
  | 'corner_l'
  | 'wing_l_top'
  | 'paint_center'
  | 'wing_r_top'
  | 'corner_r'
  | 'wing_l_mid'
  | 'mid_center'
  | 'wing_r_mid'
  | 'three_l'
  | 'three_c'
  | 'three_r';

export interface ShootingZone {
  id: ShootingZoneId;
  /** Catalan zone name (same labels as CB Prat Lab's default copy). */
  label: string;
  /** Where to place the % label; computed inside the zone on the real court. */
  labelPos: CourtDisplayPoint;
}

const ZONE_DEFINITIONS: Array<{ id: ShootingZoneId; label: string }> = [
  { id: 'corner_l', label: 'Triple cantonada esquerra' },
  { id: 'wing_l_top', label: 'T2 cantonada esquerra' },
  { id: 'paint_center', label: 'Zona' },
  { id: 'wing_r_top', label: 'T2 cantonada dreta' },
  { id: 'corner_r', label: 'Triple cantonada dreta' },
  { id: 'wing_l_mid', label: 'T2 45° esquerra' },
  { id: 'mid_center', label: 'T2 central' },
  { id: 'wing_r_mid', label: 'T2 45° dreta' },
  { id: 'three_l', label: 'Triple 45° esquerra' },
  { id: 'three_c', label: 'Triple central' },
  { id: 'three_r', label: 'Triple 45° dreta' },
];

/**
 * Zone of a mitja court point following the REAL court geometry of the
 * artwork: the key rectangle and the traced 3-point line. The FT line
 * separates the paint/short wings from the mid-range ring; a 45° diagonal from
 * the rim splits the short corner wings from the angled wings. Always
 * resolves for any finite point.
 */
export function zoneIdAtCourtDisplay(u: number, v: number): ShootingZoneId {
  const cornerJunctionV = tracedArcV(THREE_POINT_CORNER_LEFT);
  if (u < THREE_POINT_CORNER_LEFT) return v <= cornerJunctionV ? 'corner_l' : 'three_l';
  if (u > THREE_POINT_CORNER_RIGHT) return v <= cornerJunctionV ? 'corner_r' : 'three_r';
  if (v >= tracedArcV(u)) {
    return u < KEY_LEFT ? 'three_l' : u > KEY_RIGHT ? 'three_r' : 'three_c';
  }
  if (u >= KEY_LEFT && u <= KEY_RIGHT) return v <= KEY_BOTTOM ? 'paint_center' : 'mid_center';
  const diagonalV = MITJA_HOOP_V + WING_DIAGONAL_SLOPE * Math.abs(u - MITJA_HOOP_U);
  return v <= diagonalV
    ? u < KEY_LEFT
      ? 'wing_l_top'
      : 'wing_r_top'
    : u < KEY_LEFT
      ? 'wing_l_mid'
      : 'wing_r_mid';
}

/** Compute a label point guaranteed inside each zone by sampling the court. */
function computeZoneLabelPositions(): Record<ShootingZoneId, CourtDisplayPoint> {
  const samples = new Map<ShootingZoneId, CourtDisplayPoint[]>();
  for (const { id } of ZONE_DEFINITIONS) samples.set(id, []);
  const cols = 220;
  const rows = 160;
  for (let row = 0; row < rows; row++) {
    const v = MITJA_BASELINE_V + ((row + 0.5) / rows) * (MITJA_HALFCOURT_V - MITJA_BASELINE_V);
    for (let col = 0; col < cols; col++) {
      const u = MITJA_SIDELINE_LEFT + ((col + 0.5) / cols) * (MITJA_SIDELINE_RIGHT - MITJA_SIDELINE_LEFT);
      samples.get(zoneIdAtCourtDisplay(u, v))!.push({ u, v });
    }
  }
  const out = {} as Record<ShootingZoneId, CourtDisplayPoint>;
  for (const { id } of ZONE_DEFINITIONS) {
    const points = samples.get(id)!;
    let cu = 0;
    let cv = 0;
    for (const p of points) {
      cu += p.u;
      cv += p.v;
    }
    cu /= points.length;
    cv /= points.length;
    // The arithmetic centroid of a concave zone can fall outside it; use the
    // sampled court point in the zone closest to that centroid.
    let best = points[0];
    let bestD = Infinity;
    for (const p of points) {
      const d = (p.u - cu) ** 2 + (p.v - cv) ** 2;
      if (d < bestD) {
        bestD = d;
        best = p;
      }
    }
    out[id] = best;
  }
  return out;
}

const ZONE_LABEL_POSITIONS = computeZoneLabelPositions();

export const SHOOTING_ZONES: ShootingZone[] = ZONE_DEFINITIONS.map(({ id, label }) => ({
  id,
  label,
  labelPos: ZONE_LABEL_POSITIONS[id],
}));

/** Solid fill colour for a zone percentage (CB Prat reference colours). */
export function zoneFillColor(pct: number | null): string {
  if (pct == null) return '#64748b';
  if (pct < 50) return '#ab261d';
  if (pct <= 70) return '#f2bf56';
  return '#56973b';
}

/** Readable text colour on top of the zone fill. */
export function zoneTextColor(pct: number | null): string {
  return pct != null && pct >= 50 && pct <= 70 ? '#1f2937' : '#ffffff';
}

export interface ZoneStats {
  made: number;
  attempted: number;
  pct: number | null;
}

// ── Calibration & projection ────────────────────────────────────────────────
export type DistancePresetId = 'ft' | 'three' | 'half' | 'custom';

export interface DistancePreset {
  id: DistancePresetId;
  label: string;
  /** Distance from the rim centre in metres (0 for custom). */
  distanceM: number;
}

export const DISTANCE_PRESETS: DistancePreset[] = [
  { id: 'ft', label: 'Tir lliure', distanceM: 4.6 },
  { id: 'three', label: 'Línia de 3', distanceM: 6.75 },
  { id: 'half', label: 'Mig camp', distanceM: 12.4 },
  { id: 'custom', label: 'Altra distància', distanceM: 0 },
];

export interface ShotMapCalibration {
  /** Shot used as the distance reference; null = rim-size automatic estimate. */
  referenceShotId: string | null;
  /** Real distance from the rim to that reference shot, in metres. */
  referenceDistanceM: number;
}

export const DEFAULT_CALIBRATION: ShotMapCalibration = {
  referenceShotId: null,
  referenceDistanceM: 0,
};

export interface ReleasePoint {
  /** Normalised camera-frame coordinates, 0..1. */
  x: number;
  y: number;
}

/** Release point stored on an automatically detected shot event, if any. */
export function releasePointFromEvent(event: ShotEvent): ReleasePoint | null {
  if (typeof event.releaseX !== 'number' || typeof event.releaseY !== 'number') return null;
  if (!Number.isFinite(event.releaseX) || !Number.isFinite(event.releaseY)) return null;
  return { x: event.releaseX, y: event.releaseY };
}

export interface ProjectedShot {
  u: number;
  v: number;
  distanceM: number;
  lateralM: number;
  calibrated: boolean;
}

/** Reference distances used to place shots relative to the drawn court lines. */
const THREE_POINT_DISTANCE_M = 6.75;
const HALF_COURT_DISTANCE_M = 12.4;

function isThreeRegion(u: number, v: number): boolean {
  if (u < THREE_POINT_CORNER_LEFT || u > THREE_POINT_CORNER_RIGHT) return true;
  return v >= tracedArcV(u);
}

/**
 * Place a shot given its polar coordinates around the hoop (distance and
 * lateral offset in metres) on the mitja court artwork. The artwork is
 * stylised, so metres are mapped relative to the drawn reference lines
 * instead of a linear scale: inside the 6.75 m three-point line points scale
 * from the rim to the drawn arc, and beyond it they extend from the arc to
 * the half-court line / sidelines. Angles are measured from the central axis
 * towards the right side of the court.
 */
function polarToCourtDisplay(distanceM: number, lateralM: number): CourtDisplayPoint {
  const radius = Math.hypot(distanceM, lateralM);
  if (radius < 1e-4) return { u: MITJA_HOOP_U, v: MITJA_HOOP_V };
  const theta = Math.atan2(lateralM, distanceM);
  const dirU = Math.sin(theta);
  const dirV = Math.cos(theta);
  const rimU = MITJA_HOOP_U;
  const rimV = MITJA_HOOP_V;

  // First crossing of the drawn 3-point line along the ray from the rim.
  const maxT = 2;
  const step = 0.004;
  let prevT = 0;
  let boundaryT = -1;
  for (let t = step; t <= maxT; t += step) {
    const u = rimU + dirU * t;
    const v = rimV + dirV * t;
    if (
      u < MITJA_SIDELINE_LEFT ||
      u > MITJA_SIDELINE_RIGHT ||
      v < MITJA_BASELINE_V ||
      v > MITJA_HALFCOURT_V
    ) {
      boundaryT = prevT;
      break;
    }
    if (isThreeRegion(u, v)) {
      let lo = prevT;
      let hi = t;
      for (let k = 0; k < 12; k++) {
        const mid = (lo + hi) / 2;
        if (isThreeRegion(rimU + dirU * mid, rimV + dirV * mid)) hi = mid;
        else lo = mid;
      }
      boundaryT = hi;
      break;
    }
    prevT = t;
  }
  if (boundaryT < 0) boundaryT = prevT;
  const boundaryU = rimU + dirU * boundaryT;
  const boundaryV = rimV + dirV * boundaryT;

  // Outer court boundary (sideline or half-court line) along the same ray.
  const edgeCandidates: number[] = [];
  if (Math.abs(dirU) > 1e-9) {
    for (const uEdge of [MITJA_SIDELINE_LEFT, MITJA_SIDELINE_RIGHT]) {
      const t = (uEdge - rimU) / dirU;
      if (t > 0) {
        const v = rimV + dirV * t;
        if (v >= MITJA_BASELINE_V && v <= MITJA_HALFCOURT_V) edgeCandidates.push(t);
      }
    }
  }
  if (Math.abs(dirV) > 1e-9) {
    for (const vEdge of [MITJA_BASELINE_V, MITJA_HALFCOURT_V]) {
      const t = (vEdge - rimV) / dirV;
      if (t > 0) {
        const u = rimU + dirU * t;
        if (u >= MITJA_SIDELINE_LEFT && u <= MITJA_SIDELINE_RIGHT) edgeCandidates.push(t);
      }
    }
  }
  const outerT = edgeCandidates.length > 0 ? Math.min(...edgeCandidates) : maxT;
  const outerU = rimU + dirU * outerT;
  const outerV = rimV + dirV * outerT;

  let u: number;
  let v: number;
  if (radius <= THREE_POINT_DISTANCE_M) {
    const k = radius / THREE_POINT_DISTANCE_M;
    u = rimU + (boundaryU - rimU) * k;
    v = rimV + (boundaryV - rimV) * k;
  } else {
    const span = Math.max(0.1, HALF_COURT_DISTANCE_M - THREE_POINT_DISTANCE_M);
    const tau = Math.min(1, (radius - THREE_POINT_DISTANCE_M) / span);
    u = boundaryU + (outerU - boundaryU) * tau;
    v = boundaryV + (outerV - boundaryV) * tau;
  }
  return clampToCourtDisplay(u, v);
}

/**
 * Project a camera-frame release point onto the half-court map.
 *
 * With a reference shot of known distance D, the image ray from the rim to
 * that shot defines the central axis and its length gives metres per image
 * unit: `distance` is the component along that ray and `lateral` the
 * perpendicular offset. Without a reference the rim radius (0.225 m) gives a
 * rough scale and shots sit on the central axis (calibrated = false).
 */
export function projectToCourt(
  release: ReleasePoint,
  rim: RimEllipse,
  frameAspect: number,
  reference: ReleasePoint | null,
  referenceDistanceM: number,
): ProjectedShot {
  const aspect = frameAspect > 0 ? frameAspect : 16 / 9;
  const dx = release.x - rim.cx;
  const dyW = (release.y - rim.cy) / aspect;

  let distanceM: number;
  let lateralM = 0;
  let calibrated = false;

  if (reference && referenceDistanceM > 0) {
    const rdx = reference.x - rim.cx;
    const rdyW = (reference.y - rim.cy) / aspect;
    const refLen = Math.hypot(rdx, rdyW);
    if (refLen > 1e-5) {
      const ux = rdx / refLen;
      const uy = rdyW / refLen;
      const scale = referenceDistanceM / refLen;
      distanceM = (dx * ux + dyW * uy) * scale;
      lateralM = (dx * uy - dyW * ux) * scale;
      calibrated = true;
    } else {
      distanceM = Math.hypot(dx, dyW) * (RIM_RADIUS_M / Math.max(rim.rx, 1e-5));
    }
  } else {
    const scale = RIM_RADIUS_M / Math.max(rim.rx, 1e-5);
    distanceM = Math.hypot(dx, dyW) * scale;
  }
  distanceM = Math.max(0, distanceM);
  const placed = polarToCourtDisplay(distanceM, lateralM);
  return { u: placed.u, v: placed.v, distanceM, lateralM, calibrated };
}

export interface MappedShot {
  event: ShotEvent;
  outcome: ShotOutcome;
  u: number;
  v: number;
  zoneId: ShootingZoneId;
  distanceM: number;
  lateralM: number;
  calibrated: boolean;
  /** True when the user dragged the dot on the court map. */
  manualPlacement: boolean;
}

/**
 * Build the list of shots placed on the half-court. Shots without a release
 * point (manual buttons) cannot be placed and are skipped. User drag
 * overrides take precedence over the computed position.
 */
export function buildShotMap(
  events: readonly ShotEvent[],
  rim: RimEllipse | null,
  frameAspect: number,
  calibration: ShotMapCalibration,
  overrides: Readonly<Record<string, CourtDisplayPoint>> = {},
): MappedShot[] {
  if (!rim || rim.rx <= 0 || rim.ry <= 0) return [];
  const referenceEvent = calibration.referenceShotId
    ? events.find((event) => event.id === calibration.referenceShotId)
    : undefined;
  const reference = referenceEvent ? releasePointFromEvent(referenceEvent) : null;
  const mapped: MappedShot[] = [];

  for (const event of events) {
    const release = releasePointFromEvent(event);
    if (!release) continue;
    let position: ProjectedShot;
    const override = overrides[event.id];
    if (override) {
      const clamped = clampToCourtDisplay(override.u, override.v);
      position = {
        u: clamped.u,
        v: clamped.v,
        distanceM: Math.max(0, ((clamped.v - MITJA_HOOP_V) / (MITJA_HALFCOURT_V - MITJA_HOOP_V)) * HALF_COURT_FROM_RIM_M),
        lateralM: ((clamped.u - MITJA_HOOP_U) / (MITJA_SIDELINE_RIGHT - MITJA_SIDELINE_LEFT)) * COURT_WIDTH_M,
        calibrated: Boolean(reference && calibration.referenceDistanceM > 0),
      };
    } else {
      position = projectToCourt(
        release,
        rim,
        frameAspect,
        reference && calibration.referenceDistanceM > 0 ? reference : null,
        calibration.referenceDistanceM,
      );
    }
    mapped.push({
      event,
      outcome: event.outcome,
      u: position.u,
      v: position.v,
      zoneId: zoneIdAtCourtDisplay(position.u, position.v),
      distanceM: position.distanceM,
      lateralM: position.lateralM,
      calibrated: position.calibrated,
      manualPlacement: Boolean(override),
    });
  }
  return mapped;
}

/** Per-zone made/attempted/percentage, keyed by zone id (all 11 zones present). */
export function computeZoneStats(shots: readonly MappedShot[]): Map<ShootingZoneId, ZoneStats> {
  const stats = new Map<ShootingZoneId, ZoneStats>();
  for (const zone of SHOOTING_ZONES) stats.set(zone.id, { made: 0, attempted: 0, pct: null });
  for (const shot of shots) {
    const zone = stats.get(shot.zoneId)!;
    zone.attempted += 1;
    if (shot.outcome === 'made') zone.made += 1;
  }
  for (const zone of stats.values()) {
    zone.pct = zone.attempted === 0 ? null : (zone.made / zone.attempted) * 100;
  }
  return stats;
}

/** Human-readable calibration summary for the UI and the PNG export. */
export function calibrationLabel(
  calibration: ShotMapCalibration,
  events: readonly ShotEvent[],
): string {
  const referenceEvent = calibration.referenceShotId
    ? events.find((event) => event.id === calibration.referenceShotId)
    : undefined;
  if (referenceEvent && calibration.referenceDistanceM > 0) {
    const index = events.indexOf(referenceEvent) + 1;
    const meters = calibration.referenceDistanceM.toLocaleString('ca-ES', { maximumFractionDigits: 2 });
    return `Calibrat amb el tir ${index} a ${meters} m`;
  }
  return 'Calibratge orientatiu (mida del cèrcol)';
}
