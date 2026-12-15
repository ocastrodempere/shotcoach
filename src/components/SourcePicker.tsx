import { ArrowRight, Landmark, Smartphone } from 'lucide-react';
import { Badge } from './ui/badge';
import { Button } from './ui/button';
import { Card } from './ui/card';

interface SourcePickerProps {
  onSelectDevice: () => void;
}

const iconTileClassName =
  'flex h-11 w-11 shrink-0 items-center justify-center rounded-control bg-brand-50 text-brand-600 dark:bg-brand-950/40 dark:text-brand-300';

export function SourcePicker({ onSelectDevice }: SourcePickerProps) {
  return (
    <section
      aria-labelledby="picker-title"
      className="animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-5"
    >
      <header className="flex flex-col gap-1">
        <h2 id="picker-title" className="text-xl font-bold text-ink">
          Nova sessió de tir
        </h2>
        <p className="text-sm text-ink-muted">
          Grava la sessió i porta el recompte de tirs mentre llences a cistella.
        </p>
      </header>

      <div className="grid gap-3 md:grid-cols-2 md:gap-4">
        <button
          type="button"
          onClick={onSelectDevice}
          className="group flex min-h-48 cursor-pointer flex-col items-start gap-3 rounded-card-lg border border-line/60 bg-surface p-4 text-left shadow-sm transition duration-150 hover:border-brand-text/25 hover:shadow-elevation-1 focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:outline-none active:scale-[0.98] md:p-5 dark:border-line/70 dark:hover:border-brand-text/40"
        >
          <span className="flex w-full items-start justify-between gap-2">
            <span className={iconTileClassName} aria-hidden="true">
              <Smartphone className="h-5 w-5" />
            </span>
            <Badge tone="success" dot>
              Disponible
            </Badge>
          </span>
          <span className="text-base font-semibold tracking-tight text-ink">Càmera del mòbil</span>
          <span className="text-sm leading-relaxed text-ink-soft">
            Grava amb aquest dispositiu, amb vista prèvia i guies de col·locació.
          </span>
          <span className="mt-auto inline-flex items-center gap-1.5 text-sm font-semibold text-brand-text">
            Grava amb aquest dispositiu
            <ArrowRight
              className="h-4 w-4 transition-transform group-hover:translate-x-0.5"
              aria-hidden="true"
            />
          </span>
        </button>

        <Card
          className="flex min-h-48 flex-col items-start gap-3 p-4 opacity-75 md:p-5"
          aria-disabled="true"
        >
          <span className="flex w-full items-start justify-between gap-2">
            <span
              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-control bg-surface-sunken text-ink-muted"
              aria-hidden="true"
            >
              <Landmark className="h-5 w-5" />
            </span>
            <Badge tone="neutral">Pròximament</Badge>
          </span>
          <span className="text-base font-semibold tracking-tight text-ink">Càmera del pavelló</span>
          <span className="text-sm leading-relaxed text-ink-soft">
            Només per a la pista central. S'activarà més endavant.
          </span>
          <Button variant="secondary" disabled className="mt-auto">
            Pròximament
          </Button>
        </Card>
      </div>
    </section>
  );
}
