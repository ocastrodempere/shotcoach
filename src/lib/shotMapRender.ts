import {
  MITJA_BASELINE_V,
  MITJA_HALFCOURT_V,
  MITJA_SIDELINE_LEFT,
  MITJA_SIDELINE_RIGHT,
  SHOOTING_ZONES,
  zoneFillColor,
  zoneIdAtCourtDisplay,
  type MappedShot,
  type ShootingZoneId,
  type ZoneStats,
} from './shotMap';

export interface ShotMapRenderInput {
  shots: readonly MappedShot[];
  stats: ReadonlyMap<ShootingZoneId, ZoneStats>;
  highlightZone?: ShootingZoneId | null;
  activeShotId?: string | null;
  /** Calibration note shown in the exported PNG footer. */
  calibrationText: string;
  /** Optional session label (e.g. date) shown under the exported title. */
  subtitle?: string;
  /** Draw header/footer chrome for the downloadable PNG. */
  export?: boolean;
}

const FONT_STACK = "Montserrat, Arial, Helvetica, sans-serif";

interface MaskCanvas {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  width: number;
  height: number;
}

let maskCache: MaskCanvas | null = null;

function hexToRgb(hex: string): [number, number, number] {
  const value = hex.replace('#', '');
  return [
    parseInt(value.slice(0, 2), 16),
    parseInt(value.slice(2, 4), 16),
    parseInt(value.slice(4, 6), 16),
  ];
}

function getMask(width: number, height: number): MaskCanvas | null {
  if (typeof document === 'undefined') return null;
  if (!maskCache) {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    maskCache = { canvas, ctx, width: 0, height: 0 };
  }
  if (maskCache.width !== width || maskCache.height !== height) {
    maskCache.canvas.width = width;
    maskCache.canvas.height = height;
    maskCache.width = width;
    maskCache.height = height;
  }
  return maskCache;
}

/** Translucent coloured zone overlay built as a low-res mask, then smoothed. */
function drawZoneOverlay(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  stats: ReadonlyMap<ShootingZoneId, ZoneStats>,
): void {
  const maskW = 180;
  const maskH = 135;
  const mask = getMask(maskW, maskH);
  if (!mask) return;
  const image = mask.ctx.createImageData(maskW, maskH);
  const data = image.data;
  const rgbByZone = new Map<ShootingZoneId, [number, number, number]>();
  for (const zone of SHOOTING_ZONES) {
    const st = stats.get(zone.id);
    if (st && st.attempted > 0 && st.pct != null) {
      rgbByZone.set(zone.id, hexToRgb(zoneFillColor(st.pct)));
    }
  }
  for (let y = 0; y < maskH; y++) {
    const v = (y + 0.5) / maskH;
    for (let x = 0; x < maskW; x++) {
      const u = (x + 0.5) / maskW;
      const idx = (y * maskW + x) * 4;
      if (
        u < MITJA_SIDELINE_LEFT ||
        u > MITJA_SIDELINE_RIGHT ||
        v < MITJA_BASELINE_V ||
        v > MITJA_HALFCOURT_V
      ) {
        continue;
      }
      const rgb = rgbByZone.get(zoneIdAtCourtDisplay(u, v));
      if (!rgb) continue;
      data[idx] = rgb[0];
      data[idx + 1] = rgb[1];
      data[idx + 2] = rgb[2];
      data[idx + 3] = 165;
    }
  }
  mask.ctx.putImageData(image, 0, 0);
  const previousSmoothing = ctx.imageSmoothingEnabled;
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(mask.canvas, 0, 0, width, height);
  ctx.imageSmoothingEnabled = previousSmoothing;
}

function roundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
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

function drawCenteredText(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
): void {
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText(text, x, y);
}

/**
 * Draw the complete shot map (CB Prat half-court template + zone overlay +
 * shot dots + zone percentages) into a 2D canvas of the given pixel size.
 * The same function renders the interactive on-screen map and the exported
 * 1448×1086 PNG.
 */
export function drawShotMap(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  image: HTMLImageElement | null,
  input: ShotMapRenderInput,
): void {
  ctx.save();
  ctx.clearRect(0, 0, width, height);
  if (image && image.complete && image.naturalWidth > 0) {
    ctx.drawImage(image, 0, 0, width, height);
  } else {
    ctx.fillStyle = '#e8edf3';
    ctx.fillRect(0, 0, width, height);
  }

  drawZoneOverlay(ctx, width, height, input.stats);

  // Shot dots.
  const dotRadius = Math.max(4, width * 0.0115);
  for (const shot of input.shots) {
    const dimmed = input.highlightZone != null && shot.zoneId !== input.highlightZone;
    const active = input.activeShotId === shot.event.id;
    ctx.globalAlpha = dimmed ? 0.28 : 0.96;
    ctx.beginPath();
    ctx.arc(shot.u * width, shot.v * height, active ? dotRadius * 1.3 : dotRadius, 0, Math.PI * 2);
    ctx.fillStyle = shot.outcome === 'made' ? '#16a34a' : '#dc2626';
    ctx.fill();
    ctx.lineWidth = Math.max(1.5, width * 0.0025);
    ctx.strokeStyle = active ? '#b79bff' : '#ffffff';
    ctx.stroke();
    if (active) {
      ctx.beginPath();
      ctx.arc(shot.u * width, shot.v * height, dotRadius * 1.9, 0, Math.PI * 2);
      ctx.lineWidth = Math.max(2, width * 0.004);
      ctx.strokeStyle = '#b79bff';
      ctx.stroke();
    }
  }
  ctx.globalAlpha = 1;

  // Zone percentage labels (only zones with attempts).
  const mainSize = Math.max(11, Math.round(width * 0.032));
  const subSize = Math.max(8, Math.round(width * 0.019));
  for (const zone of SHOOTING_ZONES) {
    const st = input.stats.get(zone.id);
    if (!st || st.attempted === 0 || st.pct == null) continue;
    const cx = zone.labelPos.u * width;
    const cy = zone.labelPos.v * height;
    const pctText = `${Math.round(st.pct)}%`;
    const subText = `${st.made}/${st.attempted}`;
    ctx.font = `800 ${mainSize}px ${FONT_STACK}`;
    const pctWidth = ctx.measureText(pctText).width;
    ctx.font = `600 ${subSize}px ${FONT_STACK}`;
    const subWidth = ctx.measureText(subText).width;
    const paddingX = Math.max(5, mainSize * 0.38);
    const paddingY = Math.max(3, mainSize * 0.22);
    const lineGap = Math.max(1, mainSize * 0.08);
    const boxW = Math.max(pctWidth, subWidth) + paddingX * 2;
    const boxH = mainSize + subSize + lineGap + paddingY * 2;
    const highlighted = input.highlightZone === zone.id;
    ctx.fillStyle = 'rgba(5, 8, 15, 0.62)';
    roundedRect(ctx, cx - boxW / 2, cy - boxH / 2, boxW, boxH, boxH * 0.28);
    ctx.fill();
    if (highlighted) {
      ctx.lineWidth = Math.max(2, width * 0.0035);
      ctx.strokeStyle = '#b79bff';
      roundedRect(ctx, cx - boxW / 2, cy - boxH / 2, boxW, boxH, boxH * 0.28);
      ctx.stroke();
    }
    // The label sits on a dark pill, so white text stays readable on every
    // zone colour (including the amber 50–70% range).
    ctx.fillStyle = '#ffffff';
    ctx.font = `800 ${mainSize}px ${FONT_STACK}`;
    drawCenteredText(ctx, pctText, cx, cy - boxH / 2 + paddingY + mainSize / 2);
    ctx.fillStyle = 'rgba(255, 255, 255, 0.86)';
    ctx.font = `600 ${subSize}px ${FONT_STACK}`;
    drawCenteredText(
      ctx,
      subText,
      cx,
      cy - boxH / 2 + paddingY + mainSize + lineGap + subSize / 2,
    );
  }

  if (input.export) {
    drawExportChrome(ctx, width, height, input);
  }
  ctx.restore();
}

function drawExportChrome(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  input: ShotMapRenderInput,
): void {
  let made = 0;
  let attempted = 0;
  for (const st of input.stats.values()) {
    made += st.made;
    attempted += st.attempted;
  }
  const pct = attempted > 0 ? Math.round((made / attempted) * 100) : 0;

  // Header bar (sits in the top margin above the baseline at v = 0.14).
  const headerH = height * 0.106;
  ctx.fillStyle = 'rgba(5, 8, 15, 0.86)';
  ctx.fillRect(0, 0, width, headerH);
  const marginX = width * 0.035;

  ctx.textAlign = 'left';
  ctx.textBaseline = 'middle';
  ctx.fillStyle = '#ffffff';
  ctx.font = `800 ${Math.round(width * 0.041)}px ${FONT_STACK}`;
  ctx.fillText('Mapa de tirs', marginX, headerH * 0.42);
  ctx.fillStyle = 'rgba(255, 255, 255, 0.72)';
  ctx.font = `500 ${Math.round(width * 0.018)}px ${FONT_STACK}`;
  ctx.fillText(input.subtitle ? `ShotCoach · ${input.subtitle}` : 'ShotCoach', marginX, headerH * 0.78);

  ctx.textAlign = 'right';
  ctx.fillStyle = '#ffffff';
  ctx.font = `800 ${Math.round(width * 0.038)}px ${FONT_STACK}`;
  ctx.fillText(`${made}/${attempted} · ${pct}%`, width - marginX, headerH * 0.42);
  ctx.fillStyle = 'rgba(255, 255, 255, 0.72)';
  ctx.font = `500 ${Math.round(width * 0.017)}px ${FONT_STACK}`;
  ctx.fillText('Encistellats / tirs', width - marginX, headerH * 0.78);

  // Footer bar (sits below the half-court line at v = 0.912).
  const footerY = height * 0.928;
  const footerH = height - footerY;
  ctx.fillStyle = 'rgba(5, 8, 15, 0.86)';
  ctx.fillRect(0, footerY, width, footerH);
  const centerY = footerY + footerH * 0.5;
  const legendSize = Math.round(width * 0.019);
  const dotR = footerH * 0.11;
  let x = marginX + dotR;
  ctx.textAlign = 'left';
  ctx.font = `600 ${legendSize}px ${FONT_STACK}`;
  ctx.fillStyle = '#ffffff';
  ctx.beginPath();
  ctx.arc(x, centerY, dotR, 0, Math.PI * 2);
  ctx.fillStyle = '#16a34a';
  ctx.fill();
  ctx.fillStyle = '#ffffff';
  ctx.fillText('Encistellat', x + dotR * 1.7, centerY);
  x += dotR * 1.7 + ctx.measureText('Encistellat').width + dotR * 2.4;
  ctx.beginPath();
  ctx.arc(x, centerY, dotR, 0, Math.PI * 2);
  ctx.fillStyle = '#dc2626';
  ctx.fill();
  ctx.fillStyle = '#ffffff';
  ctx.fillText('Fallat', x + dotR * 1.7, centerY);

  ctx.textAlign = 'right';
  ctx.fillStyle = 'rgba(255, 255, 255, 0.72)';
  ctx.font = `500 ${Math.round(width * 0.017)}px ${FONT_STACK}`;
  ctx.fillText(input.calibrationText, width - marginX, centerY);
}
