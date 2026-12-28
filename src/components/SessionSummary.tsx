import { useEffect, useMemo, useRef, useState } from 'react';
import { Download, FileJson, RotateCcw } from 'lucide-react';
import {
  buildSessionExport,
  extensionForMimeType,
  formatDuration,
  pickRecordingMimeType,
  tallyShots,
} from '../lib/session';
import { drawVideoHud } from '../lib/videoOverlay';
import { ShotMapPanel } from './ShotMapPanel';
import { Badge } from './ui/badge';
import { Button, buttonVariants } from './ui/button';
import { Card } from './ui/card';
import type { FinishedRecording } from './RecordingSession';
import {
  SESSION_MODE_OPTIONS,
  evaluateGoal,
  zonesAndPointsForEvents,
} from '../lib/sessionModes';
import { formatMetric, type SessionRecord } from '../lib/sessionRecords';

interface SessionSummaryProps {
  recording: FinishedRecording;
  onReset: () => void;
  recordOutcome?: {
    record: SessionRecord;
    isRecord: boolean;
    previousBest?: SessionRecord;
  } | null;
}

export function SessionSummary({ recording, onReset, recordOutcome }: SessionSummaryProps) {
  const tally = tallyShots(recording.events);
  const mode = recording.mode ?? { type: 'libre' as const };
  const modeLabel = SESSION_MODE_OPTIONS.find((o) => o.type === mode.type)?.label ?? mode.type;
  const goalMaps = useMemo(
    () => zonesAndPointsForEvents(recording.events, recording.rim, recording.frameAspect),
    [recording.events, recording.rim, recording.frameAspect],
  );
  const goal = useMemo(
    () =>
      evaluateGoal(mode, recording.events, {
        nowMs: recording.durationMs,
        startedAtMs: 0,
        zonesById: goalMaps.zonesById,
        pointsById: goalMaps.pointsById,
      }),
    [goalMaps, mode, recording.durationMs, recording.events],
  );
  const gs = goal.stats;
  const verdict =
    mode.type === 'intentos'
      ? `${gs.makes}/${gs.attempts} encertats (${tally.percentage}%)`
      : mode.type === 'aciertos' || mode.type === 'contrarreloj'
        ? goal.reached
          ? `Objectiu assolit en ${formatDuration(gs.completionMs ?? gs.durationMs)}`
          : `${gs.makes}/${mode.target ?? '?'} encerts — objectiu no assolit`
        : mode.type === 'racha'
          ? goal.reached
            ? `Ratxa de ${mode.target ?? gs.bestStreak} aconseguida en ${gs.attempts} tirs`
            : `Millor ratxa: ${gs.bestStreak} encerts seguits`
          : mode.type === 'tiempo'
            ? goal.reached
              ? `Temps completat — ${gs.makes} encerts en ${formatDuration(gs.durationMs)}`
              : `Temps aturat als ${formatDuration(gs.durationMs)} — ${gs.makes} encerts`
            : mode.type === 'hastaFallar'
              ? `Ratxa prèvia al primer tir fallat: ${gs.runBeforeFirstMiss} encerts`
              : mode.type === 'puntos'
                ? `${gs.points} punts${goal.reached ? ' — objectiu assolit' : ''}`
                : mode.type === 'zonas'
                  ? `${gs.distinctZonesMade} zones amb encert${goal.reached ? ' — circuit complet' : ''}`
                  : mode.type === 'duelo'
                    ? gs.winner
                      ? `Guanya ${gs.winner} (${gs.playerMakes.A}–${gs.playerMakes.B})`
                      : `Sense guanyador encara (A ${gs.playerMakes.A} — B ${gs.playerMakes.B})`
                    : '';
  const videoUrl = useMemo(() => URL.createObjectURL(recording.blob), [recording.blob]);

  useEffect(() => {
    return () => URL.revokeObjectURL(videoUrl);
  }, [videoUrl]);

  const stamp = recording.startedAt.replace(/[^0-9]/g, '').slice(0, 14);
  const videoName = `shotcoach-${stamp}.${extensionForMimeType(recording.mimeType)}`;
  const jsonName = `shotcoach-${stamp}.json`;

  const stats = [
    { label: 'Tirs fets', value: String(tally.shots), highlight: false },
    { label: 'Encistellats', value: String(tally.makes), highlight: false },
    { label: 'Fallats', value: String(tally.misses), highlight: false },
    { label: 'Efectivitat', value: `${tally.percentage}%`, highlight: true },
    { label: 'Durada', value: formatDuration(recording.durationMs), highlight: false },
  ];

  const ds = recording.detectionStats ?? null;
  const dsFps = ds
    ? Math.round((ds.processedFrames / Math.max(1, recording.durationMs / 1000)) * 10) / 10
    : 0;
  const dsSeenPct = ds && ds.processedFrames
    ? Math.round((ds.ballSeenFrames * 100) / ds.processedFrames)
    : 0;
  const dsOccludedPct = ds && ds.processedFrames
    ? Math.round((ds.occludedFrames * 100) / ds.processedFrames)
    : 0;

  const downloadJson = () => {
    const payload = buildSessionExport({
      startedAt: recording.startedAt,
      durationMs: recording.durationMs,
      mimeType: recording.mimeType,
      events: recording.events,
    });
    const jsonUrl = URL.createObjectURL(new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = jsonUrl;
    link.download = jsonName;
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(jsonUrl), 1000);
  };

  // Exported video with the cumulative shot total burned in (REC + Tirs/
  // Encistellats HUD drawn per frame while the recording is replayed through
  // a canvas MediaRecorder — realtime playback).
  const [exportingOverlay, setExportingOverlay] = useState(false);
  const [exportProgress, setExportProgress] = useState(0);
  const [exportError, setExportError] = useState<string | null>(null);
  const cancelExportRef = useRef<(() => void) | null>(null);

  const downloadOverlayVideo = async () => {
    if (exportingOverlay) return;
    setExportError(null);
    const video = document.createElement('video');
    video.src = videoUrl;
    video.muted = true;
    video.playsInline = true;
    try {
      await new Promise<void>((resolve, reject) => {
        video.onloadedmetadata = () => resolve();
        video.onerror = () => reject(new Error('load'));
      });
    } catch {
      setExportError('No s’ha pogut llegir el vídeo per generar-ne la còpia amb el total.');
      return;
    }
    const canvas = document.createElement('canvas');
    const scale = Math.min(1, 1280 / Math.max(1, video.videoWidth));
    canvas.width = Math.max(2, Math.round(video.videoWidth * scale));
    canvas.height = Math.max(2, Math.round(video.videoHeight * scale));
    const ctx = canvas.getContext('2d');
    if (!ctx || typeof canvas.captureStream !== 'function') {
      setExportError(
        'Aquest navegador no pot generar el vídeo amb el total; descarrega el vídeo original.',
      );
      return;
    }
    const stream = canvas.captureStream(30);
    const mimeType = pickRecordingMimeType();
    let recorder: MediaRecorder;
    try {
      recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
    } catch {
      setExportError('No s’ha pogut iniciar la gravació del vídeo amb el total en aquest navegador.');
      return;
    }
    const chunks: Blob[] = [];
    recorder.ondataavailable = (e) => {
      if (e.data.size > 0) chunks.push(e.data);
    };
    let cancelled = false;
    let rafHandle = 0;
    const stopDrawLoop = () => {
      if (rafHandle) {
        cancelAnimationFrame(rafHandle);
        rafHandle = 0;
      }
    };
    cancelExportRef.current = () => {
      cancelled = true;
      stopDrawLoop();
      try {
        video.pause();
      } catch {
        // already stopped
      }
      if (recorder.state === 'recording') recorder.stop();
    };
    recorder.onstop = () => {
      cancelExportRef.current = null;
      stopDrawLoop();
      setExportingOverlay(false);
      stream.getVideoTracks().forEach((t) => t.stop());
      if (cancelled) return;
      const blob = new Blob(chunks, { type: recorder.mimeType || mimeType || 'video/webm' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `shotcoach-${stamp}-total.${extensionForMimeType(blob.type)}`;
      document.body.appendChild(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    };
    setExportingOverlay(true);
    setExportProgress(0);
    recorder.start(200);
    const drawFrame = () => {
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      drawVideoHud(ctx, canvas.width, canvas.height, video.currentTime * 1000, recording.events);
    };
    drawFrame();
    const onTime = () => {
      drawFrame();
      setExportProgress(
        Math.min(100, Math.round((video.currentTime * 1000 * 100) / Math.max(1, recording.durationMs))),
      );
    };
    video.addEventListener('timeupdate', onTime);
    video.onended = () => {
      video.removeEventListener('timeupdate', onTime);
      if (recorder.state === 'recording') recorder.stop();
    };
    try {
      await video.play();
    } catch {
      setExportError('No s’ha pogut reproduir el vídeo per generar la còpia amb el total.');
      cancelExportRef.current?.();
    }
  };

  const cancelOverlayExport = () => cancelExportRef.current?.();

  // If the summary unmounts mid-export, stop everything quietly.
  useEffect(() => () => cancelExportRef.current?.(), []);

  return (
    <section aria-labelledby="summary-title" className="animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-6">
      <header className="flex flex-col gap-1">
        <div>
          <Badge tone="brand">Sessió acabada</Badge>
        </div>
        <h2 id="summary-title" className="mt-1 text-2xl font-bold text-ink sm:text-3xl">
          Resum de l'entrenament
        </h2>
        <p className="text-sm text-ink-muted">
          Revisa el vídeo, consulta el mapa de tirs i descarrega la sessió en aquest dispositiu.
        </p>
      </header>

      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-5">
        {stats.map((stat) => (
          <Card key={stat.label} className="p-4">
            <dt className="text-xs text-ink-muted">{stat.label}</dt>
            <dd
              className={`mt-1 text-2xl font-extrabold tabular-nums ${
                stat.highlight ? 'text-brand-text' : 'text-ink'
              }`}
            >
              {stat.value}
            </dd>
          </Card>
        ))}
      </dl>

      {mode.type !== 'libre' && (
        <Card className="flex flex-col gap-1 p-4">
          <Badge tone={goal.reached ? 'success' : 'neutral'} dot>
            {modeLabel}
          </Badge>
          <p className="mt-1 font-semibold text-ink">{verdict}</p>
          {recordOutcome?.isRecord && (
            <p className="text-sm font-semibold text-brand-text">Nou rècord en aquest mode!</p>
          )}
          {!recordOutcome?.isRecord && recordOutcome?.previousBest && recordOutcome.record.counted && (
            <p className="text-sm text-ink-muted">
              Rècord actual: {formatMetric(recordOutcome.previousBest)}
            </p>
          )}
        </Card>
      )}

      {ds && (
        <Card className="flex flex-col gap-1 p-4">
          <Badge tone="neutral" dot>
            Qualitat de detecció
          </Badge>
          <p className="text-sm text-ink">
            Anàlisi a {dsFps} fps · pilota vista el {dsSeenPct}% · vista tapada el {dsOccludedPct}%
          </p>
          {dsSeenPct < 30 && (
            <p className="text-sm text-ink-muted">
              Molt poc senyal de pilota: apropa la càmera al tirador o revisa la calibració de l’aro.
            </p>
          )}
          {dsOccludedPct > 15 && (
            <p className="text-sm text-ink-muted">
              Moltes oclusions: mentre algú passa per davant de la càmera el recompte s’atura.
            </p>
          )}
        </Card>
      )}

      <Card className="overflow-hidden">
        <video
          className="block max-h-[60vh] w-full bg-black"
          src={videoUrl}
          controls
          playsInline
          aria-label="Vídeo de la sessió gravada"
        />
      </Card>

      <ShotMapPanel
        events={recording.events}
        rim={recording.rim}
        frameAspect={recording.frameAspect > 0 ? recording.frameAspect : 16 / 9}
        stamp={stamp}
        startedAt={recording.startedAt}
      />

      <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
        <Button
          variant="primary"
          size="lg"
          onClick={() => void downloadOverlayVideo()}
          disabled={exportingOverlay}
        >
          <Download className="h-4 w-4" aria-hidden="true" />
          {exportingOverlay
            ? `Generant vídeo amb el total… ${exportProgress}%`
            : 'Descarregar vídeo amb el total'}
        </Button>
        {exportingOverlay && (
          <Button variant="ghost" size="lg" onClick={cancelOverlayExport}>
            Cancel·la
          </Button>
        )}
        <a className={buttonVariants({ variant: 'secondary', size: 'lg' })} href={videoUrl} download={videoName}>
          <Download className="h-4 w-4" aria-hidden="true" />
          Descarregar el vídeo original
        </a>
        <Button variant="secondary" size="lg" onClick={downloadJson}>
          <FileJson className="h-4 w-4" aria-hidden="true" />
          Descarregar les dades de la sessió (.json)
        </Button>
        <Button variant="ghost" size="lg" onClick={onReset}>
          <RotateCcw className="h-4 w-4" aria-hidden="true" />
          Nova sessió
        </Button>
      </div>

      {exportError && (
        <p role="alert" className="text-sm text-danger-text">
          {exportError}
        </p>
      )}

      <p className="text-sm text-ink-muted">
        El vídeo amb el total es genera en aquest dispositiu reproduint la gravació (tarda el mateix que el vídeo).
        El vídeo es descarrega en aquest dispositiu. La pujada automàtica a l'ordinador queda fora d'aquesta primera versió.
      </p>
    </section>
  );
}
