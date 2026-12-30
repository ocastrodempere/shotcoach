import { formatDuration, type ShotPlayer } from './session';
import type { GoalResult, SessionModeConfig, SessionModeType } from './sessionModes';

/** One finished session kept for personal records (localStorage). */
export interface SessionRecord {
  id: string;
  at: string;
  mode: SessionModeType;
  target?: number;
  attempts: number;
  makes: number;
  bestStreak: number;
  durationMs: number;
  points: number;
  distinctZonesMade: number;
  winner?: ShotPlayer;
  reached: boolean;
  /** Whether this record counts towards the mode best (libre never does). */
  counted: boolean;
  /** Mode-specific metric; direction tells whether lower or higher wins. */
  metric: number;
  direction: 'max' | 'min';
}

const STORAGE_KEY = 'shotcoach-records-v1';
const MAX_RECORDS = 100;

interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function defaultStorage(): StorageLike | null {
  try {
    return typeof window === 'undefined' ? null : window.localStorage;
  } catch {
    return null;
  }
}

const MODE_TYPES: ReadonlySet<string> = new Set<SessionModeType>([
  'libre',
  'intentos',
  'aciertos',
  'racha',
  'tiempo',
  'hastaFallar',
  'contrarreloj',
  'puntos',
  'zonas',
  'duelo',
]);

const NUMERIC_FIELDS = [
  'attempts',
  'makes',
  'bestStreak',
  'durationMs',
  'points',
  'distinctZonesMade',
  'metric',
] as const;

/**
 * Shape-check a persisted record. localStorage is user-editable and survives
 * across app versions, so a malformed entry must be dropped instead of
 * blowing up `bestForMode` on the start screen (#35).
 */
export function isSessionRecord(value: unknown): value is SessionRecord {
  if (!value || typeof value !== 'object') return false;
  const r = value as Record<string, unknown>;
  if (typeof r.id !== 'string' || r.id.length === 0) return false;
  if (typeof r.at !== 'string') return false;
  if (typeof r.mode !== 'string' || !MODE_TYPES.has(r.mode)) return false;
  if (r.direction !== 'max' && r.direction !== 'min') return false;
  if (typeof r.counted !== 'boolean' || typeof r.reached !== 'boolean') return false;
  if (r.winner != null && r.winner !== 'A' && r.winner !== 'B') return false;
  if (r.target != null && (typeof r.target !== 'number' || !Number.isFinite(r.target))) return false;
  for (const field of NUMERIC_FIELDS) {
    const n = r[field];
    if (typeof n !== 'number' || !Number.isFinite(n)) return false;
  }
  return true;
}

export function loadRecords(storage: StorageLike | null = defaultStorage()): SessionRecord[] {
  if (!storage) return [];
  try {
    const raw = storage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? parsed.filter(isSessionRecord) : [];
  } catch {
    return [];
  }
}

export function saveRecords(
  records: readonly SessionRecord[],
  storage: StorageLike | null = defaultStorage(),
): void {
  if (!storage) return;
  try {
    storage.setItem(STORAGE_KEY, JSON.stringify(records.slice(-MAX_RECORDS)));
  } catch {
    // Storage full/blocked: records are best-effort.
  }
}

function metricFor(
  config: SessionModeConfig,
  result: GoalResult,
): { metric: number; direction: 'max' | 'min'; counted: boolean } {
  const s = result.stats;
  switch (config.type) {
    case 'libre':
      return { metric: s.makes, direction: 'max', counted: false };
    case 'intentos':
      return { metric: s.makes, direction: 'max', counted: true };
    case 'aciertos':
    case 'contrarreloj':
      return {
        metric: s.completionMs ?? s.durationMs,
        direction: 'min',
        counted: result.reached,
      };
    case 'racha':
      return { metric: s.bestStreak, direction: 'max', counted: result.reached };
    case 'tiempo':
      return { metric: s.makes, direction: 'max', counted: true };
    case 'hastaFallar':
      return { metric: s.runBeforeFirstMiss, direction: 'max', counted: true };
    case 'puntos':
      return { metric: s.points, direction: 'max', counted: result.reached };
    case 'zonas':
      return { metric: s.distinctZonesMade, direction: 'max', counted: result.reached };
    case 'duelo':
      return {
        metric: s.winner ? s.playerMakes[s.winner] : Math.max(s.playerMakes.A, s.playerMakes.B),
        direction: 'max',
        counted: result.reached,
      };
    default:
      return { metric: s.makes, direction: 'max', counted: false };
  }
}

export function buildRecord(
  config: SessionModeConfig,
  reached: boolean,
  stats: GoalResult['stats'],
  atIso: string,
): SessionRecord {
  const result: GoalResult = {
    finished: reached,
    reached,
    progress: { current: 0, text: '' },
    stats,
  };
  const { metric, direction, counted } = metricFor(config, result);
  const id =
    typeof globalThis.crypto?.randomUUID === 'function'
      ? globalThis.crypto.randomUUID()
      : `${atIso}-${config.type}-${stats.attempts}-${stats.makes}`;
  return {
    id,
    at: atIso,
    mode: config.type,
    target: config.target,
    attempts: stats.attempts,
    makes: stats.makes,
    bestStreak: stats.bestStreak,
    durationMs: stats.durationMs,
    points: stats.points,
    distinctZonesMade: stats.distinctZonesMade,
    winner: stats.winner,
    reached,
    counted,
    metric,
    direction,
  };
}

export function bestForMode(
  records: readonly SessionRecord[],
  type: SessionModeType,
): SessionRecord | undefined {
  let best: SessionRecord | undefined;
  for (const r of records) {
    if (r.mode !== type || !r.counted) continue;
    if (
      !best ||
      (r.direction === 'max' ? r.metric > best.metric : r.metric < best.metric)
    ) {
      best = r;
    }
  }
  return best;
}

export function isRecord(
  candidate: SessionRecord,
  existing: readonly SessionRecord[],
): boolean {
  if (!candidate.counted) return false;
  const best = bestForMode(existing, candidate.mode);
  if (!best) return true;
  return candidate.direction === 'max'
    ? candidate.metric > best.metric
    : candidate.metric < best.metric;
}

/** Short human label for a record's headline metric (picker/summary). */
export function formatMetric(record: SessionRecord): string {
  switch (record.mode) {
    case 'contrarreloj':
    case 'aciertos':
      return `${formatDuration(record.metric)} per a ${record.target ?? '?'} encerts`;
    case 'racha':
      return `${record.metric} seguits`;
    case 'hastaFallar':
      return `${record.metric} seguits abans de fallar`;
    case 'puntos':
      return `${record.metric} punts`;
    case 'zonas':
      return `${record.metric} zones`;
    case 'duelo':
      return `${record.metric} encerts del guanyador`;
    case 'tiempo':
      return `${record.metric} encerts`;
    case 'intentos':
      return `${record.metric}/${record.attempts} encerts`;
    default:
      return `${record.makes} encerts`;
  }
}
