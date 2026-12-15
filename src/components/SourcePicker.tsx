import { ArrowRight, Landmark, Smartphone } from 'lucide-react';
import { Badge } from './ui/badge';
import { Button } from './ui/button';
import { Card } from './ui/card';

interface SourcePickerProps {
  onSelectDevice: () => void;
}

const iconTileClassName =
  'flex h-12 w-12 shrink-0 items-center justify-center rounded-control bg-brand-50 text-brand-600 dark:bg-brand-950/40 dark:text-brand-300';

export function SourcePicker({ onSelectDevice }: SourcePickerProps) {
  return (
    <section aria-labelledby="picker-title">
      <p className="text-xs font-bold tracking-[0.14em] text-brand-text uppercase">Pas 1 · Tria com gravar</p>
      <h2 id="picker-title" className="mt-2 text-3xl font-extrabold text-ink">
        Nova sessió de tir
      </h2>
      <p className="mt-2 text-ink-soft">Grava la sessió i porta el recompte de tirs mentre llences a cistella.</p>

      <div className="mt-6 grid gap-4 md:grid-cols-2">
        <button
          type="button"
          onClick={onSelectDevice}
          className="group flex min-h-56 flex-col items-start gap-3 rounded-card-lg border border-line bg-surface p-6 text-left shadow-sm transition hover:border-brand-400 hover:shadow-elevation-1 focus-visible:ring-2 focus-visible:ring-brand-400 focus-visible:outline-none"
        >
          <Badge tone="success" dot className="self-end">
            Disponible
          </Badge>
          <span className={iconTileClassName} aria-hidden="true">
            <Smartphone className="h-6 w-6" />
          </span>
          <span className="text-xl font-extrabold text-ink">Càmera del mòbil</span>
          <span className="leading-relaxed text-ink-soft">
            Grava amb aquest dispositiu, amb vista prèvia i guies de col·locació.
          </span>
          <span className="mt-auto inline-flex items-center gap-2 font-bold text-brand-text">
            Grava amb aquest dispositiu
            <ArrowRight className="h-4 w-4 transition-transform group-hover:translate-x-1" aria-hidden="true" />
          </span>
        </button>

        <Card className="flex min-h-56 flex-col items-start gap-3 p-6 opacity-75" aria-disabled="true">
          <Badge tone="neutral" className="self-end">
            Pròximament
          </Badge>
          <span className="flex h-12 w-12 shrink-0 items-center justify-center rounded-control bg-surface-sunken text-ink-muted" aria-hidden="true">
            <Landmark className="h-6 w-6" />
          </span>
          <span className="text-xl font-extrabold text-ink">Càmera del pavelló</span>
          <span className="leading-relaxed text-ink-soft">Només per a la pista central. S'activarà més endavant.</span>
          <Button variant="secondary" disabled className="mt-auto">
            Pròximament
          </Button>
        </Card>
      </div>
    </section>
  );
}
