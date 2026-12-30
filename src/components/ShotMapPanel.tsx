import { useEffect, useMemo, useRef, useState, type PointerEvent } from 'react';
import { Download, RotateCcw } from 'lucide-react';
import type { RimEllipse } from '../lib/cameraGuidance';
import {
  DISTANCE_PRESETS,
  MITJA_IMAGE_ASPECT,
  SHOOTING_ZONES,
  buildShotMap,
  calibrationLabel,
  clampToCourtDisplay,
  computeZoneStats,
  releasePointFromEvent,
  zoneFillColor,
  zoneIdAtCourtDisplay,
  zoneTextColor,
  type CourtDisplayPoint,
  type DistancePresetId,
  type MappedShot,
  type ShootingZoneId,
} from '../lib/shotMap';
import { drawShotMap } from '../lib/shotMapRender';
import type { ShotEvent } from '../lib/session';
import { Button } from './ui/button';
import { Card } from './ui/card';

interface ShotMapPanelProps {
  events: ShotEvent[];
  rim: RimEllipse | null;
  frameAspect: number;
  stamp: string;
  startedAt: string;
}

const COURT_IMAGE_URL = '/mitjaPistaNoLogo.webp';
const EXPORT_WIDTH = 1448;
const EXPORT_HEIGHT = 1086;

function loadCourtImage(): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error('No s’ha pogut carregar la plantilla de la pista'));
    image.src = COURT_IMAGE_URL;
  });
}

function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

function formatDate(iso: string): string | undefined {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return undefined;
  return date.toLocaleDateString('ca-ES', { day: '2-digit', month: '2-digit', year: 'numeric' });
}

function distanceBetween(a: CourtDisplayPoint, b: CourtDisplayPoint): number {
  // Compare in image-space pixels so hit areas are isotropic on the 4:3 artwork.
  const dx = (a.u - b.u) * MITJA_IMAGE_ASPECT;
  const dy = a.v - b.v;
  return Math.hypot(dx, dy);
}

export function ShotMapPanel({ events, rim, frameAspect, stamp, startedAt }: ShotMapPanelProps) {
  const [calibrationShotId, setCalibrationShotId] = useState<string | null>(null);
  const [presetId, setPresetId] = useState<DistancePresetId>('ft');
  const [customDistance, setCustomDistance] = useState('5');
  const [overrides, setOverrides] = useState<Record<string, CourtDisplayPoint>>({});
  const [selectedZone, setSelectedZone] = useState<ShootingZoneId | null>(null);
  const [hoverZone, setHoverZone] = useState<ShootingZoneId | null>(null);
  const [dragId, setDragId] = useState<string | null>(null);
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [cssWidth, setCssWidth] = useState(0);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  const positionedEvents = useMemo(
    () => events.filter((event) => releasePointFromEvent(event) !== null),
    [events],
  );
  const manualOnlyCount = events.length - positionedEvents.length;
  const showMap = Boolean(rim && positionedEvents.length > 0);

  const effectiveReferenceId =
    calibrationShotId && positionedEvents.some((event) => event.id === calibrationShotId)
      ? calibrationShotId
      : null;
  const parsedCustom = Number(customDistance.replace(',', '.'));
  const referenceDistanceM =
    presetId === 'custom'
      ? parsedCustom
      : (DISTANCE_PRESETS.find((preset) => preset.id === presetId)?.distanceM ?? 0);
  const safeDistance =
    Number.isFinite(referenceDistanceM) && referenceDistanceM > 0 ? referenceDistanceM : 0;

  const calibration = useMemo(
    () => ({ referenceShotId: effectiveReferenceId, referenceDistanceM: safeDistance }),
    [effectiveReferenceId, safeDistance],
  );

  const mappedShots = useMemo(
    () =>
      showMap && rim
        ? buildShotMap(events, rim, frameAspect, calibration, overrides)
        : [],
    [showMap, rim, events, frameAspect, calibration, overrides],
  );
  const stats = useMemo(() => computeZoneStats(mappedShots), [mappedShots]);
  const calibrationText = useMemo(() => calibrationLabel(calibration, events), [calibration, events]);
  const subtitle = useMemo(() => formatDate(startedAt), [startedAt]);

  useEffect(() => {
    let cancelled = false;
    loadCourtImage()
      .then((loaded) => {
        if (!cancelled) setImage(loaded);
      })
      .catch(() => {
        if (!cancelled) setImage(null);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!showMap) return;
    const container = containerRef.current;
    if (!container) return;
    const update = () => setCssWidth(Math.max(0, Math.floor(container.clientWidth)));
    update();
    const observer = new ResizeObserver(update);
    observer.observe(container);
    return () => observer.disconnect();
  }, [showMap]);

  const highlightedZone = selectedZone ?? hoverZone;
  // Keyboard cursor over the court: arrows move it, Enter picks a shot/zone (#12).
  const [keyCursor, setKeyCursor] = useState<CourtDisplayPoint | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !showMap || cssWidth <= 0) return;
    const dpr = Math.min(2, typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1);
    const pixelWidth = Math.max(1, Math.round(cssWidth * dpr));
    const pixelHeight = Math.max(1, Math.round((cssWidth / MITJA_IMAGE_ASPECT) * dpr));
    if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    drawShotMap(ctx, pixelWidth, pixelHeight, image, {
      shots: mappedShots,
      stats,
      highlightZone: highlightedZone,
      activeShotId: dragId,
      calibrationText,
    });
    if (keyCursor) {
      const x = keyCursor.u * pixelWidth;
      const y = keyCursor.v * pixelHeight;
      const r = Math.max(8, pixelWidth * 0.012);
      ctx.beginPath();
      ctx.arc(x, y, r, 0, Math.PI * 2);
      ctx.strokeStyle = '#ffb020';
      ctx.lineWidth = 2;
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(x - r * 1.6, y);
      ctx.lineTo(x + r * 1.6, y);
      ctx.moveTo(x, y - r * 1.6);
      ctx.lineTo(x, y + r * 1.6);
      ctx.stroke();
    }
  }, [showMap, cssWidth, image, mappedShots, stats, highlightedZone, dragId, calibrationText, keyCursor]);

  const eventFromPointer = (event: PointerEvent<HTMLCanvasElement>): CourtDisplayPoint => {
    const rect = event.currentTarget.getBoundingClientRect();
    const u = rect.width > 0 ? (event.clientX - rect.left) / rect.width : 0;
    const v = rect.height > 0 ? (event.clientY - rect.top) / rect.height : 0;
    return { u: Math.min(1, Math.max(0, u)), v: Math.min(1, Math.max(0, v)) };
  };

  const findShotNear = (point: CourtDisplayPoint): MappedShot | null => {
    let best: MappedShot | null = null;
    let bestDistance = 0.045;
    for (const shot of mappedShots) {
      const distance = distanceBetween(point, shot);
      if (distance <= bestDistance) {
        bestDistance = distance;
        best = shot;
      }
    }
    return best;
  };

  const handlePointerDown = (event: PointerEvent<HTMLCanvasElement>) => {
    const point = eventFromPointer(event);
    const hit = findShotNear(point);
    if (hit) {
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
      setDragId(hit.event.id);
      setSelectedZone(hit.zoneId);
      return;
    }
    const onCourt = clampToCourtDisplay(point.u, point.v);
    setSelectedZone(zoneIdAtCourtDisplay(onCourt.u, onCourt.v));
  };

  const handlePointerMove = (event: PointerEvent<HTMLCanvasElement>) => {
    const point = eventFromPointer(event);
    if (dragId) {
      event.preventDefault();
      const clamped = clampToCourtDisplay(point.u, point.v);
      setOverrides((previous) => ({ ...previous, [dragId]: clamped }));
      return;
    }
    const onCourt = clampToCourtDisplay(point.u, point.v);
    setHoverZone(zoneIdAtCourtDisplay(onCourt.u, onCourt.v));
  };

  const endDrag = (event: PointerEvent<HTMLCanvasElement>) => {
    if (!dragId) return;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    setDragId(null);
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLCanvasElement>) => {
    const step = event.shiftKey ? 0.01 : 0.03;
    const current = keyCursor ?? { u: 0.5, v: 0.5 };
    if (event.key === 'ArrowLeft') setKeyCursor({ ...current, u: Math.max(0, current.u - step) });
    else if (event.key === 'ArrowRight') setKeyCursor({ ...current, u: Math.min(1, current.u + step) });
    else if (event.key === 'ArrowUp') setKeyCursor({ ...current, v: Math.max(0, current.v - step) });
    else if (event.key === 'ArrowDown') setKeyCursor({ ...current, v: Math.min(1, current.v + step) });
    else if (event.key === 'Enter' || event.key === ' ') {
      const onCourt = clampToCourtDisplay(current.u, current.v);
      const hit = findShotNear(onCourt);
      setSelectedZone(hit ? hit.zoneId : zoneIdAtCourtDisplay(onCourt.u, onCourt.v));
    } else return;
    event.preventDefault();
  };

  const downloadPng = async () => {
    setExporting(true);
    setExportError(null);
    try {
      let courtImage = image;
      if (!courtImage) {
        courtImage = await loadCourtImage();
        setImage(courtImage);
      }
      const canvas = document.createElement('canvas');
      canvas.width = EXPORT_WIDTH;
      canvas.height = EXPORT_HEIGHT;
      const ctx = canvas.getContext('2d');
      if (!ctx) throw new Error('Canvas no disponible');
      drawShotMap(ctx, EXPORT_WIDTH, EXPORT_HEIGHT, courtImage, {
        shots: mappedShots,
        stats,
        highlightZone: null,
        calibrationText,
        subtitle,
        export: true,
      });
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
      if (!blob) throw new Error('No s’ha pogut generar el PNG');
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `shotcoach-mapa-tirs-${stamp}.png`;
      document.body.appendChild(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch {
      setExportError('No s’ha pogut descarregar el PNG. Torna-ho a provar.');
    } finally {
      setExporting(false);
    }
  };

  const detailZoneId = selectedZone ?? hoverZone;
  const detailZone = detailZoneId
    ? SHOOTING_ZONES.find((zone) => zone.id === detailZoneId) ?? null
    : null;
  const detailStats = detailZoneId ? stats.get(detailZoneId) : null;
  const hasOverrides = Object.keys(overrides).length > 0;
  const referenceIndex = effectiveReferenceId
    ? events.findIndex((event) => event.id === effectiveReferenceId) + 1
    : 0;

  return (
    <Card className="overflow-hidden" aria-labelledby="shot-map-title">
      <div className="flex flex-col gap-4 p-4 sm:p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0">
            <h3 id="shot-map-title" className="text-lg font-bold text-ink sm:text-xl">
              Mapa de tirs
            </h3>
            <p className="mt-0.5 text-sm text-ink-muted">
              Percentatge encistellat des de cada zona. Toca una zona o arrossega els punts per
              ajustar la posició.
            </p>
          </div>
          {showMap && (
            <Button
              variant="primary"
              onClick={() => void downloadPng()}
              loading={exporting}
              disabled={exporting || mappedShots.length === 0}
            >
              <Download className="h-4 w-4" aria-hidden="true" />
              Descarregar PNG
            </Button>
          )}
        </div>

        {!rim && (
          <p className="rounded-control border border-line bg-canvas px-3.5 py-3 text-sm text-ink-muted">
            El mapa de tirs necessita la calibració del cèrcol. Torna a gravar la sessió calibrant
            el cèrcol (automàticament o amb dos tocs al cèrcol) per veure les posicions.
          </p>
        )}

        {rim && positionedEvents.length === 0 && (
          <p className="rounded-control border border-line bg-canvas px-3.5 py-3 text-sm text-ink-muted">
            Encara no hi ha tirs amb posició. Els tirs marcats manualment no es poden situar al
            mapa; amb la detecció automàtica els punts apareixeran aquí.
          </p>
        )}

        {showMap && (
          <>
            <div className="flex flex-col gap-3 rounded-control border border-line bg-canvas p-3.5">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                <label
                  htmlFor="shot-map-reference"
                  className="text-xs font-semibold text-ink-muted"
                >
                  Tir de referència
                </label>
                <select
                  id="shot-map-reference"
                  value={effectiveReferenceId ?? ''}
                  onChange={(event) => setCalibrationShotId(event.target.value || null)}
                  className="min-h-10 min-w-0 flex-1 rounded-control border border-line bg-surface px-3 py-2 text-sm font-semibold text-ink"
                >
                  <option value="">Cap (calibratge orientatiu)</option>
                  {positionedEvents.map((event) => {
                    const index = events.indexOf(event) + 1;
                    return (
                      <option key={event.id} value={event.id}>
                        Tir {index} · {event.outcome === 'made' ? 'encistellat' : 'fallat'} ·{' '}
                        {formatElapsed(event.elapsedMs)}
                      </option>
                    );
                  })}
                </select>
              </div>
              <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Distància del tir de referència">
                {DISTANCE_PRESETS.map((preset) => {
                  const selected = presetId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => setPresetId(preset.id)}
                      aria-pressed={selected}
                      className={`min-h-9 rounded-full border px-3 py-1.5 text-xs font-semibold transition ${
                        selected
                          ? 'border-brand-500 bg-brand-50 text-brand-700 dark:bg-brand-950/50 dark:text-brand-300'
                          : 'border-line bg-surface text-ink-muted'
                      }`}
                    >
                      {preset.label}
                      {preset.distanceM > 0
                        ? ` · ${preset.distanceM.toLocaleString('ca-ES')} m`
                        : ''}
                    </button>
                  );
                })}
                {presetId === 'custom' && (
                  <span className="inline-flex items-center gap-1.5 text-sm text-ink">
                    <input
                      type="number"
                      inputMode="decimal"
                      min={1}
                      max={30}
                      step={0.1}
                      value={customDistance}
                      onChange={(event) => setCustomDistance(event.target.value)}
                      aria-label="Distància personalitzada en metres"
                      className="w-20 min-h-9 rounded-control border border-line bg-surface px-2.5 py-1.5 text-sm font-semibold text-ink"
                    />
                    <span className="text-ink-muted">m</span>
                  </span>
                )}
              </div>
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
                <span>
                  {effectiveReferenceId && safeDistance > 0
                    ? `${calibrationText} · la resta de tirs es calculen respecte d'aquest.`
                    : 'Indica un tir de referència i una distància coneguda (per exemple, un tir lliure = 4,6 m) per calibrar les distàncies.'}
                  {hasOverrides ? ' · Posicions ajustades manualment.' : ''}
                </span>
                {hasOverrides && (
                  <button
                    type="button"
                    onClick={() => setOverrides({})}
                    className="inline-flex items-center gap-1 text-xs font-semibold text-brand-text"
                  >
                    <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                    Restablir posicions
                  </button>
                )}
              </div>
            </div>

            {manualOnlyCount > 0 && (
              <p className="text-xs text-ink-muted">
                {manualOnlyCount === 1
                  ? '1 tir marcat manualment no té posició i no surt al mapa.'
                  : `${manualOnlyCount} tirs marcats manualment no tenen posició i no surten al mapa.`}
              </p>
            )}

            <div
              ref={containerRef}
              className="relative w-full overflow-hidden rounded-card border border-line bg-canvas"
            >
              <canvas
                ref={canvasRef}
                role="application"
                tabIndex={0}
                aria-label="Mapa de tirs de la pista amb percentatges per zona. Fletxes per moure el cursor i Enter per seleccionar una zona o un tir."
                onKeyDown={handleKeyDown}
                onFocus={() => setKeyCursor((c) => c ?? { u: 0.5, v: 0.5 })}
                onBlur={() => setKeyCursor(null)}
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={endDrag}
                onPointerCancel={endDrag}
                onPointerLeave={() => setHoverZone(null)}
                style={{
                  display: 'block',
                  width: '100%',
                  height: 'auto',
                  aspectRatio: `${EXPORT_WIDTH} / ${EXPORT_HEIGHT}`,
                  touchAction: 'none',
                  cursor: dragId ? 'grabbing' : 'crosshair',
                }}
              />
            </div>

            <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-xs text-ink-muted">
              <span className="inline-flex items-center gap-1.5">
                <span className="h-2.5 w-2.5 rounded-full bg-[#16a34a]" aria-hidden="true" />
                Encistellat
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="h-2.5 w-2.5 rounded-full bg-[#dc2626]" aria-hidden="true" />
                Fallat
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="h-2.5 w-2.5 rounded-sm bg-[#ab261d]" aria-hidden="true" />
                &lt; 50%
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="h-2.5 w-2.5 rounded-sm bg-[#f2bf56]" aria-hidden="true" />
                50–70%
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className="h-2.5 w-2.5 rounded-sm bg-[#56973b]" aria-hidden="true" />
                &gt; 70%
              </span>
              <span className="ml-auto">Tirs situats al mapa: {mappedShots.length}</span>
            </div>

            <div
              role="status"
              aria-live="polite"
              className="flex min-h-12 items-center gap-3 rounded-control border border-line bg-canvas px-3.5 py-2.5 text-sm"
            >
              {detailZone && detailStats ? (
                <>
                  <span
                    className="flex h-9 min-w-14 items-center justify-center rounded-control px-2 text-sm font-extrabold"
                    style={{
                      backgroundColor:
                        detailStats.attempted > 0 ? zoneFillColor(detailStats.pct) : '#64748b',
                      color:
                        detailStats.attempted > 0
                          ? zoneTextColor(detailStats.pct)
                          : '#ffffff',
                    }}
                  >
                    {detailStats.pct == null ? '—' : `${Math.round(detailStats.pct)}%`}
                  </span>
                  <span className="min-w-0">
                    <span className="block font-bold text-ink">{detailZone.label}</span>
                    <span className="block text-xs text-ink-muted">
                      {detailStats.attempted > 0
                        ? `${detailStats.made} encistellats de ${detailStats.attempted} tirs`
                        : 'Cap tir registrat en aquesta zona'}
                    </span>
                  </span>
                </>
              ) : (
                <span className="text-ink-muted">
                  Toca una zona o un punt del mapa per veure el percentatge i els tirs.
                  {effectiveReferenceId && referenceIndex > 0
                    ? ` Tir de referència: Tir ${referenceIndex}.`
                    : ''}
                </span>
              )}
            </div>
          </>
        )}

        {exportError && (
          <p role="alert" className="text-sm font-semibold text-danger-ink">
            {exportError}
          </p>
        )}
      </div>
    </Card>
  );
}
