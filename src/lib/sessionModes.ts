import type { RimEllipse } from './cameraGuidance';
import { formatDuration, type ShotEvent, type ShotPlayer } from './session';
import { buildShotMap } from './shotMap';

export type SessionModeType =
  | 'libre'
  | 'intentos'
  | 'aciertos'
  | 'racha'
  | 'tiempo'
  | 'hastaFallar'
  | 'contrarreloj'
  | 'puntos'
  | 'zonas'
  | 'duelo';

export interface SessionModeConfig {
  type: SessionModeType;
  /** Objective amount (attempts, makes, streak, points, zones or duel wins). */
  target?: number;
  /** Timer mode length in ms. */
  durationMs?: number;
}

export interface SessionModeOption {
  type: SessionModeType;
  label: string;
  description: string;
  /** Parameter editor kind shown when the mode needs one. */
  paramKind: 'none' | 'target' | 'minutes';
  paramLabel?: string;
  defaultTarget?: number;
  min?: number;
  max?: number;
  step?: number;
}

export const SESSION_MODE_OPTIONS: SessionModeOption[] = [
  {
    type: 'libre',
    label: 'Lliure',
    description: 'Sense objectiu: grava i compta sense límit, com fins ara.',
    paramKind: 'none',
  },
  {
    type: 'intentos',
    label: 'Intentos fixes',
    description: 'La sessió acaba en arribar al nombre de tirs triat.',
    paramKind: 'target',
    paramLabel: 'Nombre de tirs',
    defaultTarget: 50,
    min: 5,
    max: 500,
    step: 5,
  },
  {
    type: 'aciertos',
    label: 'Objectiu d’encerts',
    description: 'La sessió acaba quan encertes el nombre de tirs triat.',
    paramKind: 'target',
    paramLabel: 'Encerts objectiu',
    defaultTarget: 25,
    min: 1,
    max: 500,
    step: 1,
  },
  {
    type: 'racha',
    label: 'Ratxa',
    description: 'Aconsegueix una ratxa d’encerts seguits; un tir fallat la reinicia.',
    paramKind: 'target',
    paramLabel: 'Ratxa objectiu',
    defaultTarget: 10,
    min: 2,
    max: 100,
    step: 1,
  },
  {
    type: 'tiempo',
    label: 'Per temps',
    description: 'La sessió acaba quan s’acaba el temps; compta el màxim possible.',
    paramKind: 'minutes',
    paramLabel: 'Minuts',
    defaultTarget: 5,
    min: 1,
    max: 60,
    step: 1,
  },
  {
    type: 'hastaFallar',
    label: 'Fins a fallar',
    description: 'La sessió acaba al primer tir fallat; compten els encerts previs.',
    paramKind: 'none',
  },
  {
    type: 'contrarreloj',
    label: 'Contrarellotge',
    description: 'Encerta el nombre de tirs triat en el menor temps possible.',
    paramKind: 'target',
    paramLabel: 'Encerts objectiu',
    defaultTarget: 10,
    min: 1,
    max: 200,
    step: 1,
  },
  {
    type: 'puntos',
    label: 'Objectiu de punts',
    description:
      'Arriba als punts triats: 2 per tir interior i 3 més enllà de la línia de 3 (estimació del mapa).',
    paramKind: 'target',
    paramLabel: 'Punts objectiu',
    defaultTarget: 100,
    min: 10,
    max: 1000,
    step: 10,
  },
  {
    type: 'zonas',
    label: 'Circuit de zones',
    description: 'Encera almenys en el nombre de zones diferents del mapa que tries.',
    paramKind: 'target',
    paramLabel: 'Zones diferents',
    defaultTarget: 5,
    min: 1,
    max: 11,
    step: 1,
  },
  {
    type: 'duelo',
    label: 'Duel A contra B',
    description: 'Per torns: guanya qui arriba primer al nombre d’encerts triat.',
    paramKind: 'target',
    paramLabel: 'Encerts per guanyar',
    defaultTarget: 10,
    min: 1,
    max: 100,
    step: 1,
  },
];

export function defaultModeConfig(type: SessionModeType): SessionModeConfig {
  const option = SESSION_MODE_OPTIONS.find((o) => o.type === type);
  if (option?.paramKind === 'minutes') {
    return { type, durationMs: (option.defaultTarget ?? 5) * 60_000 };
  }
  if (option?.paramKind === 'target') {
    return { type, target: option.defaultTarget };
  }
  return { type };
}

export interface GoalStats {
  attempts: number;
  makes: number;
  misses: number;
  bestStreak: number;
  currentStreak: number;
  runBeforeFirstMiss: number;
  points: number;
  distinctZonesMade: number;
  durationMs: number;
  /** Elapsed time of the make that reached a makes target, when reached. */
  completionMs?: number;
  playerMakes: Record<ShotPlayer, number>;
  winner?: ShotPlayer;
}

export interface GoalResult {
  finished: boolean;
  reached: boolean;
  progress: { current: number; target?: number; text: string };
  stats: GoalStats;
}

export interface GoalContext {
  nowMs: number;
  startedAtMs: number;
  zonesById?: ReadonlyMap<string, string>;
  pointsById?: ReadonlyMap<string, number>;
}

/**
 * Assign court zone and shot value (2 inside the arc, 3 beyond it) from the
 * rim-scale projection already used by the shot map. Manual shots (no release
 * point) default to 2 points and no zone. Distance is orientative until the
 * user calibrates a reference shot in the summary.
 */
export function zonesAndPointsForEvents(
  events: readonly ShotEvent[],
  rim: RimEllipse | null,
  frameAspect: number,
): { zonesById: Map<string, string>; pointsById: Map<string, number> } {
  const zonesById = new Map<string, string>();
  const pointsById = new Map<string, number>();
  const mapped = new Map(
    buildShotMap(events, rim, frameAspect, {
      referenceShotId: null,
      referenceDistanceM: 0,
    }).map((m) => [m.event.id, m]),
  );
  for (const event of events) {
    const m = mapped.get(event.id);
    if (m) {
      zonesById.set(event.id, m.zoneId);
      pointsById.set(event.id, event.outcome === 'made' ? (m.distanceM >= 6.75 ? 3 : 2) : 0);
    } else {
      pointsById.set(event.id, event.outcome === 'made' ? 2 : 0);
    }
  }
  return { zonesById, pointsById };
}

/** Evaluate a session mode against the current event list. Pure. */
export function evaluateGoal(
  config: SessionModeConfig,
  events: readonly ShotEvent[],
  ctx: GoalContext,
): GoalResult {
  const ordered = [...events].sort((a, b) => a.elapsedMs - b.elapsedMs);
  const makes = ordered.filter((e) => e.outcome === 'made').length;
  let bestStreak = 0;
  let currentStreak = 0;
  let runBeforeFirstMiss = 0;
  let seenMiss = false;
  const playerMakes: Record<ShotPlayer, number> = { A: 0, B: 0 };
  let winner: ShotPlayer | undefined;
  for (const e of ordered) {
    if (e.outcome === 'made') {
      currentStreak += 1;
      bestStreak = Math.max(bestStreak, currentStreak);
      if (!seenMiss) runBeforeFirstMiss += 1;
      if (e.player) {
        playerMakes[e.player] += 1;
        if (config.type === 'duelo' && !winner && (config.target ?? 0) > 0 && playerMakes[e.player] >= (config.target ?? 0)) {
          winner = e.player;
        }
      }
    } else {
      currentStreak = 0;
      seenMiss = true;
    }
  }
  const points = ordered.reduce(
    (sum, e) => sum + (ctx.pointsById?.get(e.id) ?? (e.outcome === 'made' ? 2 : 0)),
    0,
  );
  const zones = new Set<string>();
  for (const e of ordered) {
    if (e.outcome === 'made') {
      const z = ctx.zonesById?.get(e.id);
      if (z) zones.add(z);
    }
  }
  const durationMs = Math.max(
    0,
    ctx.nowMs - ctx.startedAtMs,
    ordered.length ? ordered[ordered.length - 1].elapsedMs : 0,
  );
  let completionMs: number | undefined;
  if ((config.type === 'aciertos' || config.type === 'contrarreloj') && config.target) {
    let count = 0;
    for (const e of ordered) {
      if (e.outcome === 'made') {
        count += 1;
        if (count >= config.target) {
          completionMs = e.elapsedMs;
          break;
        }
      }
    }
  }
  const stats: GoalStats = {
    attempts: ordered.length,
    makes,
    misses: ordered.length - makes,
    bestStreak,
    currentStreak,
    runBeforeFirstMiss,
    points,
    distinctZonesMade: zones.size,
    durationMs,
    completionMs,
    playerMakes,
    winner,
  };

  const target = config.target;
  switch (config.type) {
    case 'libre':
      return {
        finished: false,
        reached: false,
        progress: { current: ordered.length, text: `${ordered.length} tirs` },
        stats,
      };
    case 'intentos': {
      const t = target ?? 50;
      const done = ordered.length >= t;
      return {
        finished: done,
        reached: done,
        progress: { current: ordered.length, target: t, text: `${ordered.length}/${t} tirs` },
        stats,
      };
    }
    case 'aciertos':
    case 'contrarreloj': {
      const t = target ?? 25;
      const done = makes >= t;
      return {
        finished: done,
        reached: done,
        progress: { current: makes, target: t, text: `${makes}/${t} encerts` },
        stats,
      };
    }
    case 'racha': {
      const t = target ?? 10;
      const done = bestStreak >= t;
      return {
        finished: done,
        reached: done,
        progress: { current: currentStreak, target: t, text: `Ratxa ${currentStreak}/${t}` },
        stats,
      };
    }
    case 'tiempo': {
      const dur = config.durationMs ?? 5 * 60_000;
      const elapsed = Math.max(0, ctx.nowMs - ctx.startedAtMs);
      const remaining = Math.max(0, dur - elapsed);
      const done = elapsed >= dur;
      return {
        finished: done,
        reached: done,
        progress: {
          current: Math.floor(elapsed / 1000),
          target: Math.floor(dur / 1000),
          text: formatDuration(remaining),
        },
        stats,
      };
    }
    case 'hastaFallar': {
      const done = seenMiss;
      return {
        finished: done,
        reached: false,
        progress: { current: runBeforeFirstMiss, text: `${runBeforeFirstMiss} seguits` },
        stats,
      };
    }
    case 'puntos': {
      const t = target ?? 100;
      const done = points >= t;
      return {
        finished: done,
        reached: done,
        progress: { current: points, target: t, text: `${points}/${t} punts` },
        stats,
      };
    }
    case 'zonas': {
      const t = target ?? 5;
      const done = zones.size >= t;
      return {
        finished: done,
        reached: done,
        progress: { current: zones.size, target: t, text: `${zones.size}/${t} zones` },
        stats,
      };
    }
    case 'duelo': {
      const t = target ?? 10;
      const done = Boolean(winner);
      return {
        finished: done,
        reached: done,
        progress: {
          current: Math.max(playerMakes.A, playerMakes.B),
          target: t,
          text: `A ${playerMakes.A} · B ${playerMakes.B}`,
        },
        stats,
      };
    }
    default:
      return {
        finished: false,
        reached: false,
        progress: { current: ordered.length, text: `${ordered.length} tirs` },
        stats,
      };
  }
}
