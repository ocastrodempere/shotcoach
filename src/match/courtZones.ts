// Real FIBA half-court geometry (metres) and the 12 shooting zones.
// Court frame: x across the width (-7.5 left .. +7.5 right), z from the
// baseline (0) to half-court (14). Mirrors src/shotcoach/match.py.
export const HOOP_X = 0;
export const HOOP_Z = 1.575;
export const RIM_RADIUS_M = 0.225;
export const RIM_HEIGHT = 3.05;
export const COURT_HALF_WIDTH = 7.5;
export const COURT_LENGTH = 14;
export const FULL_COURT_LENGTH = 28;
export const OPPOSITE_HOOP_Z = FULL_COURT_LENGTH - HOOP_Z;
export const PAINT_HALF = 2.45;
export const PAINT_LEN = 5.8;
export const THREE_RADIUS = 6.75;
export const CORNER_X = 6.6;
export const CORNER_Z = HOOP_Z + Math.sqrt(THREE_RADIUS * THREE_RADIUS - CORNER_X * CORNER_X);

export function zoneIdAtCourt(x: number, z: number): string {
  const dx = x - HOOP_X;
  const dz = z - HOOP_Z;
  const dist = Math.hypot(dx, dz);
  if (Math.abs(x) >= CORNER_X && z <= CORNER_Z) return x < 0 ? 'corner_l' : 'corner_r';
  if (dist > THREE_RADIUS) {
    if (Math.abs(x) <= PAINT_HALF) return 'three_c';
    return x < 0 ? 'three_l' : 'three_r';
  }
  if (Math.abs(x) <= PAINT_HALF) return z <= PAINT_LEN ? 'paint_center' : 'mid_center';
  if (z - HOOP_Z <= Math.abs(x)) return x < 0 ? 'wing_l_top' : 'wing_r_top';
  return x < 0 ? 'wing_l_mid' : 'wing_r_mid';
}

export function teamHoopZ(side: 'home' | 'away'): number {
  return side === 'home' ? HOOP_Z : OPPOSITE_HOOP_Z;
}

/** Map a calibrated-hoop court point to its display position on the full court.
 * Home shots stay on the calibrated hoop; away shots are mirrored to the
 * opposite hoop: (x, z) -> (-x, 28 - z). */
export function displayCourtPoint(x: number, z: number, side: 'home' | 'away'): { x: number; z: number } {
  return side === 'away' ? { x: -x, z: FULL_COURT_LENGTH - z } : { x, z };
}

export function zoneIdAtFullCourt(x: number, z: number): string {
  if (z > COURT_LENGTH) return zoneIdAtCourt(-x, FULL_COURT_LENGTH - z);
  return zoneIdAtCourt(x, z);
}

export function shotTypeAtCourt(x: number, z: number): '2P' | '3P' {
  const zone = zoneIdAtCourt(x, z);
  return zone === 'corner_l' || zone === 'corner_r' || zone === 'three_l' || zone === 'three_c' || zone === 'three_r' ? '3P' : '2P';
}

const ZONE_IDS = [
  'paint_center',
  'wing_l_top',
  'wing_r_top',
  'wing_l_mid',
  'wing_r_mid',
  'mid_center',
  'corner_l',
  'corner_r',
  'three_l',
  'three_c',
  'three_r',
];

function computeLabelPositions(): Record<string, { x: number; z: number }> {
  const samples = new Map<string, Array<{ x: number; z: number }>>();
  for (const id of ZONE_IDS) samples.set(id, []);
  const cols = 180;
  const rows = 168;
  for (let row = 0; row < rows; row++) {
    const z = ((row + 0.5) / rows) * COURT_LENGTH;
    for (let col = 0; col < cols; col++) {
      const x = -COURT_HALF_WIDTH + ((col + 0.5) / cols) * 2 * COURT_HALF_WIDTH;
      samples.get(zoneIdAtCourt(x, z))!.push({ x, z });
    }
  }
  const out: Record<string, { x: number; z: number }> = {};
  for (const id of ZONE_IDS) {
    const pts = samples.get(id)!;
    let cx = 0;
    let cz = 0;
    for (const p of pts) {
      cx += p.x;
      cz += p.z;
    }
    cx /= pts.length;
    cz /= pts.length;
    let best = pts[0];
    let bestD = Infinity;
    for (const p of pts) {
      const d = (p.x - cx) ** 2 + (p.z - cz) ** 2;
      if (d < bestD) {
        bestD = d;
        best = p;
      }
    }
    out[id] = best;
  }
  return out;
}

export const COURT_ZONE_LABELS = computeLabelPositions();

export function xfgFor(shotType: '2P' | '3P' | 'FT', zone: string, distanceM: number): number {
  if (shotType === 'FT') return 0.76;
  if (shotType === '3P') {
    const base = zone === 'corner_l' || zone === 'corner_r' ? 0.37 : 0.36;
    const v = base - 0.025 * Math.max(0, distanceM - THREE_RADIUS);
    return Math.round(Math.min(0.4, Math.max(0.22, v)) * 1000) / 1000;
  }
  const v = 0.58 - 0.035 * Math.max(0, distanceM - 1.5);
  return Math.round(Math.min(0.6, Math.max(0.3, v)) * 1000) / 1000;
}
