import { useEffect, useRef, useState } from 'react';
import { parabolaCoefficients, type ShotEvent, type Side } from './analytics';
import {
  CORNER_X,
  CORNER_Z,
  COURT_HALF_WIDTH,
  COURT_LENGTH,
  COURT_ZONE_LABELS,
  FULL_COURT_LENGTH,
  HOOP_X,
  HOOP_Z,
  PAINT_HALF,
  PAINT_LEN,
  RIM_RADIUS_M,
  THREE_RADIUS,
  teamHoopZ,
  zoneIdAtCourt,
} from './courtZones';
import { SHOOTING_ZONES, zoneFillColor, zoneTextColor } from './zones';

export type CourtFocus = 'all' | 'home' | 'away';

export interface ZoneStatLite {
  made: number;
  attempted: number;
  pct: number | null;
}

export function useCanvasLoop(draw: (ctx: CanvasRenderingContext2D, w: number, h: number, now: number) => void) {
  const ref = useRef<HTMLCanvasElement | null>(null);
  const drawRef = useRef(draw);
  drawRef.current = draw;
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    let raf = 0;
    let cssW = 0;
    let cssH = 0;
    let dpr = 1;
    const loop = (now: number) => {
      const rect = canvas.getBoundingClientRect();
      const w = Math.max(1, Math.round(rect.width));
      const h = Math.max(1, Math.round(rect.height));
      const nextDpr = Math.min(2, window.devicePixelRatio || 1);
      if (w !== cssW || h !== cssH || nextDpr !== dpr) {
        cssW = w;
        cssH = h;
        dpr = nextDpr;
        canvas.width = Math.round(w * dpr);
        canvas.height = Math.round(h * dpr);
      }
      const ctx = canvas.getContext('2d');
      if (ctx) {
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect(0, 0, cssW, cssH);
        drawRef.current(ctx, cssW, cssH, now);
      }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, []);
  return ref;
}

function hexToRgb(hex: string): [number, number, number] {
  const v = hex.replace('#', '');
  return [parseInt(v.slice(0, 2), 16), parseInt(v.slice(2, 4), 16), parseInt(v.slice(4, 6), 16)];
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.lineTo(x + w - radius, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + radius);
  ctx.lineTo(x + w, y + h - radius);
  ctx.quadraticCurveTo(x + w, y + h, x + w - radius, y + h);
  ctx.lineTo(x + radius, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - radius);
  ctx.lineTo(x, y + radius);
  ctx.quadraticCurveTo(x, y, x + radius, y);
  ctx.closePath();
}

interface CourtView {
  s: number;
  ox: number;
  oy: number;
  z0: number;
  z1: number;
  X: (x: number) => number;
  Y: (z: number) => number;
}

function courtView(W: number, H: number, focus: CourtFocus): CourtView {
  const pad = Math.max(8, W * 0.03);
  const z0 = focus === 'away' ? COURT_LENGTH : 0;
  const z1 = focus === 'home' ? COURT_LENGTH : FULL_COURT_LENGTH;
  const spanZ = z1 - z0;
  const s = Math.min((W - 2 * pad) / (2 * COURT_HALF_WIDTH), (H - 2 * pad) / spanZ);
  const ox = W / 2;
  const oy = pad + (H - 2 * pad - spanZ * s) / 2;
  return { s, ox, oy, z0, z1, X: (x) => ox + x * s, Y: (z) => oy + (z - z0) * s };
}

let maskCanvas: HTMLCanvasElement | null = null;

function buildZoneMask(stats: Map<string, ZoneStatLite>): HTMLCanvasElement | null {
  const mw = 240;
  const mh = 224;
  if (!maskCanvas) maskCanvas = document.createElement('canvas');
  if (maskCanvas.width !== mw || maskCanvas.height !== mh) {
    maskCanvas.width = mw;
    maskCanvas.height = mh;
  }
  const mctx = maskCanvas.getContext('2d');
  if (!mctx) return null;
  const img = mctx.createImageData(mw, mh);
  const data = img.data;
  const rgb = new Map<string, [number, number, number]>();
  for (const z of SHOOTING_ZONES) {
    const st = stats.get(z.id);
    if (st && st.attempted > 0 && st.pct != null) rgb.set(z.id, hexToRgb(zoneFillColor(st.pct)));
  }
  for (let y = 0; y < mh; y++) {
    const z = ((y + 0.5) / mh) * COURT_LENGTH;
    for (let x = 0; x < mw; x++) {
      const cx = -COURT_HALF_WIDTH + ((x + 0.5) / mw) * 2 * COURT_HALF_WIDTH;
      const c = rgb.get(zoneIdAtCourt(cx, z));
      if (!c) continue;
      const idx = (y * mw + x) * 4;
      data[idx] = c[0];
      data[idx + 1] = c[1];
      data[idx + 2] = c[2];
      data[idx + 3] = 120;
    }
  }
  mctx.putImageData(img, 0, 0);
  return maskCanvas;
}

function drawZoneOverlay(
  ctx: CanvasRenderingContext2D,
  view: CourtView,
  stats: Map<string, ZoneStatLite>,
  side: Side,
  focus: CourtFocus,
) {
  if (side === 'home' && focus === 'away') return;
  if (side === 'away' && focus === 'home') return;
  const mask = buildZoneMask(stats);
  if (!mask) return;
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  if (side === 'home') {
    ctx.drawImage(mask, view.X(-COURT_HALF_WIDTH), view.Y(0), 2 * COURT_HALF_WIDTH * view.s, COURT_LENGTH * view.s);
  } else {
    ctx.translate(view.X(0), view.Y(FULL_COURT_LENGTH));
    ctx.scale(-view.s, -view.s);
    ctx.drawImage(mask, -COURT_HALF_WIDTH, 0, 2 * COURT_HALF_WIDTH, COURT_LENGTH);
  }
  ctx.restore();
}

function drawCourtLines(ctx: CanvasRenderingContext2D, view: CourtView, W: number, H: number, focus: CourtFocus) {
  const cs = getComputedStyle(ctx.canvas);
  const surface = cs.getPropertyValue('--surface').trim() || '#fbfaf6';
  const paper2 = cs.getPropertyValue('--paper-2').trim() || '#e6e2d5';
  const ink = cs.getPropertyValue('--ink').trim() || '#14191f';
  const ink3 = cs.getPropertyValue('--ink-3').trim() || '#5c6672';
  const { s, X, Y, z0, z1 } = view;

  ctx.fillStyle = surface;
  ctx.fillRect(0, 0, W, H);

  // Floor
  ctx.fillStyle = paper2;
  ctx.fillRect(X(-COURT_HALF_WIDTH), Y(z0), 2 * COURT_HALF_WIDTH * s, (z1 - z0) * s);

  ctx.save();
  ctx.beginPath();
  ctx.rect(X(-COURT_HALF_WIDTH), Y(z0), 2 * COURT_HALF_WIDTH * s, (z1 - z0) * s);
  ctx.clip();

  // Paint fills on both ends
  ctx.save();
  ctx.fillStyle = ink;
  ctx.globalAlpha = 0.07;
  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : FULL_COURT_LENGTH;
    const dir = end === 0 ? 1 : -1;
    const za = baseZ;
    const zb = baseZ + dir * PAINT_LEN;
    ctx.fillRect(X(-PAINT_HALF), Y(Math.min(za, zb)), 2 * PAINT_HALF * s, Math.abs(zb - za) * s);
  }
  ctx.restore();

  ctx.save();
  ctx.strokeStyle = ink;
  ctx.lineWidth = Math.max(1.2, s * 0.045);
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';

  // Boundary of the visible court
  ctx.strokeRect(X(-COURT_HALF_WIDTH), Y(z0), 2 * COURT_HALF_WIDTH * s, (z1 - z0) * s);
  // Half-court line + centre circle
  ctx.beginPath();
  ctx.moveTo(X(-COURT_HALF_WIDTH), Y(COURT_LENGTH));
  ctx.lineTo(X(COURT_HALF_WIDTH), Y(COURT_LENGTH));
  ctx.stroke();
  ctx.beginPath();
  ctx.arc(X(0), Y(COURT_LENGTH), 1.8 * s, 0, Math.PI * 2);
  ctx.stroke();

  const junction = Math.atan2(CORNER_X, CORNER_Z - HOOP_Z);
  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : FULL_COURT_LENGTH;
    const dir = end === 0 ? 1 : -1;
    const zAt = (offset: number) => baseZ + dir * offset;
    // Paint
    const pA = zAt(0);
    const pB = zAt(PAINT_LEN);
    ctx.strokeRect(X(-PAINT_HALF), Y(Math.min(pA, pB)), 2 * PAINT_HALF * s, Math.abs(pB - pA) * s);
    // Free-throw circle
    ctx.beginPath();
    ctx.arc(X(0), Y(zAt(PAINT_LEN)), 1.8 * s, 0, Math.PI * 2);
    ctx.stroke();
    // Three-point line: corners + arc
    ctx.beginPath();
    ctx.moveTo(X(-CORNER_X), Y(zAt(0)));
    ctx.lineTo(X(-CORNER_X), Y(zAt(CORNER_Z)));
    ctx.moveTo(X(CORNER_X), Y(zAt(0)));
    ctx.lineTo(X(CORNER_X), Y(zAt(CORNER_Z)));
    ctx.stroke();
    const midAngle = dir === 1 ? Math.PI / 2 : -Math.PI / 2;
    ctx.beginPath();
    ctx.arc(X(HOOP_X), Y(zAt(HOOP_Z)), THREE_RADIUS * s, midAngle - junction, midAngle + junction);
    ctx.stroke();
    // Restricted-area arc
    ctx.beginPath();
    ctx.arc(X(HOOP_X), Y(zAt(HOOP_Z)), 1.25 * s, midAngle - Math.PI / 2, midAngle + Math.PI / 2);
    ctx.stroke();
    // Backboard + rim
    ctx.save();
    ctx.strokeStyle = ink3;
    ctx.lineWidth = Math.max(1.4, s * 0.05);
    ctx.beginPath();
    ctx.moveTo(X(-0.9), Y(zAt(1.2)));
    ctx.lineTo(X(0.9), Y(zAt(1.2)));
    ctx.stroke();
    ctx.strokeStyle = '#c2410c';
    ctx.lineWidth = Math.max(1.6, s * 0.06);
    ctx.beginPath();
    ctx.arc(X(HOOP_X), Y(zAt(HOOP_Z)), RIM_RADIUS_M * s, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }
  ctx.restore();
  ctx.restore();
  void focus;
}

function drawZoneLabels(
  ctx: CanvasRenderingContext2D,
  view: CourtView,
  stats: Map<string, ZoneStatLite>,
  side: Side,
  scale: number,
  focus: CourtFocus,
) {
  if (side === 'home' && focus === 'away') return;
  if (side === 'away' && focus === 'home') return;
  for (const z of SHOOTING_ZONES) {
    const st = stats.get(z.id);
    if (!st || st.attempted === 0 || st.pct == null) continue;
    const pos = COURT_ZONE_LABELS[z.id];
    if (!pos) continue;
    const wx = side === 'home' ? pos.x : -pos.x;
    const wz = side === 'home' ? pos.z : FULL_COURT_LENGTH - pos.z;
    const x = view.X(wx);
    const y = view.Y(wz);
    const pctText = `${Math.round(st.pct)}%`;
    const subText = `${st.made}/${st.attempted}`;
    const fs = Math.max(11, 14 * scale);
    const subFs = Math.max(8, 9.5 * scale);
    ctx.save();
    ctx.font = `800 ${fs}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
    const w1 = ctx.measureText(pctText).width;
    ctx.font = `600 ${subFs}px 'Barlow', system-ui, sans-serif`;
    const w2 = ctx.measureText(subText).width;
    const bw = Math.max(w1, w2) + 12 * scale;
    const bh = fs + subFs + 9 * scale;
    roundRect(ctx, x - bw / 2, y - bh / 2, bw, bh, 7 * scale);
    ctx.fillStyle = zoneFillColor(st.pct);
    ctx.globalAlpha = 0.94;
    ctx.fill();
    ctx.globalAlpha = 1;
    ctx.fillStyle = zoneTextColor(st.pct);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.font = `800 ${fs}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
    ctx.fillText(pctText, x, y - subFs * 0.45);
    ctx.font = `600 ${subFs}px 'Barlow', system-ui, sans-serif`;
    ctx.fillText(subText, x, y + fs * 0.58);
    ctx.restore();
  }
}

function drawBall(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, alpha: number) {
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.beginPath();
  ctx.arc(x, y, r, 0, Math.PI * 2);
  ctx.fillStyle = '#f97316';
  ctx.fill();
  ctx.lineWidth = Math.max(1, r * 0.16);
  ctx.strokeStyle = '#7c2d12';
  ctx.stroke();
  ctx.save();
  ctx.beginPath();
  ctx.arc(x, y, r, 0, Math.PI * 2);
  ctx.clip();
  ctx.lineWidth = Math.max(0.8, r * 0.13);
  ctx.strokeStyle = '#7c2d12';
  ctx.beginPath();
  ctx.moveTo(x - r, y);
  ctx.lineTo(x + r, y);
  ctx.stroke();
  ctx.beginPath();
  ctx.moveTo(x, y - r);
  ctx.lineTo(x, y + r);
  ctx.stroke();
  ctx.beginPath();
  ctx.ellipse(x - r * 0.95, y, r * 0.72, r * 1.05, 0, 0, Math.PI * 2);
  ctx.stroke();
  ctx.beginPath();
  ctx.ellipse(x + r * 0.95, y, r * 0.72, r * 1.05, 0, 0, Math.PI * 2);
  ctx.stroke();
  ctx.restore();
  ctx.beginPath();
  ctx.arc(x - r * 0.32, y - r * 0.34, r * 0.22, 0, Math.PI * 2);
  ctx.fillStyle = 'rgba(255,255,255,0.55)';
  ctx.fill();
  ctx.restore();
}

function drawDot(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  made: boolean,
  r: number,
  pop: number,
  selected: boolean,
) {
  if (pop <= 0.01) return;
  const rr = r * pop;
  ctx.save();
  if (selected) {
    ctx.beginPath();
    ctx.arc(x, y, rr + 6, 0, Math.PI * 2);
    ctx.strokeStyle = '#6535e0';
    ctx.lineWidth = 2.5;
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.arc(x, y, rr, 0, Math.PI * 2);
  if (made) {
    ctx.fillStyle = '#1b7a44';
    ctx.fill();
    ctx.lineWidth = 1.6;
    ctx.strokeStyle = '#ffffff';
    ctx.stroke();
  } else {
    ctx.fillStyle = 'rgba(255,255,255,0.9)';
    ctx.fill();
    ctx.lineWidth = 2.4;
    ctx.strokeStyle = '#b3261e';
    ctx.stroke();
    const k = rr * 0.42;
    ctx.beginPath();
    ctx.moveTo(x - k, y - k);
    ctx.lineTo(x + k, y + k);
    ctx.moveTo(x + k, y - k);
    ctx.lineTo(x - k, y + k);
    ctx.lineWidth = 1.8;
    ctx.strokeStyle = '#b3261e';
    ctx.stroke();
  }
  ctx.restore();
}

function easeOutBack(t: number): number {
  const c1 = 1.70158;
  const c3 = c1 + 1;
  return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
}

function shotCourt(shot: ShotEvent): { x: number; z: number } {
  let raw: { x: number; z: number };
  if (typeof shot.courtX === 'number' && typeof shot.courtZ === 'number') raw = { x: shot.courtX, z: shot.courtZ };
  else raw = { x: (shot.u - 0.5) * 2 * COURT_HALF_WIDTH, z: shot.v * COURT_LENGTH };
  return shot.team === 'away' ? { x: -raw.x, z: FULL_COURT_LENGTH - raw.z } : raw;
}

function shotTarget(shot: ShotEvent): { x: number; z: number } {
  let raw: { x: number; z: number };
  if (shot.outcome === 'made') raw = { x: HOOP_X, z: HOOP_Z };
  else if (typeof shot.targetCourtX === 'number' && typeof shot.targetCourtZ === 'number') {
    raw = { x: shot.targetCourtX, z: shot.targetCourtZ };
  } else raw = { x: HOOP_X, z: HOOP_Z };
  return shot.team === 'away' ? { x: -raw.x, z: FULL_COURT_LENGTH - raw.z } : raw;
}

function drawShotAnimation(
  ctx: CanvasRenderingContext2D,
  view: CourtView,
  shot: ShotEvent,
  animStart: number | null,
  animDuration: number | null,
  now: number,
  scale: number,
) {
  const rel = shotCourt(shot);
  const tgt = shotTarget(shot);
  const hoop = { x: HOOP_X, z: teamHoopZ(shot.team) };
  const x0 = view.X(rel.x);
  const y0 = view.Y(rel.z);
  const x1 = view.X(tgt.x);
  const y1 = view.Y(tgt.z);
  const lift = Math.min(
    110 * scale,
    Math.max(16 * scale, (shot.parabola.apexHeightM - shot.parabola.releaseHeightM) * view.s * 0.55),
  );
  const dur = animDuration && animDuration > 0 ? animDuration : 800;
  const elapsed = animStart != null ? now - animStart : dur + 5000;
  const p = Math.min(1, Math.max(0, elapsed / dur));
  const q = Math.min(1, Math.max(0, (elapsed - dur) / (dur * 0.38)));
  const color = shot.outcome === 'made' ? '#1b7a44' : '#b3261e';
  const pointAt = (t: number): [number, number] => {
    const gx = x0 + (x1 - x0) * t;
    const gy = y0 + (y1 - y0) * t;
    return [gx, gy - Math.sin(Math.PI * t) * lift];
  };

  ctx.save();
  ctx.beginPath();
  for (let i = 0; i <= 32; i++) {
    const [px, py] = pointAt(i / 32);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  ctx.setLineDash([5 * scale, 5 * scale]);
  ctx.lineWidth = 1.6 * scale;
  ctx.strokeStyle = color;
  ctx.globalAlpha = 0.3;
  ctx.stroke();
  ctx.restore();

  if (p > 0) {
    ctx.save();
    ctx.beginPath();
    const steps = Math.max(2, Math.round(36 * p));
    for (let i = 0; i <= steps; i++) {
      const [px, py] = pointAt((i / steps) * p);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.lineWidth = 3.4 * scale;
    ctx.strokeStyle = color;
    ctx.shadowColor = color;
    ctx.shadowBlur = 10 * scale;
    ctx.globalAlpha = 0.95;
    ctx.stroke();
    ctx.restore();
  }

  ctx.save();
  ctx.beginPath();
  ctx.arc(x0, y0, 4 * scale, 0, Math.PI * 2);
  ctx.fillStyle = '#ffffff';
  ctx.fill();
  ctx.lineWidth = 2 * scale;
  ctx.strokeStyle = color;
  ctx.stroke();
  ctx.restore();

  const rimX = view.X(hoop.x);
  const rimY = view.Y(hoop.z);
  ctx.save();
  const pulse = p >= 1 ? 1 - q : 0.5 + 0.5 * Math.sin(now / 180);
  ctx.beginPath();
  ctx.arc(rimX, rimY, 15 * scale, 0, Math.PI * 2);
  ctx.strokeStyle = color;
  ctx.globalAlpha = 0.22 + 0.45 * pulse;
  ctx.lineWidth = 2.4 * scale;
  ctx.stroke();
  ctx.restore();

  const gx = x0 + (x1 - x0) * p;
  const gy = y0 + (y1 - y0) * p;
  const [bx, by] = pointAt(p);
  const ballR = 7.2 * scale;
  if (p < 1 || q < 1) {
    ctx.save();
    const shrink = 1 - 0.3 * Math.sin(Math.PI * p);
    ctx.beginPath();
    ctx.ellipse(gx, gy, ballR * shrink, ballR * 0.55 * shrink, 0, 0, Math.PI * 2);
    ctx.fillStyle = `rgba(15, 23, 42, ${0.22 * (1 - 0.45 * Math.sin(Math.PI * p))})`;
    ctx.fill();
    ctx.restore();
    let drawX = bx;
    let drawY = by;
    let alpha = 1;
    let r = ballR;
    if (p >= 1) {
      if (shot.outcome === 'made') {
        drawX = x1;
        drawY = y1 + q * 12 * scale;
        r = ballR * (1 - 0.55 * q);
        alpha = 1 - 0.75 * q;
      } else {
        const dx = x1 - x0;
        const dy = y1 - y0;
        const len = Math.hypot(dx, dy) || 1;
        drawX = x1 + (dx / len) * 30 * scale * q;
        drawY = y1 + (dy / len) * 30 * scale * q - Math.sin(Math.PI * q) * 16 * scale;
        alpha = 1 - 0.55 * q;
      }
    }
    drawBall(ctx, drawX, drawY, r, alpha);
  }

  if (p >= 1 && q < 1) {
    const label = shot.outcome === 'made' ? `+${shot.points}` : 'Fallo';
    ctx.save();
    ctx.globalAlpha = 1 - q;
    ctx.font = `800 ${16 * scale}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const ty = rimY - 26 * scale - q * 22 * scale;
    ctx.lineWidth = 4 * scale;
    ctx.strokeStyle = 'rgba(255,255,255,0.95)';
    ctx.strokeText(label, rimX, ty);
    ctx.fillStyle = color;
    ctx.fillText(label, rimX, ty);
    ctx.restore();
  }
}

export interface CourtMapProps {
  dots: ShotEvent[];
  dotAppear?: Map<string, number>;
  activeShot?: ShotEvent | null;
  animStart?: number | null;
  animDuration?: number | null;
  selectedShotId?: string | null;
  zoneStats?: Map<string, ZoneStatLite> | null;
  awayZoneStats?: Map<string, ZoneStatLite> | null;
  focus?: CourtFocus;
  showZones?: boolean;
  showLabels?: boolean;
  showDots?: boolean;
  onSelectShot?: (shot: ShotEvent) => void;
  ariaLabel?: string;
}

export function CourtMap(props: CourtMapProps) {
  const {
    dots,
    dotAppear,
    activeShot,
    animStart,
    animDuration,
    selectedShotId,
    zoneStats,
    awayZoneStats,
    focus = 'all',
    showZones,
    showLabels,
    showDots = true,
    onSelectShot,
    ariaLabel,
  } = props;
  const dotsRef = useRef(dots);
  dotsRef.current = dots;
  const focusRef = useRef(focus);
  focusRef.current = focus;
  const viewRef = useRef<CourtView | null>(null);
  // Keyboard focus ring: arrow keys walk the shots, Enter/Space selects (#27).
  const [keyId, setKeyId] = useState<string | null>(null);
  const keyIdRef = useRef<string | null>(null);
  keyIdRef.current = keyId;

  const ref = useCanvasLoop((ctx, W, H, now) => {
    const f = focusRef.current;
    const view = courtView(W, H, f);
    viewRef.current = view;
    drawCourtLines(ctx, view, W, H, f);
    const scale = Math.max(0.62, Math.min(1.35, W / 700));
    if (showZones && zoneStats) drawZoneOverlay(ctx, view, zoneStats, 'home', f);
    if (showZones && awayZoneStats) drawZoneOverlay(ctx, view, awayZoneStats, 'away', f);
    if (showDots) {
      for (const s of dots) {
        if (f !== 'all' && s.team !== f) continue;
        if (activeShot && s.id === activeShot.id) {
          const p = animStart != null && animDuration ? (now - animStart) / animDuration : 1;
          if (p < 1) continue;
        }
        const appear = dotAppear?.get(s.id);
        let pop = 1;
        if (appear != null) {
          const k = Math.min(1, Math.max(0, (now - appear) / 260));
          pop = k <= 0 ? 0 : easeOutBack(k);
        }
        const pos = shotCourt(s);
        drawDot(
          ctx,
          view.X(pos.x),
          view.Y(pos.z),
          s.outcome === 'made',
          5.2 * scale,
          pop,
          s.id === selectedShotId || s.id === keyIdRef.current,
        );
      }
    }
    if (showZones && showLabels) {
      if (zoneStats) drawZoneLabels(ctx, view, zoneStats, 'home', scale, f);
      if (awayZoneStats) drawZoneLabels(ctx, view, awayZoneStats, 'away', scale, f);
    }
    if (activeShot && (f === 'all' || activeShot.team === f)) {
      drawShotAnimation(ctx, view, activeShot, animStart ?? null, animDuration ?? null, now, scale);
    }
  });

  const handleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!onSelectShot) return;
    const canvas = e.currentTarget;
    const rect = canvas.getBoundingClientRect();
    const f = focusRef.current;
    const view = courtView(rect.width, rect.height, f);
    const x = e.clientX - rect.left;
    const y = e.clientY - rect.top;
    let best: ShotEvent | null = null;
    let bestD = 18;
    for (const s of dotsRef.current) {
      if (f !== 'all' && s.team !== f) continue;
      const pos = shotCourt(s);
      const d = Math.hypot(view.X(pos.x) - x, view.Y(pos.z) - y);
      if (d < bestD) {
        bestD = d;
        best = s;
      }
    }
    if (best) onSelectShot(best);
  };

  const selectable = (): ShotEvent[] => {
    const f = focusRef.current;
    return dotsRef.current.filter((s) => f === 'all' || s.team === f);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    if (!onSelectShot) return;
    const list = selectable();
    if (list.length === 0) return;
    const idx = keyId ? list.findIndex((s) => s.id === keyId) : -1;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown' || e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault();
      const dir = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1;
      const next = idx < 0 ? (dir === 1 ? 0 : list.length - 1) : (idx + dir + list.length) % list.length;
      setKeyId(list[next].id);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      const shot = keyId ? list.find((s) => s.id === keyId) : list[0];
      if (shot) onSelectShot(shot);
    } else if (e.key === 'Escape') {
      setKeyId(null);
    }
  };

  return (
    <canvas
      ref={ref}
      className={`court-map-canvas${focus !== 'all' ? ' focused' : ''}`}
      aria-label={
        (ariaLabel ?? 'Mapa de tiro: pista completa con dos aros, zonas y puntos de tiro') +
        (onSelectShot ? '. Usa las flechas para recorrer los tiros y Enter para seleccionarlo.' : '')
      }
      role={onSelectShot ? 'application' : 'img'}
      tabIndex={onSelectShot ? 0 : undefined}
      onClick={handleClick}
      onKeyDown={handleKeyDown}
      onBlur={() => setKeyId(null)}
      style={onSelectShot ? { cursor: 'pointer' } : undefined}
    />
  );
}

export interface ParabolaViewProps {
  shot: ShotEvent | null;
  animStart?: number | null;
  animDuration?: number | null;
}

export function ParabolaView({ shot, animStart, animDuration }: ParabolaViewProps) {
  const ref = useCanvasLoop((ctx, W, H, now) => {
    const cs = getComputedStyle(ctx.canvas);
    const inkMuted = cs.getPropertyValue('--ink-muted').trim() || '#737373';
    const inkSoft = cs.getPropertyValue('--ink-soft').trim() || '#525252';
    const line = cs.getPropertyValue('--line').trim() || '#e5e5e5';
    if (!shot) {
      ctx.fillStyle = inkMuted;
      ctx.font = '600 12px Barlow, system-ui, sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('Selecciona un tiro para ver su parábola', W / 2, H / 2);
      return;
    }
    const { a, b, c, d } = parabolaCoefficients(shot);
    const apexX = Math.min(d, Math.max(0, -b / (2 * a)));
    const apexY = c + b * apexX + a * apexX * apexX;
    const xMax = Math.max(5.5, Math.ceil((d + 0.6) * 2) / 2);
    const yMax = Math.max(6.2, Math.ceil((apexY + 0.7) * 2) / 2);
    const padL = 34;
    const padR = 14;
    const padT = 18;
    const padB = 26;
    const plotW = W - padL - padR;
    const plotH = H - padT - padB;
    const X = (x: number) => padL + (x / xMax) * plotW;
    const Y = (y: number) => padT + (1 - y / yMax) * plotH;

    ctx.save();
    ctx.font = '600 9.5px Barlow, system-ui, sans-serif';
    ctx.fillStyle = inkMuted;
    ctx.strokeStyle = line;
    ctx.lineWidth = 1;
    for (let y = 0; y <= yMax; y += 2) {
      ctx.beginPath();
      ctx.moveTo(padL, Y(y));
      ctx.lineTo(W - padR, Y(y));
      ctx.stroke();
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(`${y} m`, padL - 6, Y(y));
    }
    for (let x = 0; x <= xMax; x += 2) {
      ctx.beginPath();
      ctx.moveTo(X(x), padT);
      ctx.lineTo(X(x), H - padB);
      ctx.stroke();
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(`${x}`, X(x), H - padB + 5);
    }
    ctx.textAlign = 'right';
    ctx.fillText('m', W - padR, H - padB + 5);
    ctx.restore();

    ctx.save();
    ctx.strokeStyle = inkSoft;
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(padL, Y(0));
    ctx.lineTo(W - padR, Y(0));
    ctx.stroke();
    ctx.restore();

    const rimX = X(d);
    const rimY = Y(3.05);
    const rimHalf = (0.225 / xMax) * plotW;
    ctx.save();
    ctx.strokeStyle = inkSoft;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(X(d + 0.375), Y(2.9));
    ctx.lineTo(X(d + 0.375), Y(3.95));
    ctx.stroke();
    ctx.strokeStyle = '#f97316';
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(rimX - rimHalf, rimY);
    ctx.lineTo(rimX + rimHalf, rimY);
    ctx.stroke();
    ctx.strokeStyle = inkMuted;
    ctx.lineWidth = 1;
    for (let i = -1; i <= 1; i++) {
      ctx.beginPath();
      ctx.moveTo(rimX + i * rimHalf * 0.85, rimY);
      ctx.lineTo(rimX + i * rimHalf * 0.45, rimY + 0.32 * (plotH / yMax));
      ctx.stroke();
    }
    ctx.restore();

    const tan = Math.tan((shot.parabola.entryAngleDeg * Math.PI) / 180);
    ctx.save();
    ctx.strokeStyle = inkMuted;
    ctx.lineWidth = 1.2;
    ctx.setLineDash([4, 4]);
    ctx.beginPath();
    ctx.moveTo(rimX, rimY);
    ctx.lineTo(X(d - 0.85), Y(3.05 + tan * 0.85));
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.beginPath();
    ctx.arc(rimX, rimY, 22, Math.PI, Math.PI + Math.atan(tan));
    ctx.stroke();
    ctx.fillStyle = inkSoft;
    ctx.font = '700 10px Barlow Condensed, Barlow, system-ui, sans-serif';
    ctx.textAlign = 'right';
    ctx.textBaseline = 'bottom';
    ctx.fillText(`${shot.parabola.entryAngleDeg.toFixed(0)}°`, rimX - 8, rimY - 14);
    ctx.restore();

    const color = shot.outcome === 'made' ? '#1b7a44' : '#b3261e';
    const curveY = (x: number) => c + b * x + a * x * x;
    const dur = animDuration && animDuration > 0 ? animDuration : 800;
    const elapsed = animStart != null ? now - animStart : dur + 5000;
    const p = Math.min(1, Math.max(0, elapsed / dur));
    const q = Math.min(1, Math.max(0, (elapsed - dur) / (dur * 0.38)));
    ctx.save();
    ctx.beginPath();
    for (let i = 0; i <= 48; i++) {
      const x = (i / 48) * d;
      if (i === 0) ctx.moveTo(X(x), Y(curveY(x)));
      else ctx.lineTo(X(x), Y(curveY(x)));
    }
    ctx.setLineDash([5, 5]);
    ctx.lineWidth = 1.6;
    ctx.strokeStyle = color;
    ctx.globalAlpha = 0.35;
    ctx.stroke();
    ctx.restore();

    if (p > 0) {
      ctx.save();
      ctx.beginPath();
      const steps = Math.max(2, Math.round(48 * p));
      for (let i = 0; i <= steps; i++) {
        const x = (i / steps) * d * p;
        if (i === 0) ctx.moveTo(X(x), Y(curveY(x)));
        else ctx.lineTo(X(x), Y(curveY(x)));
      }
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.lineWidth = 3;
      ctx.strokeStyle = color;
      ctx.shadowColor = color;
      ctx.shadowBlur = 8;
      ctx.stroke();
      ctx.restore();
    }

    ctx.save();
    ctx.fillStyle = inkSoft;
    ctx.font = '700 10px Barlow Condensed, Barlow, system-ui, sans-serif';
    ctx.textAlign = 'left';
    ctx.textBaseline = 'bottom';
    ctx.beginPath();
    ctx.arc(X(0), Y(c), 3.5, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
    ctx.fillStyle = inkSoft;
    ctx.fillText(`Salida ${shot.parabola.releaseHeightM.toFixed(2)} m`, X(0) + 6, Y(c) - 4);
    ctx.strokeStyle = inkMuted;
    ctx.setLineDash([3, 3]);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(X(apexX), Y(apexY));
    ctx.lineTo(X(apexX), Y(0));
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.beginPath();
    ctx.arc(X(apexX), Y(apexY), 3.5, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
    ctx.fillStyle = inkSoft;
    ctx.textAlign = 'center';
    ctx.fillText(`Apex ${apexY.toFixed(2)} m`, X(apexX), Y(apexY) - 6);
    ctx.restore();

    if (p < 1 || q < 1) {
      let bx = p * d;
      let by = curveY(bx);
      let alpha = 1;
      let r = 7;
      if (p >= 1) {
        if (shot.outcome === 'made') {
          bx = d;
          by = 3.05 - q * 0.55;
          r = 7 * (1 - 0.5 * q);
          alpha = 1 - 0.75 * q;
        } else {
          bx = d + q * 0.45;
          by = 3.05 + Math.sin(Math.PI * q) * 0.3;
          alpha = 1 - 0.55 * q;
        }
      }
      drawBall(ctx, X(bx), Y(by), r, alpha);
    }
  });

  return <canvas ref={ref} className="parabola-canvas" aria-label="Parábola del tiro en alzado" />;
}
