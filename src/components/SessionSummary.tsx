import { useEffect, useMemo } from 'react';
import { Download, FileJson, RotateCcw } from 'lucide-react';
import {
  buildSessionExport,
  extensionForMimeType,
  formatDuration,
  tallyShots,
} from '../lib/session';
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
              ? `Ratxa prèvia al primer fallo: ${gs.runBeforeFirstMiss} encerts`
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
    link.click();
    URL.revokeObjectURL(jsonUrl);
  };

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
        <a className={buttonVariants({ variant: 'primary', size: 'lg' })} href={videoUrl} download={videoName}>
          <Download className="h-4 w-4" aria-hidden="true" />
          Descarregar el vídeo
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

      <p className="text-sm text-ink-muted">
        El vídeo es descarrega en aquest dispositiu. La pujada automàtica a l'ordinador queda fora d'aquesta primera versió.
      </p>
    </section>
  );
}
