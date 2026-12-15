import { useEffect, useMemo } from 'react';
import { Download, FileJson, RotateCcw } from 'lucide-react';
import {
  buildSessionExport,
  extensionForMimeType,
  formatDuration,
  tallyShots,
} from '../lib/session';
import { Button, buttonVariants } from './ui/button';
import { Card } from './ui/card';
import type { FinishedRecording } from './RecordingSession';

interface SessionSummaryProps {
  recording: FinishedRecording;
  onReset: () => void;
}

export function SessionSummary({ recording, onReset }: SessionSummaryProps) {
  const tally = tallyShots(recording.events);
  const videoUrl = useMemo(() => URL.createObjectURL(recording.blob), [recording.blob]);

  useEffect(() => {
    return () => URL.revokeObjectURL(videoUrl);
  }, [videoUrl]);

  const stamp = recording.startedAt.replace(/[^0-9]/g, '').slice(0, 14);
  const videoName = `shotcoach-${stamp}.${extensionForMimeType(recording.mimeType)}`;
  const jsonName = `shotcoach-${stamp}.json`;

  const stats = [
    { label: 'Tirs fets', value: String(tally.shots) },
    { label: 'Encistellats', value: String(tally.makes) },
    { label: 'Fallats', value: String(tally.misses) },
    { label: 'Efectivitat', value: `${tally.percentage}%` },
    { label: 'Durada', value: formatDuration(recording.durationMs) },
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
    <section aria-labelledby="summary-title">
      <p className="text-xs font-bold tracking-[0.14em] text-brand-text uppercase">Sessió acabada</p>
      <h2 id="summary-title" className="mt-2 text-3xl font-extrabold text-ink">
        Resum de l'entrenament
      </h2>

      <dl className="my-6 grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-5">
        {stats.map((stat) => (
          <Card key={stat.label} className="p-4 text-center">
            <dt className="mb-1 text-sm text-ink-muted">{stat.label}</dt>
            <dd className="text-3xl font-extrabold text-ink tabular-nums">{stat.value}</dd>
          </Card>
        ))}
      </dl>

      <video
        className="max-h-[60vh] w-full rounded-card-lg border border-line bg-black shadow-sm"
        src={videoUrl}
        controls
        playsInline
        aria-label="Vídeo de la sessió gravada"
      />

      <div className="mt-5 flex flex-wrap gap-3">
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

      <p className="mt-4 text-sm text-ink-muted">
        El vídeo es descarrega en aquest dispositiu. La pujada automàtica a l'ordinador queda fora d'aquesta primera versió.
      </p>
    </section>
  );
}
