import { useEffect, useRef, type ReactNode } from 'react';
import {
  playerIndex,
  type Match,
  type MatchEvent,
  type Side,
} from './analytics';
import { IconX } from './icons';

function emptyMatch(): Match {
  const team = (side: Side) => ({
    id: side,
    name: side === 'home' ? 'Local' : 'Visitante',
    short: side === 'home' ? 'LOC' : 'VIS',
    color: side === 'home' ? '#6535e0' : '#3f4a56',
    coach: '',
    roster: [],
  });
  return {
    id: 'match',
    date: new Date().toISOString().slice(0, 10),
    competition: '',
    venue: '',
    quarterSeconds: 600,
    quarters: 4,
    status: 'final',
    teams: { home: team('home'), away: team('away') },
    starters: { home: [], away: [] },
    finalScore: { home: 0, away: 0 },
    quarterScores: [],
  };
}

export let MATCH: Match = emptyMatch();
export let EVENTS: MatchEvent[] = [];
export let PLAYER_IDX = playerIndex(MATCH);

export function setMatchData(match: Match, events: MatchEvent[]) {
  MATCH = match;
  EVENTS = events;
  PLAYER_IDX = playerIndex(match);
}

export function teamName(side: Side): string {
  return MATCH.teams[side].name;
}
export function teamShort(side: Side): string {
  return MATCH.teams[side].short;
}
export function playerName(id: string | undefined | null): string {
  if (!id) return '';
  return PLAYER_IDX.get(id)?.name ?? id;
}
export function playerNumber(id: string | undefined | null): string {
  if (!id) return '';
  const p = PLAYER_IDX.get(id);
  return p ? `#${p.number}` : '';
}
export function signed(n: number): string {
  return n > 0 ? `+${n}` : `${n}`;
}
export function downloadBlob(filename: string, blob: Blob) {
  try {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1500);
    return true;
  } catch {
    return false;
  }
}

export function downloadBytes(filename: string, bytes: Uint8Array, mime = 'application/octet-stream') {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return downloadBlob(filename, new Blob([copy], { type: mime }));
}

export function downloadText(filename: string, text: string, mime = 'text/plain;charset=utf-8') {
  return downloadBlob(filename, new Blob([text], { type: mime }));
}

const FOCUSABLE =
  'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function Modal({
  title,
  onClose,
  children,
  wide,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    // Move focus into the dialog, trap Tab inside it and restore focus to
    // whatever opened it on close (#28).
    const previous = document.activeElement as HTMLElement | null;
    const node = dialogRef.current;
    const focusables = (): HTMLElement[] => {
      if (!node) return [];
      return Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
        (el) => el.offsetParent !== null || el === document.activeElement,
      );
    };
    const first = focusables()[0];
    (first ?? node)?.focus();

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        closeRef.current();
        return;
      }
      if (e.key !== 'Tab') return;
      const items = focusables();
      if (items.length === 0) {
        e.preventDefault();
        node?.focus();
        return;
      }
      const firstEl = items[0];
      const lastEl = items[items.length - 1];
      const active = document.activeElement as HTMLElement | null;
      const inside = Boolean(node && active && node.contains(active));
      if (e.shiftKey) {
        if (active === firstEl || !inside) {
          e.preventDefault();
          lastEl.focus();
        }
      } else if (active === lastEl || !inside) {
        e.preventDefault();
        firstEl.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      previous?.focus?.();
    };
  }, []);

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        style={wide ? { maxWidth: 880 } : undefined}
      >
        <div className="modal-head">
          <h2>{title}</h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={onClose} aria-label="Cerrar">
            <IconX />
          </button>
        </div>
        {children}
      </div>
    </div>
  );
}

export function Segmented<T extends string | number>({
  value,
  options,
  onChange,
  label,
  disabled,
}: {
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (v: T) => void;
  label?: string;
  disabled?: boolean;
}) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map((o) => (
        <button
          key={String(o.value)}
          type="button"
          aria-pressed={o.value === value}
          disabled={disabled}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function TeamDot({ side, size = 8 }: { side: Side; size?: number }) {
  return (
    <span
      className="team-dot"
      style={{ width: size, height: size, background: side === 'home' ? 'var(--home)' : 'var(--away)' }}
      aria-hidden="true"
    />
  );
}

export function Chip({
  children,
  tone = 'neutral',
}: {
  children: ReactNode;
  tone?: 'neutral' | 'made' | 'miss' | 'brand' | 'gold' | 'home' | 'away';
}) {
  return <span className={`chip chip-${tone}`}>{children}</span>;
}

export function Kpi({
  label,
  value,
  sub,
  accent,
}: {
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  accent?: boolean;
}) {
  return (
    <div className="kpi card">
      <div className="kpi-label">{label}</div>
      <div className={`kpi-value${accent ? ' accent' : ''}`}>{value}</div>
      {sub != null && <div className="kpi-sub">{sub}</div>}
    </div>
  );
}

export interface ExportItem {
  id: string;
  title: string;
  format: string;
  filename: string;
  mime: string;
  content: string;
  bytes?: Uint8Array;
  desc: string;
  meta: string;
}
