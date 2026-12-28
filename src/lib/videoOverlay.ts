import { formatDuration, tallyShots, type ShotEvent } from './session';

/** Cumulative tally of events at or before a playback position. */
export function tallyAt(events: readonly ShotEvent[], elapsedMs: number) {
  return tallyShots(events.filter((e) => e.elapsedMs <= elapsedMs));
}

export interface VideoHudContext {
  fillStyle: string | CanvasGradient | CanvasPattern;
  font: string;
  textAlign: string;
  textBaseline: string;
  fillRect(x: number, y: number, w: number, h: number): void;
  roundRect?(x: number, y: number, w: number, h: number, r: number): void;
  beginPath(): void;
  arc(x: number, y: number, radius: number, startAngle: number, endAngle: number): void;
  fill(): void;
  fillText(text: string, x: number, y: number): void;
  measureText(text: string): { width: number };
}

/**
 * Burn the live HUD into an exported frame: REC clock on the left and the
 * cumulative "shots / makes" total (with percentage) on the right, counting
 * up at each event's timestamp — so the exported video itself carries the
 * session totals, ending on the final count.
 */
export function drawVideoHud(
  ctx: VideoHudContext,
  width: number,
  height: number,
  elapsedMs: number,
  events: readonly ShotEvent[],
): void {
  const tally = tallyAt(events, elapsedMs);
  const pad = Math.max(8, width * 0.02);
  const barH = Math.max(34, height * 0.09);
  const barW = width - pad * 2;
  const cy = pad + barH / 2;

  ctx.fillStyle = 'rgba(5,8,15,0.72)';
  ctx.beginPath();
  if (typeof ctx.roundRect === 'function') ctx.roundRect(pad, pad, barW, barH, barH * 0.25);
  else ctx.fillRect(pad, pad, barW, barH);
  ctx.fill();

  // REC marker + clock (left).
  ctx.fillStyle = '#f04438';
  ctx.beginPath();
  ctx.arc(pad + barH * 0.45, cy, barH * 0.09, 0, Math.PI * 2);
  ctx.fill();
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  ctx.font = `600 ${Math.round(barH * 0.36)}px system-ui, sans-serif`;
  ctx.fillStyle = '#ffffff';
  ctx.fillText(`REC ${formatDuration(elapsedMs)}`, pad + barH * 0.75, cy + 1);

  // Cumulative total (right): label, score and percentage in reading order.
  const scoreText = `${tally.shots} / ${tally.makes}`;
  const pctText = `${tally.percentage}%`;
  const labelText = 'Tirs · Encistellats';
  const scoreFont = `800 ${Math.round(barH * 0.55)}px system-ui, sans-serif`;
  const smallFont = `600 ${Math.round(barH * 0.3)}px system-ui, sans-serif`;
  const gap = barH * 0.35;
  ctx.font = smallFont;
  const pctW = ctx.measureText(pctText).width;
  ctx.font = scoreFont;
  const scoreW = ctx.measureText(scoreText).width;
  const right = width - pad - barH * 0.35;

  ctx.textAlign = 'right';
  ctx.fillStyle = '#b79bff';
  ctx.fillText(pctText, right, cy + 1);
  ctx.font = scoreFont;
  ctx.fillStyle = '#ffffff';
  ctx.fillText(scoreText, right - pctW - gap, cy + 1);
  ctx.font = smallFont;
  ctx.fillStyle = 'rgba(255,255,255,0.75)';
  ctx.fillText(labelText, right - pctW - gap - scoreW - gap, cy + 1);
}
