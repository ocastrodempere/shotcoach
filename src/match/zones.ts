// Court geometry ported from ShotCoach's src/lib/shotMap.ts (CB Prat Lab template).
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

export interface CourtDisplayPoint {
  u: number;
  v: number;
}

function tracedArcV(u: number): number {
  const normalized = 1 - ((u - 0.5) / THREE_POINT_ARC_RX) ** 2;
  return 0.258 + THREE_POINT_ARC_RY * Math.sqrt(Math.max(0, normalized));
}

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
    ? u < KEY_LEFT ? 'wing_l_top' : 'wing_r_top'
    : u < KEY_LEFT ? 'wing_l_mid' : 'wing_r_mid';
}

const ZONE_DEFINITIONS: Array<{ id: ShootingZoneId; label: string }> = [
  { id: 'corner_l', label: 'Triple esquina izq.' },
  { id: 'wing_l_top', label: 'T2 esquina izq.' },
  { id: 'paint_center', label: 'Zona' },
  { id: 'wing_r_top', label: 'T2 esquina der.' },
  { id: 'corner_r', label: 'Triple esquina der.' },
  { id: 'wing_l_mid', label: 'T2 45° izq.' },
  { id: 'mid_center', label: 'T2 central' },
  { id: 'wing_r_mid', label: 'T2 45° der.' },
  { id: 'three_l', label: 'Triple 45° izq.' },
  { id: 'three_c', label: 'Triple central' },
  { id: 'three_r', label: 'Triple 45° der.' },
];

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
    for (const p of points) { cu += p.u; cv += p.v; }
    cu /= points.length;
    cv /= points.length;
    let best = points[0];
    let bestD = Infinity;
    for (const p of points) {
      const d = (p.u - cu) ** 2 + (p.v - cv) ** 2;
      if (d < bestD) { bestD = d; best = p; }
    }
    out[id] = best;
  }
  return out;
}

const ZONE_LABEL_POSITIONS = computeZoneLabelPositions();

export const SHOOTING_ZONES = ZONE_DEFINITIONS.map(({ id, label }) => ({
  id,
  label,
  labelPos: ZONE_LABEL_POSITIONS[id],
}));

export function zoneFillColor(pct: number | null): string {
  if (pct == null) return '#64748b';
  if (pct < 50) return '#ab261d';
  if (pct <= 70) return '#f2bf56';
  return '#56973b';
}

export function zoneTextColor(pct: number | null): string {
  return pct != null && pct >= 50 && pct <= 70 ? '#1f2937' : '#ffffff';
}
