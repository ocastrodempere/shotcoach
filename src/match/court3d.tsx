import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ShotEvent, Side } from './analytics';
import { useCanvasLoop } from './court';
import {
  FULL_COURT_LENGTH,
  HOOP_Z,
  OPPOSITE_HOOP_Z,
  teamHoopZ,
} from './courtZones';
import { IconReset } from './icons';
import { MATCH, playerNumber } from './ui';

export interface Vec3 {
  x: number;
  y: number;
  z: number;
}

export type CourtFocus = 'all' | 'home' | 'away';

const HOOP_Y = 3.05;
const RIM_R = 0.225;
const HALF_W = 7.5;
const LEN = FULL_COURT_LENGTH;
const HALF_LEN = LEN / 2;
const PAINT_HALF = 2.45;
const PAINT_LEN = 5.8;
const FT_R = 1.8;
const THREE_R = 6.75;
const CORNER_X = 6.6;
const CORNER_Z = HOOP_Z + Math.sqrt(THREE_R * THREE_R - CORNER_X * CORNER_X);
const HOOP_U = 0.497;
const HOME_HOOP_Z = HOOP_Z;
const AWAY_HOOP_Z = OPPOSITE_HOOP_Z;

const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
const rad = (d: number) => (d * Math.PI) / 180;

function rawShotCourt3D(shot: ShotEvent): { x: number; z: number } {
  if (typeof shot.courtX === 'number' && typeof shot.courtZ === 'number') {
    return { x: shot.courtX, z: shot.courtZ };
  }
  const d = shot.distanceM;
  const u = shot.u;
  let theta: number;
  switch (shot.zone) {
    case 'ft':
      return { x: 0, z: HOOP_Z + 4.6 };
    case 'corner_l':
      return { x: -CORNER_X, z: HOOP_Z + Math.sqrt(Math.max(0.3, d * d - CORNER_X * CORNER_X)) };
    case 'corner_r':
      return { x: CORNER_X, z: HOOP_Z + Math.sqrt(Math.max(0.3, d * d - CORNER_X * CORNER_X)) };
    case 'paint_center':
      theta = clamp((u - HOOP_U) / 0.124, -1, 1) * rad(62);
      break;
    case 'mid_center':
      theta = clamp((u - HOOP_U) / 0.124, -1, 1) * rad(16);
      break;
    case 'wing_l_top':
      theta = -rad(46 + clamp((0.374 - u) / 0.25, 0, 1) * 22);
      break;
    case 'wing_r_top':
      theta = rad(46 + clamp((u - 0.622) / 0.25, 0, 1) * 22);
      break;
    case 'wing_l_mid':
      theta = -rad(26 + clamp((0.374 - u) / 0.25, 0, 1) * 24);
      break;
    case 'wing_r_mid':
      theta = rad(26 + clamp((u - 0.622) / 0.25, 0, 1) * 24);
      break;
    case 'three_l':
      theta = -rad(26 + clamp((HOOP_U - u) / 0.32, 0, 1) * 28);
      break;
    case 'three_r':
      theta = rad(26 + clamp((u - HOOP_U) / 0.32, 0, 1) * 28);
      break;
    case 'three_c':
    default:
      theta = clamp((u - HOOP_U) / 0.2, -1, 1) * rad(17);
      break;
  }
  return { x: Math.sin(theta) * d, z: HOOP_Z + Math.cos(theta) * d };
}

/** Display position on the full court (metres): home shots stay on the
 * calibrated hoop; away shots are mirrored to the opposite hoop. */
export function shotCourt3D(shot: ShotEvent): { x: number; z: number } {
  const raw = rawShotCourt3D(shot);
  return shot.team === 'away' ? { x: -raw.x, z: LEN - raw.z } : raw;
}

function hoopForShot(shot: ShotEvent): { x: number; z: number } {
  return { x: 0, z: teamHoopZ(shot.team) };
}

function rawShotTarget3D(shot: ShotEvent, rawRel: { x: number; z: number }): { x: number; z: number } {
  if (shot.outcome === 'made') return { x: 0, z: HOME_HOOP_Z };
  if (typeof shot.targetCourtX === 'number' && typeof shot.targetCourtZ === 'number') {
    return { x: shot.targetCourtX, z: shot.targetCourtZ };
  }
  const dx = rawRel.x;
  const dz = rawRel.z - HOME_HOOP_Z;
  const len = Math.hypot(dx, dz) || 1;
  const ux = dx / len;
  const uz = dz / len;
  const px = -uz;
  const pz = ux;
  const off =
    shot.missType === 'short'
      ? 0.26
      : shot.missType === 'long'
        ? -0.26
        : shot.missType === 'airball'
          ? 0.62
          : shot.missType === 'blocked'
            ? 0.44
            : 0;
  let tx = ux * off;
  let tz = HOME_HOOP_Z + uz * off;
  if (shot.missType === 'left') {
    tx += px * 0.24;
    tz += pz * 0.24;
  } else if (shot.missType === 'right') {
    tx -= px * 0.24;
    tz -= pz * 0.24;
  }
  return { x: tx, z: tz };
}

function shotTarget3D(shot: ShotEvent, displayRel: { x: number; z: number }): { x: number; z: number } {
  const rawRel = shot.team === 'away' ? { x: -displayRel.x, z: LEN - displayRel.z } : displayRel;
  const rawTgt = rawShotTarget3D(shot, rawRel);
  return shot.team === 'away' ? { x: -rawTgt.x, z: LEN - rawTgt.z } : rawTgt;
}

interface CamState {
  yaw: number;
  pitch: number;
  dist: number;
  tx: number;
  ty: number;
  tz: number;
}

function buildView(cam: CamState, W: number, H: number, fovDeg: number) {
  const cp = Math.cos(cam.pitch);
  const sp = Math.sin(cam.pitch);
  const cy = Math.cos(cam.yaw);
  const sy = Math.sin(cam.yaw);
  const pos = {
    x: cam.tx + cam.dist * cp * sy,
    y: cam.ty + cam.dist * sp,
    z: cam.tz + cam.dist * cp * cy,
  };
  const fl = Math.hypot(cam.tx - pos.x, cam.ty - pos.y, cam.tz - pos.z) || 1;
  const fwd = { x: (cam.tx - pos.x) / fl, y: (cam.ty - pos.y) / fl, z: (cam.tz - pos.z) / fl };
  const rl = Math.hypot(-fwd.z, 0, fwd.x) || 1;
  const right = { x: -fwd.z / rl, y: 0, z: fwd.x / rl };
  const up = {
    x: right.y * fwd.z - right.z * fwd.y,
    y: right.z * fwd.x - right.x * fwd.z,
    z: right.x * fwd.y - right.y * fwd.x,
  };
  const f = H / 2 / Math.tan((fovDeg * Math.PI) / 360);
  const toCam = (p: Vec3) => {
    const dx = p.x - pos.x;
    const dy = p.y - pos.y;
    const dz = p.z - pos.z;
    return {
      x: dx * right.x + dy * right.y + dz * right.z,
      y: dx * up.x + dy * up.y + dz * up.z,
      z: dx * fwd.x + dy * fwd.y + dz * fwd.z,
    };
  };
  const projCam = (c: { x: number; y: number; z: number }) => ({
    x: W / 2 + (c.x / c.z) * f,
    y: H / 2 - (c.y / c.z) * f,
    s: f / c.z,
  });
  const project = (p: Vec3) => {
    const c = toCam(p);
    return c.z > 0.1 ? projCam(c) : null;
  };
  return { pos, toCam, projCam, project, f };
}

type View = ReturnType<typeof buildView>;

function fillPoly3D(ctx: CanvasRenderingContext2D, view: View, pts: Vec3[], fill: string | CanvasGradient) {
  const cam = pts.map(view.toCam);
  const near = 0.1;
  const out: Array<{ x: number; y: number; z: number }> = [];
  for (let i = 0; i < cam.length; i++) {
    const a = cam[i];
    const b = cam[(i + 1) % cam.length];
    const ain = a.z > near;
    const bin = b.z > near;
    if (ain) out.push(a);
    if (ain !== bin) {
      const t = (near - a.z) / (b.z - a.z);
      out.push({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: near });
    }
  }
  if (out.length < 3) return;
  ctx.beginPath();
  out.forEach((c, i) => {
    const p = view.projCam(c);
    if (i === 0) ctx.moveTo(p.x, p.y);
    else ctx.lineTo(p.x, p.y);
  });
  ctx.closePath();
  ctx.fillStyle = fill;
  ctx.fill();
}

function stroke3D(
  ctx: CanvasRenderingContext2D,
  view: View,
  pts: Vec3[],
  opts: { stroke: string; width: number; closed?: boolean; dash?: number[]; alpha?: number },
) {
  const cam = pts.map(view.toCam);
  const n = cam.length;
  const near = 0.1;
  const count = opts.closed ? n : n - 1;
  ctx.save();
  ctx.strokeStyle = opts.stroke;
  ctx.lineWidth = opts.width;
  ctx.globalAlpha = opts.alpha ?? 1;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  if (opts.dash) ctx.setLineDash(opts.dash);
  ctx.beginPath();
  for (let i = 0; i < count; i++) {
    let a = cam[i];
    let b = cam[(i + 1) % n];
    if (a.z <= near && b.z <= near) continue;
    if (a.z <= near) {
      const t = (near - a.z) / (b.z - a.z);
      a = { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: near };
    }
    if (b.z <= near) {
      const t = (near - b.z) / (a.z - b.z);
      b = { x: b.x + (a.x - b.x) * t, y: b.y + (a.y - b.y) * t, z: near };
    }
    const pa = view.projCam(a);
    const pb = view.projCam(b);
    ctx.moveTo(pa.x, pa.y);
    ctx.lineTo(pb.x, pb.y);
  }
  ctx.stroke();
  ctx.restore();
}

function floorDisc(
  ctx: CanvasRenderingContext2D,
  view: View,
  x: number,
  z: number,
  r: number,
  fill: string | null,
  stroke?: string,
  lineWidth = 1.5,
) {
  const c = view.project({ x, y: 0.02, z });
  const px = view.project({ x: x + r, y: 0.02, z });
  const pz = view.project({ x, y: 0.02, z: z + r });
  if (!c || !px || !pz) return;
  const ax = px.x - c.x;
  const ay = px.y - c.y;
  const bx = pz.x - c.x;
  const by = pz.y - c.y;
  ctx.save();
  ctx.transform(ax, ay, bx, by, c.x, c.y);
  ctx.beginPath();
  ctx.arc(0, 0, 1, 0, Math.PI * 2);
  ctx.restore();
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = lineWidth;
    ctx.stroke();
  }
}

function drawBall3D(ctx: CanvasRenderingContext2D, p: { x: number; y: number }, r: number, alpha: number) {
  ctx.save();
  ctx.globalAlpha = alpha;
  const g = ctx.createRadialGradient(p.x - r * 0.35, p.y - r * 0.4, r * 0.15, p.x, p.y, r * 1.05);
  g.addColorStop(0, '#ffc078');
  g.addColorStop(0.45, '#f97316');
  g.addColorStop(1, '#b45309');
  ctx.beginPath();
  ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
  ctx.fillStyle = g;
  ctx.fill();
  ctx.lineWidth = Math.max(1, r * 0.12);
  ctx.strokeStyle = '#7c2d12';
  ctx.stroke();
  ctx.save();
  ctx.beginPath();
  ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
  ctx.clip();
  ctx.lineWidth = Math.max(0.8, r * 0.11);
  ctx.strokeStyle = 'rgba(124,45,18,0.85)';
  ctx.beginPath();
  ctx.moveTo(p.x - r, p.y);
  ctx.lineTo(p.x + r, p.y);
  ctx.stroke();
  ctx.beginPath();
  ctx.moveTo(p.x, p.y - r);
  ctx.lineTo(p.x, p.y + r);
  ctx.stroke();
  ctx.beginPath();
  ctx.ellipse(p.x - r * 0.95, p.y, r * 0.7, r * 1.05, 0, 0, Math.PI * 2);
  ctx.stroke();
  ctx.beginPath();
  ctx.ellipse(p.x + r * 0.95, p.y, r * 0.7, r * 1.05, 0, 0, Math.PI * 2);
  ctx.stroke();
  ctx.restore();
  ctx.beginPath();
  ctx.arc(p.x - r * 0.32, p.y - r * 0.36, r * 0.22, 0, Math.PI * 2);
  ctx.fillStyle = 'rgba(255,255,255,0.5)';
  ctx.fill();
  ctx.restore();
}

function pillLabel(
  ctx: CanvasRenderingContext2D,
  W: number,
  H: number,
  x: number,
  y: number,
  text: string,
  opts: { bg?: string; color?: string; size?: number } = {},
) {
  const size = opts.size ?? clamp(W / 60, 10.5, 11.5);
  ctx.save();
  ctx.font = `700 ${size}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
  const w = ctx.measureText(text).width + size * 1.2;
  const h = size + 8;
  const bx = clamp(x - w / 2, 4, W - w - 4);
  const by = clamp(y - h / 2, 4, H - h - 4);
  ctx.beginPath();
  ctx.rect(bx, by, w, h);
  ctx.fillStyle = opts.bg ?? 'rgba(8, 14, 22, 0.86)';
  ctx.fill();
  ctx.lineWidth = 1;
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.16)';
  ctx.stroke();
  ctx.fillStyle = opts.color ?? '#f0f3f6';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(text, bx + w / 2, by + h / 2 + 0.5);
  ctx.restore();
}

function drawCourt(ctx: CanvasRenderingContext2D, view: View, W: number, H: number) {
  // Arena backdrop
  const bg = ctx.createLinearGradient(0, 0, 0, H);
  bg.addColorStop(0, '#0e2136');
  bg.addColorStop(1, '#081422');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);

  // Floor (full FIBA court 15 x 28 m)
  const far = view.project({ x: 0, y: 0, z: LEN });
  const near = view.project({ x: 0, y: 0, z: 0 });
  const wood = ctx.createLinearGradient(0, far ? far.y : 0, 0, near ? near.y : H);
  wood.addColorStop(0, '#e7d2a8');
  wood.addColorStop(0.5, '#f2e2c2');
  wood.addColorStop(1, '#f8ecd2');
  fillPoly3D(
    ctx,
    view,
    [
      { x: -HALF_W, y: 0, z: 0 },
      { x: HALF_W, y: 0, z: 0 },
      { x: HALF_W, y: 0, z: LEN },
      { x: -HALF_W, y: 0, z: LEN },
    ],
    wood,
  );
  // Planks
  for (let z = 0.5; z < LEN; z += 0.5) {
    stroke3D(
      ctx,
      view,
      [
        { x: -HALF_W, y: 0.005, z },
        { x: HALF_W, y: 0.005, z },
      ],
      { stroke: 'rgba(120, 80, 30, 0.09)', width: 1 },
    );
  }
  // Paint fills on both ends
  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : LEN;
    const dir = end === 0 ? 1 : -1;
    fillPoly3D(
      ctx,
      view,
      [
        { x: -PAINT_HALF, y: 0.01, z: baseZ },
        { x: PAINT_HALF, y: 0.01, z: baseZ },
        { x: PAINT_HALF, y: 0.01, z: baseZ + dir * PAINT_LEN },
        { x: -PAINT_HALF, y: 0.01, z: baseZ + dir * PAINT_LEN },
      ],
      'rgba(0, 84, 166, 0.12)',
    );
  }

  const line = '#1c3d63';
  const lw = Math.max(1.6, W / 420);
  // Boundary
  stroke3D(
    ctx,
    view,
    [
      { x: -HALF_W, y: 0.02, z: 0 },
      { x: HALF_W, y: 0.02, z: 0 },
      { x: HALF_W, y: 0.02, z: LEN },
      { x: -HALF_W, y: 0.02, z: LEN },
    ],
    { stroke: line, width: lw, closed: true, alpha: 0.9 },
  );
  // Half-court line + centre circle
  stroke3D(
    ctx,
    view,
    [
      { x: -HALF_W, y: 0.02, z: HALF_LEN },
      { x: HALF_W, y: 0.02, z: HALF_LEN },
    ],
    { stroke: line, width: lw, alpha: 0.9 },
  );
  const centre: Vec3[] = [];
  for (let i = 0; i <= 40; i++) {
    const a = (i / 40) * Math.PI * 2;
    centre.push({ x: FT_R * Math.sin(a), y: 0.02, z: HALF_LEN + FT_R * Math.cos(a) });
  }
  stroke3D(ctx, view, centre, { stroke: line, width: lw, alpha: 0.85 });

  for (const end of [0, 1]) {
    const baseZ = end === 0 ? 0 : LEN;
    const dir = end === 0 ? 1 : -1;
    const zAt = (offset: number) => baseZ + dir * offset;
    // Paint outline
    stroke3D(
      ctx,
      view,
      [
        { x: -PAINT_HALF, y: 0.02, z: zAt(0) },
        { x: -PAINT_HALF, y: 0.02, z: zAt(PAINT_LEN) },
        { x: PAINT_HALF, y: 0.02, z: zAt(PAINT_LEN) },
        { x: PAINT_HALF, y: 0.02, z: zAt(0) },
      ],
      { stroke: line, width: lw, alpha: 0.9 },
    );
    // FT circle
    const ftSolid: Vec3[] = [];
    const ftDash: Vec3[] = [];
    for (let i = 0; i <= 24; i++) {
      const phi = -Math.PI / 2 + (i / 24) * Math.PI;
      ftSolid.push({ x: FT_R * Math.sin(phi), y: 0.02, z: zAt(PAINT_LEN + FT_R * Math.cos(phi)) });
      ftDash.push({ x: FT_R * Math.sin(phi), y: 0.02, z: zAt(PAINT_LEN - FT_R * Math.cos(phi)) });
    }
    stroke3D(ctx, view, ftSolid, { stroke: line, width: lw, alpha: 0.85 });
    stroke3D(ctx, view, ftDash, { stroke: line, width: lw, alpha: 0.7, dash: [5, 5] });
    // Three-point line
    const arc: Vec3[] = [];
    const cornerPhi = Math.atan2(CORNER_X, CORNER_Z - HOOP_Z);
    for (let i = 0; i <= 48; i++) {
      const phi = -cornerPhi + (i / 48) * (2 * cornerPhi);
      arc.push({ x: THREE_R * Math.sin(phi), y: 0.02, z: zAt(HOOP_Z + THREE_R * Math.cos(phi)) });
    }
    stroke3D(
      ctx,
      view,
      [
        { x: -CORNER_X, y: 0.02, z: zAt(0) },
        { x: -CORNER_X, y: 0.02, z: zAt(CORNER_Z) },
        ...arc,
        { x: CORNER_X, y: 0.02, z: zAt(CORNER_Z) },
        { x: CORNER_X, y: 0.02, z: zAt(0) },
      ],
      { stroke: line, width: lw, alpha: 0.9 },
    );
    // Restricted arc
    const ra: Vec3[] = [];
    for (let i = 0; i <= 20; i++) {
      const phi = -Math.PI / 2 + (i / 20) * Math.PI;
      ra.push({ x: 1.25 * Math.sin(phi), y: 0.02, z: zAt(HOOP_Z + 1.25 * Math.cos(phi)) });
    }
    stroke3D(ctx, view, ra, { stroke: line, width: lw * 0.85, alpha: 0.75 });
    // Lane hash marks
    for (const z of [1.75, 2.65, 3.55, 4.45]) {
      for (const s of [-1, 1]) {
        stroke3D(
          ctx,
          view,
          [
            { x: s * PAINT_HALF, y: 0.02, z: zAt(z) },
            { x: s * (PAINT_HALF + 0.18), y: 0.02, z: zAt(z) },
          ],
          { stroke: line, width: lw * 0.9, alpha: 0.8 },
        );
      }
    }
  }
}

function drawHoop(
  ctx: CanvasRenderingContext2D,
  view: View,
  hoopZ: number,
  activeColor: string | null,
  pulse: number,
) {
  const baseZ = hoopZ < HALF_LEN ? 0 : LEN;
  const dir = hoopZ < HALF_LEN ? 1 : -1;
  const zAt = (offset: number) => baseZ + dir * offset;
  // Pole and arm
  stroke3D(
    ctx,
    view,
    [
      { x: 0, y: 0, z: zAt(0.28) },
      { x: 0, y: 3.35, z: zAt(0.28) },
      { x: 0, y: 3.35, z: zAt(1.2) },
    ],
    { stroke: '#2b3648', width: 5 },
  );
  // Backboard
  fillPoly3D(
    ctx,
    view,
    [
      { x: -0.9, y: 2.9, z: zAt(1.2) },
      { x: 0.9, y: 2.9, z: zAt(1.2) },
      { x: 0.9, y: 3.95, z: zAt(1.2) },
      { x: -0.9, y: 3.95, z: zAt(1.2) },
    ],
    'rgba(255, 255, 255, 0.88)',
  );
  stroke3D(
    ctx,
    view,
    [
      { x: -0.9, y: 2.9, z: zAt(1.2) },
      { x: 0.9, y: 2.9, z: zAt(1.2) },
      { x: 0.9, y: 3.95, z: zAt(1.2) },
      { x: -0.9, y: 3.95, z: zAt(1.2) },
    ],
    { stroke: '#1c3d63', width: 2, closed: true },
  );
  stroke3D(
    ctx,
    view,
    [
      { x: -0.295, y: 3.05, z: zAt(1.2) },
      { x: 0.295, y: 3.05, z: zAt(1.2) },
      { x: 0.295, y: 3.5, z: zAt(1.2) },
      { x: -0.295, y: 3.5, z: zAt(1.2) },
    ],
    { stroke: '#c2410c', width: 2, closed: true },
  );
  // Net
  const top: Vec3[] = [];
  const mid: Vec3[] = [];
  const bot: Vec3[] = [];
  const N = 12;
  for (let i = 0; i < N; i++) {
    const a = (i / N) * Math.PI * 2;
    top.push({ x: RIM_R * Math.sin(a), y: HOOP_Y, z: hoopZ + RIM_R * Math.cos(a) });
    mid.push({ x: 0.17 * Math.sin(a + 0.26), y: 2.84, z: hoopZ + 0.17 * Math.cos(a + 0.26) });
    bot.push({ x: 0.12 * Math.sin(a), y: 2.62, z: hoopZ + 0.12 * Math.cos(a) });
  }
  for (let i = 0; i < N; i++) {
    stroke3D(ctx, view, [top[i], mid[i], bot[i]], { stroke: 'rgba(255,255,255,0.8)', width: 1.2 });
    stroke3D(ctx, view, [top[i], mid[(i + N - 1) % N], bot[i]], { stroke: 'rgba(255,255,255,0.55)', width: 1 });
  }
  stroke3D(ctx, view, mid, { stroke: 'rgba(255,255,255,0.7)', width: 1.1, closed: true });
  stroke3D(ctx, view, bot, { stroke: 'rgba(255,255,255,0.65)', width: 1.1, closed: true });
  // Rim
  const rim: Vec3[] = [];
  for (let i = 0; i <= 32; i++) {
    const a = (i / 32) * Math.PI * 2;
    rim.push({ x: RIM_R * Math.sin(a), y: HOOP_Y, z: hoopZ + RIM_R * Math.cos(a) });
  }
  stroke3D(ctx, view, rim, { stroke: '#9a3412', width: 5 });
  stroke3D(ctx, view, rim, { stroke: '#fb923c', width: 2.8 });
  // Active ring
  if (activeColor) {
    const ring: Vec3[] = [];
    for (let i = 0; i <= 32; i++) {
      const a = (i / 32) * Math.PI * 2;
      ring.push({ x: 0.42 * Math.sin(a), y: HOOP_Y + 0.01, z: hoopZ + 0.42 * Math.cos(a) });
    }
    stroke3D(ctx, view, ring, { stroke: activeColor, width: 2.4, alpha: 0.25 + 0.5 * pulse });
  }
}

function drawDots(
  ctx: CanvasRenderingContext2D,
  view: View,
  dots: ShotEvent[],
  dotAppear: Map<string, number> | undefined,
  now: number,
  activeShot: ShotEvent | null,
  animStart: number | null,
  animDuration: number | null,
) {
  for (const s of dots) {
    if (activeShot && s.id === activeShot.id) {
      const p = animStart != null && animDuration ? (now - animStart) / animDuration : 1;
      if (p < 1) continue;
    }
    const appear = dotAppear?.get(s.id);
    let pop = 1;
    if (appear != null) {
      const k = Math.min(1, Math.max(0, (now - appear) / 260));
      pop = k <= 0 ? 0 : 1 + 0.35 * Math.sin(k * Math.PI) * (1 - k) + (k >= 1 ? 0 : 0);
      if (k <= 0) continue;
    }
    const pos = shotCourt3D(s);
    const c = view.project({ x: pos.x, y: 0.02, z: pos.z });
    if (!c) continue;
    const r = clamp(0.16 * c.s, 3.2, 9) * pop;
    const made = s.outcome === 'made';
    ctx.save();
    ctx.beginPath();
    ctx.arc(c.x, c.y, r, 0, Math.PI * 2);
    if (made) {
      ctx.fillStyle = '#2fa968';
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = '#ffffff';
      ctx.stroke();
    } else {
      ctx.fillStyle = 'rgba(255,255,255,0.92)';
      ctx.fill();
      ctx.lineWidth = 2.1;
      ctx.strokeStyle = '#e5484d';
      ctx.stroke();
      const k = r * 0.42;
      ctx.beginPath();
      ctx.moveTo(c.x - k, c.y - k);
      ctx.lineTo(c.x + k, c.y + k);
      ctx.moveTo(c.x + k, c.y - k);
      ctx.lineTo(c.x - k, c.y + k);
      ctx.lineWidth = 1.6;
      ctx.strokeStyle = '#e5484d';
      ctx.stroke();
    }
    ctx.restore();
  }
}

function roundRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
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

function shadeHex(hex: string, amt: number): string {
  const v = hex.replace('#', '');
  const full = v.length === 3 ? v.split('').map((c) => c + c).join('') : v;
  const num = parseInt(full, 16);
  if (Number.isNaN(num)) return hex;
  const r = (num >> 16) & 255;
  const g = (num >> 8) & 255;
  const b = num & 255;
  const mix = (c: number) => {
    const target = amt >= 0 ? 255 : 0;
    const k = Math.abs(amt);
    return Math.round(c + (target - c) * k);
  };
  const toHex = (c: number) => c.toString(16).padStart(2, '0');
  return `#${toHex(mix(r))}${toHex(mix(g))}${toHex(mix(b))}`;
}

function drawPlayer(
  ctx: CanvasRenderingContext2D,
  view: View,
  pos: { x: number; z: number },
  side: Side,
  opts: { jump: number; crouch: number; armLift: number; number?: string; alpha?: number },
) {
  const team = MATCH.teams[side];
  const base = team?.color || (side === 'home' ? '#6535e0' : '#3f4a56');
  const jersey = base;
  const jerseyHi = shadeHex(base, 0.3);
  const jerseyLo = shadeHex(base, -0.25);
  const shorts = shadeHex(base, -0.12);
  const skin = '#c98d5f';
  const skinHi = '#e2ad7d';
  const hair = '#2a1d16';
  const height = 1.9;
  const jump = Math.max(0, opts.jump);
  const crouch = clamp(opts.crouch, 0, 1);
  const feet = view.project({ x: pos.x, y: jump, z: pos.z });
  const head = view.project({ x: pos.x, y: height + jump, z: pos.z });
  if (!feet || !head) return;
  const h = feet.y - head.y;
  if (h < 9) return;
  const cx = (feet.x + head.x) / 2;
  const footY = feet.y;
  const topY = head.y;
  ctx.save();
  ctx.globalAlpha = opts.alpha ?? 1;
  floorDisc(ctx, view, pos.x, pos.z, 0.42, 'rgba(8, 14, 22, 0.3)');
  const headR = h * 0.085;
  const headCy = topY + headR * 1.15;
  const shoulderY = headCy + headR * 1.15;
  const crouchDrop = crouch * h * 0.07;
  const hipY = footY - h * 0.47 + crouchDrop;
  const kneeY = footY - h * 0.24 + crouchDrop * 0.45;
  const torsoW = h * 0.2;
  const legW = h * 0.075;
  const armW = h * 0.055;
  const stance = torsoW * (0.42 + crouch * 0.12);
  // Legs
  ctx.lineCap = 'round';
  ctx.strokeStyle = skin;
  ctx.lineWidth = legW;
  for (const s of [-1, 1]) {
    const hipX = cx + s * torsoW * 0.32;
    const footX = cx + s * stance;
    ctx.beginPath();
    ctx.moveTo(hipX, hipY);
    ctx.lineTo(hipX + s * torsoW * (0.08 + crouch * 0.1), kneeY);
    ctx.lineTo(footX, footY - h * 0.02);
    ctx.stroke();
  }
  // Shoes
  ctx.fillStyle = '#f4f4f2';
  for (const s of [-1, 1]) {
    const footX = cx + s * stance;
    ctx.beginPath();
    ctx.ellipse(footX + s * h * 0.015, footY - h * 0.012, h * 0.055, h * 0.026, 0, 0, Math.PI * 2);
    ctx.fill();
  }
  // Shorts
  ctx.fillStyle = shorts;
  roundRectPath(ctx, cx - torsoW * 0.56, hipY - h * 0.05, torsoW * 1.12, h * 0.17, h * 0.03);
  ctx.fill();
  ctx.strokeStyle = 'rgba(255,255,255,0.28)';
  ctx.lineWidth = Math.max(1, h * 0.008);
  ctx.stroke();
  // Torso / jersey
  const torsoTop = shoulderY;
  const torsoBottom = hipY + h * 0.02;
  const grad = ctx.createLinearGradient(cx - torsoW, torsoTop, cx + torsoW, torsoBottom);
  grad.addColorStop(0, jerseyHi);
  grad.addColorStop(0.45, jersey);
  grad.addColorStop(1, jerseyLo);
  ctx.fillStyle = grad;
  roundRectPath(ctx, cx - torsoW * 0.52, torsoTop, torsoW * 1.04, torsoBottom - torsoTop, h * 0.035);
  ctx.fill();
  ctx.strokeStyle = 'rgba(255,255,255,0.35)';
  ctx.lineWidth = Math.max(1, h * 0.008);
  ctx.stroke();
  // Jersey trim
  ctx.strokeStyle = 'rgba(255,255,255,0.55)';
  ctx.lineWidth = Math.max(1, h * 0.012);
  ctx.beginPath();
  ctx.moveTo(cx - torsoW * 0.3, torsoTop + h * 0.015);
  ctx.quadraticCurveTo(cx, torsoTop + h * 0.06, cx + torsoW * 0.3, torsoTop + h * 0.015);
  ctx.stroke();
  // Number
  if (opts.number) {
    ctx.fillStyle = 'rgba(255,255,255,0.92)';
    ctx.font = `800 ${Math.max(7, h * 0.16)}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(opts.number, cx, (torsoTop + torsoBottom) / 2 + h * 0.01);
  }
  // Arms: from chest (windup) to extended above the head (release/follow-through)
  const lift = clamp(opts.armLift, 0, 1);
  const shoulderL = { x: cx - torsoW * 0.5, y: torsoTop + h * 0.04 };
  const shoulderR = { x: cx + torsoW * 0.5, y: torsoTop + h * 0.04 };
  const handUpY = topY - h * 0.02;
  const handUpLX = cx - torsoW * 0.34;
  const handUpRX = cx + torsoW * 0.34;
  const handChestY = torsoTop + h * 0.14;
  const handLX = shoulderL.x - torsoW * 0.18;
  const handRX = shoulderR.x + torsoW * 0.18;
  const handY = handChestY + (handUpY - handChestY) * lift;
  const handLX2 = handLX + (handUpLX - handLX) * lift;
  const handRX2 = handRX + (handUpRX - handRX) * lift;
  ctx.strokeStyle = skin;
  ctx.lineWidth = armW;
  ctx.lineCap = 'round';
  const arms: Array<[{ x: number; y: number }, number]> = [
    [shoulderL, handLX2],
    [shoulderR, handRX2],
  ];
  for (const [sh, hx] of arms) {
    const elbowX = (sh.x + hx) / 2 + (hx < cx ? -h * 0.035 : h * 0.035);
    const elbowY = (sh.y + handY) / 2 + h * 0.02 * (1 - lift);
    ctx.beginPath();
    ctx.moveTo(sh.x, sh.y);
    ctx.quadraticCurveTo(elbowX, elbowY, hx, handY);
    ctx.stroke();
  }
  // Hands
  ctx.fillStyle = skinHi;
  for (const hx of [handLX2, handRX2]) {
    ctx.beginPath();
    ctx.arc(hx, handY, armW * 0.62, 0, Math.PI * 2);
    ctx.fill();
  }
  // Head
  ctx.fillStyle = skinHi;
  ctx.beginPath();
  ctx.arc(cx, headCy, headR, 0, Math.PI * 2);
  ctx.fill();
  // Hair
  ctx.fillStyle = hair;
  ctx.beginPath();
  ctx.arc(cx, headCy - headR * 0.18, headR * 0.98, Math.PI * 1.05, Math.PI * 1.95);
  ctx.fill();
  // Neck
  ctx.strokeStyle = skin;
  ctx.lineWidth = headR * 0.7;
  ctx.beginPath();
  ctx.moveTo(cx, headCy + headR * 0.75);
  ctx.lineTo(cx, shoulderY + h * 0.01);
  ctx.stroke();
  ctx.restore();
}

function drawShot3D(
  ctx: CanvasRenderingContext2D,
  view: View,
  W: number,
  H: number,
  shot: ShotEvent,
  animStart: number | null,
  animDuration: number | null,
  now: number,
  showLabels: boolean,
) {
  const rel = shotCourt3D(shot);
  const tgt = shotTarget3D(shot, rel);
  const hoop = hoopForShot(shot);
  const h0 = shot.parabola.releaseHeightM;
  const p0: Vec3 = { x: rel.x, y: h0, z: rel.z };
  const p1: Vec3 = { x: tgt.x, y: HOOP_Y, z: tgt.z };
  const d = Math.max(0.5, Math.hypot(p1.x - p0.x, p1.z - p0.z));
  const tan = Math.tan(rad(shot.parabola.entryAngleDeg));
  const a = (h0 - HOOP_Y - d * tan) / (d * d);
  const b = -tan - 2 * a * d;
  const at = (s: number): Vec3 => ({
    x: p0.x + (p1.x - p0.x) * s,
    y: h0 + b * (s * d) + a * (s * d) * (s * d),
    z: p0.z + (p1.z - p0.z) * s,
  });
  const dur = animDuration && animDuration > 0 ? animDuration : 800;
  const elapsed = animStart != null ? now - animStart : dur + 5000;
  const p = Math.min(1, Math.max(0, elapsed / dur));
  const q = Math.min(1, Math.max(0, (elapsed - dur) / (dur * 0.38)));
  const color = shot.outcome === 'made' ? '#4cc38a' : '#f0766c';

  // Shot motion: stance -> crouch -> jump + arm extension -> release -> follow-through -> land
  const releaseP = 0.28;
  const flightP = clamp((p - releaseP) / (1 - releaseP), 0, 1);
  const jumpPhase = clamp((p - 0.1) / 0.8, 0, 1);
  const jump = 0.38 * Math.sin(Math.PI * jumpPhase);
  const crouch = p < 0.14 ? Math.sin(Math.PI * clamp(p / 0.14, 0, 1)) : 0;
  const armLift = clamp((p - 0.02) / 0.24, 0, 1);
  drawPlayer(ctx, view, rel, shot.team, {
    jump,
    crouch,
    armLift,
    number: playerNumber(shot.player).replace('#', ''),
  });

  // Full arc (faint)
  const full: Vec3[] = [];
  for (let i = 0; i <= 40; i++) full.push(at(i / 40));
  stroke3D(ctx, view, full, { stroke: color, width: 1.6, dash: [5, 5], alpha: 0.4 });

  // Traveled trail (only once the ball has left the hands)
  if (flightP > 0) {
    const steps = Math.max(2, Math.round(40 * flightP));
    const trail: Vec3[] = [];
    for (let i = 0; i <= steps; i++) trail.push(at((i / steps) * flightP));
    ctx.save();
    ctx.shadowColor = color;
    ctx.shadowBlur = 12;
    stroke3D(ctx, view, trail, { stroke: color, width: 3.4, alpha: 0.95 });
    ctx.restore();
  }

  // Vertical reference under the rim
  stroke3D(
    ctx,
    view,
    [
      { x: hoop.x, y: 0.02, z: hoop.z },
      { x: hoop.x, y: HOOP_Y, z: hoop.z },
    ],
    { stroke: 'rgba(255,255,255,0.45)', width: 1.2, dash: [4, 4] },
  );

  // Release marker
  const rp = view.project(p0);
  if (rp) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(rp.x, rp.y, 4, 0, Math.PI * 2);
    ctx.fillStyle = '#ffffff';
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = color;
    ctx.stroke();
    ctx.restore();
  }

  // Apex marker
  const apexS = clamp(-b / (2 * a) / d, 0, 1);
  const apex = at(apexS);
  const ap = view.project(apex);
  if (ap) {
    ctx.save();
    ctx.beginPath();
    ctx.arc(ap.x, ap.y, 3.2, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
    ctx.restore();
  }

  // Ball: in the hands during the windup, then along the parabola
  const cur: Vec3 =
    p < releaseP
      ? { x: rel.x, y: h0 - (1 - armLift) * 0.55, z: rel.z }
      : at(flightP);
  const ground = view.project({ x: cur.x, y: 0.02, z: cur.z });
  const bp = view.project(cur);
  const ballR = bp ? clamp(0.12 * bp.s, 5, 15) : 8;
  if (ground && p < 1) {
    const shrink = 1 - 0.3 * Math.min(1, cur.y / 5);
    floorDisc(ctx, view, cur.x, cur.z, 0.2 * shrink, `rgba(15, 23, 42, ${0.4 * (1 - 0.35 * Math.min(1, cur.y / 5))})`);
  }
  if (bp && (p < 1 || q < 1)) {
    let drawP = bp;
    let alpha = 1;
    let r = ballR;
    if (p >= 1) {
      if (shot.outcome === 'made') {
        const drop = view.project({ x: hoop.x, y: HOOP_Y - q * 0.55, z: hoop.z });
        if (drop) drawP = drop;
        r = ballR * (1 - 0.45 * q);
        alpha = 1 - 0.8 * q;
      } else {
        const dx = p1.x - p0.x;
        const dz = p1.z - p0.z;
        const len = Math.hypot(dx, dz) || 1;
        const air = shot.missType === 'airball';
        const bounce = view.project({
          x: p1.x + (dx / len) * 0.55 * q,
          y: air ? HOOP_Y - q * 1.1 : HOOP_Y + Math.sin(Math.PI * q) * 0.32,
          z: p1.z + (dz / len) * 0.55 * q,
        });
        if (bounce) drawP = bounce;
        alpha = 1 - 0.6 * q;
      }
    }
    drawBall3D(ctx, drawP, r, alpha);
  }

  // Floating result label
  const rimP = view.project({ x: hoop.x, y: HOOP_Y + 0.9, z: hoop.z });
  if (rimP && p >= 1 && q < 1) {
    ctx.save();
    ctx.globalAlpha = 1 - q;
    ctx.font = `800 ${Math.max(18, Math.min(26, W / 28))}px 'Barlow Condensed', 'Barlow', system-ui, sans-serif`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    const text = shot.outcome === 'made' ? `+${shot.points}` : 'Fallo';
    let tx = rimP.x;
    if (ap && Math.hypot(ap.x - rimP.x, ap.y - rimP.y) < 52) {
      tx = rimP.x + 52 < W - 36 ? rimP.x + 52 : rimP.x - 52;
    }
    const ty = rimP.y - q * 22;
    ctx.lineWidth = 4;
    ctx.strokeStyle = 'rgba(8, 14, 22, 0.9)';
    ctx.strokeText(text, tx, ty);
    ctx.fillStyle = color;
    ctx.fillText(text, tx, ty);
    ctx.restore();
  }

  if (showLabels) {
    const lh = clamp(W / 62, 9, 10.5) + 12;
    const relX = rp ? rp.x : 0;
    const relY = rp ? (rp.y < lh + 16 ? rp.y + lh : rp.y - lh) : 0;
    let apexX = 0;
    let apexY = 0;
    if (ap) {
      apexX = ap.x;
      apexY = ap.y - lh;
      if (apexY < 48 && ap.x < W * 0.66) {
        apexX = ap.x + 46;
        apexY = ap.y + 2;
      }
      if (rp && Math.hypot(apexX - relX, apexY - relY) < 78) {
        apexX = ap.x + (ap.x >= relX ? 64 : -64);
        apexY = ap.y - lh * 0.1;
      }
    }
    if (rp) pillLabel(ctx, W, H, relX, relY, `Salida ${h0.toFixed(2).replace('.', ',')} m`);
    if (ap) pillLabel(ctx, W, H, apexX, apexY, `Apex ${apex.y.toFixed(2).replace('.', ',')} m`);
    const rimLabel = view.project({ x: hoop.x, y: HOOP_Y, z: hoop.z });
    if (rimLabel) {
      const below = rimLabel.y + lh + 8 < H - 44;
      let rx = rimLabel.x;
      const ry = below ? rimLabel.y + lh + 8 : rimLabel.y - lh - 8;
      const hits = (x: number) =>
        (rp != null && Math.hypot(x - relX, ry - relY) < 62) || (ap != null && Math.hypot(x - apexX, ry - apexY) < 62);
      if (hits(rx)) {
        const right = rimLabel.x + 64 < W - 44 ? rimLabel.x + 64 : rimLabel.x - 64;
        const left = rimLabel.x - 64 > 44 ? rimLabel.x - 64 : rimLabel.x + 64;
        rx = hits(right) ? left : right;
      }
      pillLabel(ctx, W, H, rx, ry, `${shot.parabola.entryAngleDeg.toFixed(0)}°, 3,05 m`);
    }
  }
}

// ── Camera presets ──────────────────────────────────────────────────────────
interface CamPreset {
  id: string;
  label: string;
  cam: CamState;
}

const FULL_COURT_PRESETS: CamPreset[] = [
  { id: 'tv', label: 'TV', cam: { yaw: 0.32, pitch: 0.62, dist: 38, tx: -0.4, ty: 0, tz: 14.0 } },
  { id: 'aro', label: 'Aro', cam: { yaw: 0.18, pitch: 0.26, dist: 9, tx: 0, ty: 2.3, tz: 2.8 } },
  { id: 'lateral', label: 'Lateral', cam: { yaw: 1.5, pitch: 0.24, dist: 34, tx: 0, ty: 0.8, tz: 14.0 } },
  { id: 'cenital', label: 'Cenital', cam: { yaw: 0.0, pitch: 1.45, dist: 36, tx: 0, ty: 0, tz: 14.0 } },
];

const HALF_COURT_PRESETS: CamPreset[] = [
  { id: 'tv', label: 'TV', cam: { yaw: 0.32, pitch: 0.68, dist: 26, tx: -0.4, ty: 0, tz: 7.0 } },
  { id: 'aro', label: 'Aro', cam: { yaw: 0.18, pitch: 0.26, dist: 9, tx: 0, ty: 2.3, tz: 2.8 } },
  { id: 'lateral', label: 'Lateral', cam: { yaw: 1.5, pitch: 0.22, dist: 21.5, tx: 0, ty: 0.8, tz: 5.6 } },
  { id: 'cenital', label: 'Cenital', cam: { yaw: 0.0, pitch: 1.45, dist: 26, tx: 0, ty: 0, tz: 6.4 } },
];

function mirrorCam(cam: CamState): CamState {
  return { ...cam, yaw: Math.PI - cam.yaw, tz: LEN - cam.tz };
}

function presetsFor(focus: CourtFocus): CamPreset[] {
  if (focus === 'all') return FULL_COURT_PRESETS;
  if (focus === 'home') return HALF_COURT_PRESETS;
  return HALF_COURT_PRESETS.map((p) => ({ ...p, cam: mirrorCam(p.cam) }));
}

function useOrbit(initial: CamState, initialPreset = 'tv') {
  const camRef = useRef<CamState>({ ...initial });
  const [preset, setPreset] = useState(initialPreset);
  const drag = useRef<{ x: number; y: number } | null>(null);
  const applyPreset = (id: string, cam: CamState) => {
    camRef.current = { ...cam };
    setPreset(id);
  };
  const handlers = {
    onPointerDown: (e: React.PointerEvent<HTMLCanvasElement>) => {
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        /* noop */
      }
      drag.current = { x: e.clientX, y: e.clientY };
    },
    onPointerMove: (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (!drag.current) return;
      const dx = e.clientX - drag.current.x;
      const dy = e.clientY - drag.current.y;
      drag.current = { x: e.clientX, y: e.clientY };
      const c = camRef.current;
      c.yaw -= dx * 0.008;
      c.pitch = clamp(c.pitch + dy * 0.006, 0.06, 1.48);
      setPreset('');
    },
    onPointerUp: (e: React.PointerEvent<HTMLCanvasElement>) => {
      drag.current = null;
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {
        /* noop */
      }
    },
    onPointerCancel: () => {
      drag.current = null;
    },
    // Keyboard orbit/zoom so the 3D views work without a pointer (#36).
    onKeyDown: (e: React.KeyboardEvent<HTMLCanvasElement>) => {
      const c = camRef.current;
      let handled = true;
      switch (e.key) {
        case 'ArrowLeft':
          c.yaw -= 0.12;
          break;
        case 'ArrowRight':
          c.yaw += 0.12;
          break;
        case 'ArrowUp':
          c.pitch = clamp(c.pitch + 0.06, 0.06, 1.48);
          break;
        case 'ArrowDown':
          c.pitch = clamp(c.pitch - 0.06, 0.06, 1.48);
          break;
        case '+':
        case '=':
          c.dist = clamp(c.dist * 0.9, 5, 60);
          break;
        case '-':
        case '_':
          c.dist = clamp(c.dist * 1.1, 5, 60);
          break;
        default:
          handled = false;
      }
      if (handled) {
        e.preventDefault();
        setPreset('');
      }
    },
  };
  const cleanupRef = useRef<(() => void) | null>(null);
  const bindWheel = useCallback((el: HTMLCanvasElement | null) => {
    cleanupRef.current?.();
    cleanupRef.current = null;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const c = camRef.current;
      c.dist = clamp(c.dist * (1 + e.deltaY * 0.0012), 5, 60);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    cleanupRef.current = () => el.removeEventListener('wheel', onWheel);
  }, []);
  return { camRef, preset, setPreset, applyPreset, handlers, bindWheel };
}

export interface Court3DProps {
  dots: ShotEvent[];
  dotAppear?: Map<string, number>;
  activeShot?: ShotEvent | null;
  animStart?: number | null;
  animDuration?: number | null;
  focus?: CourtFocus;
  ariaLabel?: string;
}

export function Court3D({
  dots,
  dotAppear,
  activeShot,
  animStart,
  animDuration,
  focus = 'all',
  ariaLabel,
}: Court3DProps) {
  const presets = useMemo(() => presetsFor(focus), [focus]);
  const orbit = useOrbit(presets[0].cam, presets[0].id);
  const focusRef = useRef<CourtFocus>(focus);
  focusRef.current = focus;
  const dotsRef = useRef(dots);
  dotsRef.current = dots;
  const activeRef = useRef<ShotEvent | null>(activeShot ?? null);
  activeRef.current = activeShot ?? null;
  const appearRef = useRef(dotAppear);
  appearRef.current = dotAppear;
  const animRef = useRef({ start: animStart ?? null, dur: animDuration ?? null });
  animRef.current = { start: animStart ?? null, dur: animDuration ?? null };

  useEffect(() => {
    const p = presetsFor(focus)[0];
    orbit.camRef.current = { ...p.cam };
    orbit.setPreset(p.id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);

  const ref = useCanvasLoop((ctx, W, H, now) => {
    const view = buildView(orbit.camRef.current, W, H, 42);
    drawCourt(ctx, view, W, H);
    const a = animRef.current;
    const active = activeRef.current;
    const f = focusRef.current;
    const visibleDots = f === 'all' ? dotsRef.current : dotsRef.current.filter((s) => s.team === f);
    drawDots(ctx, view, visibleDots, appearRef.current, now, active, a.start, a.dur);
    let pulse = 0.5;
    if (active) {
      const dur = a.dur && a.dur > 0 ? a.dur : 800;
      const elapsed = a.start != null ? now - a.start : dur + 5000;
      const p = Math.min(1, Math.max(0, elapsed / dur));
      const q = Math.min(1, Math.max(0, (elapsed - dur) / (dur * 0.38)));
      pulse = p >= 1 ? 1 - q : 0.5 + 0.5 * Math.sin(now / 180);
    }
    const activeColor = active ? (active.outcome === 'made' ? '#4cc38a' : '#f0766c') : null;
    drawHoop(ctx, view, HOME_HOOP_Z, active && active.team === 'home' ? activeColor : null, pulse);
    drawHoop(ctx, view, AWAY_HOOP_Z, active && active.team === 'away' ? activeColor : null, pulse);
    if (active) drawShot3D(ctx, view, W, H, active, a.start, a.dur, now, true);
  });
  const bindWheel = orbit.bindWheel;
  const setRef = useCallback(
    (el: HTMLCanvasElement | null) => {
      ref.current = el;
      bindWheel(el);
    },
    [ref, bindWheel],
  );

  return (
    <div className="court-stage">
      <canvas
        ref={setRef}
        className="court3d-canvas"
        tabIndex={0}
        aria-label={
          (ariaLabel ?? 'Visor 3D del partido: pista completa, dos aros y parábola de cada tiro') +
          '. Flechas para girar, + y - para acercar o alejar.'
        }
        {...orbit.handlers}
      />
      <div className="cam-bar" role="group" aria-label="Cámara 3D">
        {presets.map((p) => (
          <button
            key={p.id}
            type="button"
            aria-pressed={orbit.preset === p.id}
            onClick={() => orbit.applyPreset(p.id, p.cam)}
          >
            {p.label}
          </button>
        ))}
        <button
          type="button"
          className="cam-reset"
          aria-label="Centrar cámara"
          title="Centrar cámara"
          onClick={() => orbit.applyPreset(presets[0].id, presets[0].cam)}
        >
          <IconReset width={13} height={13} />
        </button>
      </div>
      <div className="cam-hint">Arrastra para girar, rueda para zoom (o flechas y + / − con el teclado)</div>
    </div>
  );
}

// ── Compact 3D shot view (detail card) ──────────────────────────────────────
function detailCam(shot: ShotEvent, mode: 'lateral' | 'aro' | 'tv'): CamState {
  const rel = shotCourt3D(shot);
  const hoop = hoopForShot(shot);
  const phi = Math.atan2(rel.x - hoop.x, rel.z - hoop.z);
  const mx = (rel.x + hoop.x) / 2;
  const mz = (rel.z + hoop.z) / 2;
  const dist = 7.2 + shot.distanceM * 0.62;
  const dir = shot.team === 'home' ? 1 : -1;
  if (mode === 'aro') {
    return { yaw: phi, pitch: 0.24, dist: 8.6, tx: hoop.x, ty: 2.5, tz: hoop.z + dir * 0.6 };
  }
  if (mode === 'tv') {
    return { yaw: phi + 0.55, pitch: 0.46, dist: dist * 0.95, tx: mx, ty: 2.4, tz: mz };
  }
  return { yaw: phi + Math.PI / 2, pitch: 0.16, dist, tx: mx, ty: 2.7, tz: mz };
}

export function Shot3DView({
  shot,
  animStart,
  animDuration,
}: {
  shot: ShotEvent | null;
  animStart?: number | null;
  animDuration?: number | null;
}) {
  const orbit = useOrbit({ yaw: 1.5, pitch: 0.16, dist: 11, tx: 0, ty: 2.7, tz: 4 }, 'lateral');
  const shotRef = useRef(shot);
  shotRef.current = shot;
  const animRef = useRef({ start: animStart ?? null, dur: animDuration ?? null });
  animRef.current = { start: animStart ?? null, dur: animDuration ?? null };
  const lastShotId = useRef<string | null>(null);
  const lastMode = useRef<string>('lateral');

  const applyMode = (mode: 'lateral' | 'aro' | 'tv') => {
    const s = shotRef.current;
    if (!s) return;
    orbit.applyPreset(mode, detailCam(s, mode));
    lastMode.current = mode;
  };

  const ref = useCanvasLoop((ctx, W, H, now) => {
    const s = shotRef.current;
    if (!s) {
      ctx.fillStyle = '#0b1a2b';
      ctx.fillRect(0, 0, W, H);
      ctx.fillStyle = 'rgba(240,243,246,0.7)';
      ctx.font = "600 12px 'Barlow', system-ui, sans-serif";
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText('Selecciona un tiro para verlo en 3D', W / 2, H / 2);
      return;
    }
    if (lastShotId.current !== s.id) {
      lastShotId.current = s.id;
      orbit.camRef.current = { ...detailCam(s, lastMode.current as 'lateral' | 'aro' | 'tv') };
    }
    const view = buildView(orbit.camRef.current, W, H, 40);
    drawCourt(ctx, view, W, H);
    const a = animRef.current;
    let pulse = 0.5;
    const dur = a.dur && a.dur > 0 ? a.dur : 800;
    const elapsed = a.start != null ? now - a.start : dur + 5000;
    const p = Math.min(1, Math.max(0, elapsed / dur));
    const q = Math.min(1, Math.max(0, (elapsed - dur) / (dur * 0.38)));
    pulse = p >= 1 ? 1 - q : 0.5 + 0.5 * Math.sin(now / 180);
    const color = s.outcome === 'made' ? '#4cc38a' : '#f0766c';
    drawHoop(ctx, view, HOME_HOOP_Z, s.team === 'home' ? color : null, pulse);
    drawHoop(ctx, view, AWAY_HOOP_Z, s.team === 'away' ? color : null, pulse);
    drawShot3D(ctx, view, W, H, s, a.start, a.dur, now, true);
  });

  const bindWheel = orbit.bindWheel;
  const setRef = useCallback(
    (el: HTMLCanvasElement | null) => {
      ref.current = el;
      bindWheel(el);
    },
    [ref, bindWheel],
  );

  return (
    <div className="shot3d">
      <canvas
        ref={setRef}
        className="shot3d-canvas"
        tabIndex={0}
        aria-label="Vista 3D de la parábola del tiro. Flechas para girar, + y - para acercar o alejar."
        {...orbit.handlers}
      />
      <div className="cam-bar compact" role="group" aria-label="Cámara 3D del tiro">
        {(['lateral', 'aro', 'tv'] as const).map((m) => (
          <button
            key={m}
            type="button"
            aria-pressed={orbit.preset === m}
            onClick={() => applyMode(m)}
          >
            {m === 'lateral' ? 'Lateral' : m === 'aro' ? 'Aro' : 'TV'}
          </button>
        ))}
        <button
          type="button"
          className="cam-reset"
          aria-label="Centrar cámara"
          title="Centrar cámara"
          onClick={() => applyMode(lastMode.current as 'lateral' | 'aro' | 'tv')}
        >
          <IconReset width={13} height={13} />
        </button>
      </div>
    </div>
  );
}
