// Match analytics shared by the demo UI and the verification script.
export type Side = 'home' | 'away';

export interface Player {
  id: string;
  number: number;
  name: string;
  position: string;
  starter: boolean;
  heightM: number;
}
export interface Team {
  id: string;
  name: string;
  short: string;
  color: string;
  coach: string;
  roster: Player[];
}
export interface Score {
  home: number;
  away: number;
}
export interface Parabola {
  releaseHeightM: number;
  apexHeightM: number;
  apexDistanceM: number;
  entryAngleDeg: number;
  releaseAngleDeg: number;
  flightTimeS: number;
  arcType: 'high' | 'normal' | 'flat';
  targetDistanceM: number;
  xfg: number;
}
export interface ShotFlags {
  fastBreak: boolean;
  secondChance: boolean;
  offTurnover: boolean;
  clutch: boolean;
}
export interface ShotEvent {
  id: string;
  type: 'shot';
  t: number;
  q: number;
  clock: number;
  team: Side;
  player: string;
  outcome: 'made' | 'miss';
  points: number;
  shotType: '2P' | '3P' | 'FT';
  zone: string;
  u: number;
  v: number;
  distanceM: number;
  playType: string;
  parabola: Parabola;
  flags: ShotFlags;
  shotClock: number;
  scoreAfter: Score;
  assistedBy?: string;
  blockedBy?: string;
  missType?: string;
  targetU?: number;
  targetV?: number;
  ft?: { index: number; total: number; fouledBy: string };
  andOne?: boolean;
  fouledBy?: string;
  tEnd?: number;
  courtX?: number;
  courtZ?: number;
  targetCourtX?: number;
  targetCourtZ?: number;
  releaseFrame?: number;
  endFrame?: number;
  confidence?: number;
}
export interface ReboundEvent {
  id: string;
  type: 'rebound';
  t: number;
  q: number;
  clock: number;
  team: Side;
  player: string;
  offDef: 'off' | 'def';
  afterShotId: string;
  scoreAfter: Score;
}
export interface TurnoverEvent {
  id: string;
  type: 'turnover';
  t: number;
  q: number;
  clock: number;
  team: Side;
  player: string;
  kind: string;
  stolenBy?: string;
  scoreAfter: Score;
}
export interface FoulEvent {
  id: string;
  type: 'foul';
  t: number;
  q: number;
  clock: number;
  team: Side;
  player: string;
  kind: 'personal' | 'shooting' | 'offensive' | 'technical';
  onPlayer?: string;
  scoreAfter: Score;
}
export interface TimeoutEvent {
  id: string;
  type: 'timeout';
  t: number;
  q: number;
  clock: number;
  team: Side;
  scoreAfter: Score;
}
export interface SubEvent {
  id: string;
  type: 'sub';
  t: number;
  q: number;
  clock: number;
  team: Side;
  playerOut: string;
  playerIn: string;
  scoreAfter: Score;
}
export interface PeriodEvent {
  id: string;
  type: 'period';
  t: number;
  q: number;
  clock: number;
  label: string;
  scoreAfter: Score;
}
export type ActionKind =
  | 'ataque'
  | 'defensa'
  | 'banda'
  | 'fondo'
  | 'bloqueo_directo'
  | 'bloqueo_indirecto'
  | 'corte'
  | 'pase'
  | 'rebote'
  | 'perdida';
export interface ActionEvent {
  id: string;
  type: 'action';
  kind: ActionKind;
  t: number;
  tEnd?: number;
  q: number;
  clock: number;
  team: Side;
  player: string;
  detail: string;
  outcome?: string;
  confidence?: number;
  courtX?: number;
  courtZ?: number;
  scoreAfter: Score;
}
export type MatchEvent =
  | ShotEvent
  | ReboundEvent
  | TurnoverEvent
  | FoulEvent
  | TimeoutEvent
  | SubEvent
  | PeriodEvent
  | ActionEvent;

export interface Match {
  id: string;
  date: string;
  competition: string;
  venue: string;
  quarterSeconds: number;
  quarters: number;
  status: string;
  teams: { home: Team; away: Team };
  starters: { home: string[]; away: string[] };
  finalScore: Score;
  quarterScores: Array<{ q: number; home: number; away: number }>;
}

export const ZONE_ORDER = [
  'paint_center',
  'wing_l_top',
  'wing_r_top',
  'wing_l_mid',
  'wing_r_mid',
  'mid_center',
  'corner_l',
  'corner_r',
  'three_l',
  'three_c',
  'three_r',
  'ft',
] as const;

export const ZONE_LABELS: Record<string, string> = {
  paint_center: 'Zona (pintura)',
  wing_l_top: 'T2 esquina izq.',
  wing_r_top: 'T2 esquina der.',
  wing_l_mid: 'T2 45° izq.',
  wing_r_mid: 'T2 45° der.',
  mid_center: 'T2 central',
  corner_l: 'Triple esquina izq.',
  corner_r: 'Triple esquina der.',
  three_l: 'Triple 45° izq.',
  three_c: 'Triple central',
  three_r: 'Triple 45° der.',
  ft: 'Tiro libre',
};

export const ZONE_SHORT: Record<string, string> = {
  paint_center: 'Pintura',
  wing_l_top: 'T2 esq. corta',
  wing_r_top: 'T2 der. corta',
  wing_l_mid: 'T2 45° izq.',
  wing_r_mid: 'T2 45° der.',
  mid_center: 'T2 central',
  corner_l: 'Esquina izq.',
  corner_r: 'Esquina der.',
  three_l: 'Triple 45° izq.',
  three_c: 'Triple central',
  three_r: 'Triple 45° der.',
  ft: 'Tiro libre',
};

export const MISS_LABELS: Record<string, string> = {
  short: 'Corto (aro delantero)',
  long: 'Largo (aro trasero)',
  left: 'Desviado izquierda',
  right: 'Desviado derecha',
  airball: 'Aire',
  blocked: 'Tapón',
};

export const PLAY_TYPE_ORDER = [
  'Transición',
  'Pick & roll',
  'Spot up',
  'Poste',
  '1×1',
  'Corte',
  'Bloqueo indirecto',
  'Segunda oportunidad',
  'Tiro libre',
];

export const TURNOVER_LABELS: Record<string, string> = {
  bad_pass: 'Pase perdido',
  lost_ball: 'Balón perdido',
  travel: 'Pasos',
  off_foul: 'Falta ofensiva',
  shot_clock: 'Reloj de posesión',
};

export const ACTION_KIND_LABELS: Record<string, string> = {
  ataque: 'Ataque',
  defensa: 'Defensa',
  banda: 'Saque de banda',
  fondo: 'Saque de fondo',
  bloqueo_directo: 'Bloqueo directo',
  bloqueo_indirecto: 'Bloqueo indirecto',
  corte: 'Corte',
  pase: 'Pase',
  rebote: 'Rebote',
  perdida: 'Pérdida',
};

export const ACTION_KIND_ORDER = [
  'ataque',
  'defensa',
  'bloqueo_directo',
  'bloqueo_indirecto',
  'banda',
  'fondo',
  'corte',
  'pase',
  'rebote',
  'perdida',
] as const;

export function isAction(ev: MatchEvent): ev is ActionEvent {
  return ev.type === 'action';
}

export const FOUL_LABELS: Record<string, string> = {
  personal: 'Falta personal',
  shooting: 'Falta en tiro',
  offensive: 'Falta ofensiva',
  technical: 'Falta técnica',
};

export function otherSide(side: Side): Side {
  return side === 'home' ? 'away' : 'home';
}

export function formatClock(clockSec: number): string {
  const s = Math.max(0, Math.floor(clockSec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

export function formatMatchTime(t: number, quarterSeconds = 600): string {
  const q = Math.min(4, Math.floor(t / quarterSeconds) + 1);
  const clock = quarterSeconds - (t - (q - 1) * quarterSeconds);
  return `Q${q} ${formatClock(clock)}`;
}

export function formatMinutes(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

export function pct(made: number, attempted: number): number | null {
  return attempted === 0 ? null : (made / attempted) * 100;
}

export function fmtPct(value: number | null, decimals = 1): string {
  if (value == null) return '—';
  return `${value.toFixed(decimals)}%`;
}

export function playerIndex(match: Match): Map<string, Player & { team: Side }> {
  const map = new Map<string, Player & { team: Side }>();
  for (const side of ['home', 'away'] as Side[]) {
    for (const p of match.teams[side].roster) map.set(p.id, { ...p, team: side });
  }
  return map;
}

export function isShot(ev: MatchEvent): ev is ShotEvent {
  return ev.type === 'shot';
}

// ── Runs (parciales) ────────────────────────────────────────────────────────
export interface Run {
  id: string;
  team: Side;
  points: number;
  startT: number;
  endT: number;
  q: number;
  startClock: number;
  endClock: number;
  startScore: Score;
  endScore: Score;
  shots: ShotEvent[];
  scorers: Array<{ playerId: string; points: number }>;
}

export function computeRuns(events: readonly MatchEvent[]): Run[] {
  const runs: Run[] = [];
  let cur: Run | null = null;
  for (const ev of events) {
    if (ev.type !== 'shot' || ev.outcome !== 'made') continue;
    if (!cur || cur.team !== ev.team) {
      const prevScore = cur ? cur.endScore : { home: 0, away: 0 };
      // score before this shot
      const before = { ...ev.scoreAfter };
      before[ev.team] -= ev.points;
      cur = {
        id: `run-${runs.length + 1}`,
        team: ev.team,
        points: 0,
        startT: ev.t,
        endT: ev.t,
        q: ev.q,
        startClock: ev.clock,
        endClock: ev.clock,
        startScore: before,
        endScore: { ...ev.scoreAfter },
        shots: [],
        scorers: [],
      };
      void prevScore;
      runs.push(cur);
    }
    cur.points += ev.points;
    cur.endT = ev.t;
    cur.endClock = ev.clock;
    cur.endScore = { ...ev.scoreAfter };
    cur.shots.push(ev);
    const sc = cur.scorers.find((s) => s.playerId === ev.player);
    if (sc) sc.points += ev.points;
    else cur.scorers.push({ playerId: ev.player, points: ev.points });
  }
  return runs;
}

// ── Streaks ─────────────────────────────────────────────────────────────────
export interface TeamMakeStreak {
  count: number;
  startT: number;
  endT: number;
  q: number;
  players: string[];
  shots: ShotEvent[];
}
export interface PlayerMakeStreak {
  playerId: string;
  team: Side;
  count: number;
  startT: number;
  endT: number;
  q: number;
}
export interface Drought {
  team: Side;
  startT: number;
  endT: number;
  durationS: number;
  q: number;
}
export interface LeadChange {
  t: number;
  q: number;
  clock: number;
  to: Side;
  score: Score;
}
export interface ClutchStats {
  fga: number;
  fgm: number;
  threePa: number;
  threePm: number;
  fta: number;
  ftm: number;
  points: number;
  pct: number | null;
}

export interface StreakSummary {
  runs: Run[];
  bigRuns: Run[];
  maxRun: Run | null;
  teamMakeStreaks: Record<Side, TeamMakeStreak | null>;
  playerMakeStreaks: PlayerMakeStreak[];
  droughts: Drought[];
  leadChanges: LeadChange[];
  ties: number;
  biggestLead: Record<Side, { lead: number; t: number; q: number; score: Score }>;
  clutch: Record<Side, ClutchStats>;
  currentTeamStreak: Record<Side, { count: number; points: number }>;
}

export function computeStreaks(events: readonly MatchEvent[], match: Match): StreakSummary {
  const runs = computeRuns(events);
  const bigRuns = runs.filter((r) => r.points >= 6).sort((a, b) => b.points - a.points || a.startT - b.startT);
  const maxRun = runs.reduce<Run | null>((best, r) => (!best || r.points > best.points ? r : best), null);

  const teamMakeStreaks: Record<Side, TeamMakeStreak | null> = { home: null, away: null };
  const curTeam: Record<Side, TeamMakeStreak | null> = { home: null, away: null };
  const playerBest = new Map<string, PlayerMakeStreak>();
  const playerCur = new Map<string, PlayerMakeStreak>();

  for (const ev of events) {
    if (ev.type !== 'shot') continue;
    if (ev.outcome === 'made') {
      const ct = curTeam[ev.team];
      if (ct) {
        ct.count += 1;
        ct.endT = ev.t;
        ct.shots.push(ev);
        if (!ct.players.includes(ev.player)) ct.players.push(ev.player);
      } else {
        curTeam[ev.team] = { count: 1, startT: ev.t, endT: ev.t, q: ev.q, players: [ev.player], shots: [ev] };
      }
      const best = teamMakeStreaks[ev.team];
      if (!best || curTeam[ev.team]!.count > best.count) teamMakeStreaks[ev.team] = { ...curTeam[ev.team]!, players: [...curTeam[ev.team]!.players], shots: [...curTeam[ev.team]!.shots] };

      const pc = playerCur.get(ev.player);
      if (pc) {
        pc.count += 1;
        pc.endT = ev.t;
      } else {
        playerCur.set(ev.player, { playerId: ev.player, team: ev.team, count: 1, startT: ev.t, endT: ev.t, q: ev.q });
      }
      const pb = playerBest.get(ev.player);
      const now = playerCur.get(ev.player)!;
      if (!pb || now.count > pb.count) playerBest.set(ev.player, { ...now });
    } else {
      curTeam[ev.team] = null;
      playerCur.delete(ev.player);
    }
  }
  const playerMakeStreaks = [...playerBest.values()].sort((a, b) => b.count - a.count || a.startT - b.startT);

  // Droughts: time each team spends without scoring (one entry per drought)
  const droughts: Drought[] = [];
  const lastScoreT: Record<Side, number> = { home: 0, away: 0 };
  const hasScored: Record<Side, boolean> = { home: false, away: false };
  const totalT = match.quarters * match.quarterSeconds;
  for (const ev of events) {
    if (ev.type !== 'shot' || ev.outcome !== 'made') continue;
    if (hasScored[ev.team]) {
      const dur = ev.t - lastScoreT[ev.team];
      if (dur >= 180) droughts.push({ team: ev.team, startT: lastScoreT[ev.team], endT: ev.t, durationS: Math.round(dur), q: ev.q });
    }
    lastScoreT[ev.team] = ev.t;
    hasScored[ev.team] = true;
  }
  for (const side of ['home', 'away'] as Side[]) {
    if (hasScored[side]) {
      const dur = totalT - lastScoreT[side];
      if (dur >= 180) droughts.push({ team: side, startT: lastScoreT[side], endT: totalT, durationS: Math.round(dur), q: match.quarters });
    }
  }
  droughts.sort((a, b) => b.durationS - a.durationS);

  // Lead changes, ties, biggest lead
  const leadChanges: LeadChange[] = [];
  let ties = 0;
  let prevLeader = 0;
  let prevDiff = 0;
  const biggestLead: Record<Side, { lead: number; t: number; q: number; score: Score }> = {
    home: { lead: 0, t: 0, q: 1, score: { home: 0, away: 0 } },
    away: { lead: 0, t: 0, q: 1, score: { home: 0, away: 0 } },
  };
  for (const ev of events) {
    if (ev.type !== 'shot' || ev.outcome !== 'made') continue;
    const diff = ev.scoreAfter.home - ev.scoreAfter.away;
    const leader = Math.sign(diff);
    if (diff === 0 && prevDiff !== 0) ties += 1;
    if (leader !== 0 && prevLeader !== 0 && leader !== prevLeader) {
      leadChanges.push({ t: ev.t, q: ev.q, clock: ev.clock, to: leader > 0 ? 'home' : 'away', score: { ...ev.scoreAfter } });
    }
    if (leader !== 0) prevLeader = leader;
    prevDiff = diff;
    if (diff > biggestLead.home.lead) biggestLead.home = { lead: diff, t: ev.t, q: ev.q, score: { ...ev.scoreAfter } };
    if (-diff > biggestLead.away.lead) biggestLead.away = { lead: -diff, t: ev.t, q: ev.q, score: { ...ev.scoreAfter } };
  }

  // Clutch (Q4, last 5:00, margin <= 5)
  const clutch: Record<Side, ClutchStats> = {
    home: { fga: 0, fgm: 0, threePa: 0, threePm: 0, fta: 0, ftm: 0, points: 0, pct: null },
    away: { fga: 0, fgm: 0, threePa: 0, threePm: 0, fta: 0, ftm: 0, points: 0, pct: null },
  };
  for (const ev of events) {
    if (ev.type !== 'shot' || !ev.flags.clutch) continue;
    const c = clutch[ev.team];
    if (ev.shotType === 'FT') {
      c.fta += 1;
      if (ev.outcome === 'made') { c.ftm += 1; c.points += 1; }
    } else {
      c.fga += 1;
      if (ev.shotType === '3P') c.threePa += 1;
      if (ev.outcome === 'made') {
        c.fgm += 1;
        c.points += ev.points;
        if (ev.shotType === '3P') c.threePm += 1;
      }
    }
  }
  for (const side of ['home', 'away'] as Side[]) clutch[side].pct = pct(clutch[side].fgm, clutch[side].fga);

  // Current streak at the end of the match (for live panel)
  const currentTeamStreak: Record<Side, { count: number; points: number }> = { home: { count: 0, points: 0 }, away: { count: 0, points: 0 } };
  const lastRun = runs[runs.length - 1];
  if (lastRun) currentTeamStreak[lastRun.team] = { count: lastRun.shots.length, points: lastRun.points };

  return {
    runs,
    bigRuns,
    maxRun,
    teamMakeStreaks,
    playerMakeStreaks,
    droughts,
    leadChanges,
    ties,
    biggestLead,
    clutch,
    currentTeamStreak,
  };
}

// ── Team stats ──────────────────────────────────────────────────────────────
export interface ShootingLine {
  m: number;
  a: number;
  pct: number | null;
}
export interface TeamStats {
  side: Side;
  points: number;
  fg: ShootingLine;
  two: ShootingLine;
  three: ShootingLine;
  ft: ShootingLine;
  efgPct: number | null;
  tsPct: number | null;
  possessions: number;
  pace: number;
  ortg: number | null;
  drtg: number | null;
  ppp: number | null;
  rebounds: { off: number; def: number; total: number };
  assists: number;
  steals: number;
  blocks: number;
  turnovers: number;
  fouls: number;
  pointsPaint: number;
  pointsFastBreak: number;
  pointsSecondChance: number;
  pointsOffTurnover: number;
  pointsFromFt: number;
  xfg: number | null;
  expectedPoints: number;
  pointsAboveExpected: number;
  shotCount: number;
  clutchPoints: number;
}

export function computeTeamStats(events: readonly MatchEvent[], side: Side): TeamStats {
  const fg = { m: 0, a: 0 };
  const two = { m: 0, a: 0 };
  const three = { m: 0, a: 0 };
  const ft = { m: 0, a: 0 };
  let points = 0;
  let reboundsOff = 0;
  let reboundsDef = 0;
  let assists = 0;
  let steals = 0;
  let blocks = 0;
  let turnovers = 0;
  let fouls = 0;
  let pointsPaint = 0;
  let pointsFastBreak = 0;
  let pointsSecondChance = 0;
  let pointsOffTurnover = 0;
  let pointsFromFt = 0;
  let xfgSum = 0;
  let expectedPoints = 0;
  let shotCount = 0;
  let clutchPoints = 0;

  for (const ev of events) {
    if (ev.type === 'shot') {
      if (ev.team === side) {
        shotCount += 1;
        xfgSum += ev.parabola.xfg;
        expectedPoints += ev.parabola.xfg * ev.points;
        if (ev.shotType === 'FT') {
          ft.a += 1;
          if (ev.outcome === 'made') { ft.m += 1; points += 1; pointsFromFt += 1; }
        } else {
          fg.a += 1;
          if (ev.shotType === '3P') { three.a += 1; if (ev.outcome === 'made') three.m += 1; }
          else { two.a += 1; if (ev.outcome === 'made') two.m += 1; }
          if (ev.outcome === 'made') {
            fg.m += 1;
            points += ev.points;
            if (ev.zone === 'paint_center') pointsPaint += ev.points;
            if (ev.flags.fastBreak) pointsFastBreak += ev.points;
            if (ev.flags.secondChance) pointsSecondChance += ev.points;
            if (ev.flags.offTurnover) pointsOffTurnover += ev.points;
          }
        }
        if (ev.outcome === 'made' && ev.flags.clutch) clutchPoints += ev.points;
        if (ev.assistedBy) assists += 1;
      } else if (ev.blockedBy) {
        blocks += 1;
      }
    } else if (ev.type === 'rebound' && ev.team === side) {
      if (ev.offDef === 'off') reboundsOff += 1;
      else reboundsDef += 1;
    } else if (ev.type === 'turnover') {
      if (ev.team === side) turnovers += 1;
      else if (ev.stolenBy) steals += 1;
    } else if (ev.type === 'foul' && ev.team === side) {
      fouls += 1;
    }
  }
  const fga = fg.a;
  const fta = ft.a;
  const possessions = Math.max(1, fga + 0.44 * fta + turnovers - reboundsOff);
  const efgPct = fga ? ((fg.m + 0.5 * three.m) / fga) * 100 : null;
  const tsPct = fga + 0.44 * fta > 0 ? (points / (2 * (fga + 0.44 * fta))) * 100 : null;
  return {
    side,
    points,
    fg: { ...fg, pct: pct(fg.m, fg.a) },
    two: { ...two, pct: pct(two.m, two.a) },
    three: { ...three, pct: pct(three.m, three.a) },
    ft: { ...ft, pct: pct(ft.m, ft.a) },
    efgPct,
    tsPct,
    possessions: Math.round(possessions * 10) / 10,
    pace: Math.round(possessions * 10) / 10,
    ortg: (points / possessions) * 100,
    drtg: null,
    ppp: points / possessions,
    rebounds: { off: reboundsOff, def: reboundsDef, total: reboundsOff + reboundsDef },
    assists,
    steals,
    blocks,
    turnovers,
    fouls,
    pointsPaint,
    pointsFastBreak,
    pointsSecondChance,
    pointsOffTurnover,
    pointsFromFt,
    xfg: fga ? (xfgSum / shotCount) * 100 : null,
    expectedPoints,
    pointsAboveExpected: points - expectedPoints,
    shotCount,
    clutchPoints,
  };
}

export function computeBothTeamStats(events: readonly MatchEvent[]): Record<Side, TeamStats> {
  const home = computeTeamStats(events, 'home');
  const away = computeTeamStats(events, 'away');
  home.drtg = away.ortg;
  away.drtg = home.ortg;
  return { home, away };
}

// ── Player stats ────────────────────────────────────────────────────────────
export interface PlayerStats {
  playerId: string;
  team: Side;
  name: string;
  number: number;
  position: string;
  starter: boolean;
  seconds: number;
  points: number;
  fg: ShootingLine;
  two: ShootingLine;
  three: ShootingLine;
  ft: ShootingLine;
  efgPct: number | null;
  rebounds: { off: number; def: number; total: number };
  assists: number;
  steals: number;
  blocks: number;
  turnovers: number;
  fouls: number;
  plusMinus: number;
  bestStreak: number;
  shotCount: number;
  xfg: number | null;
  pointsAboveExpected: number;
  clutchPoints: number;
}

export function computePlayerStats(events: readonly MatchEvent[], match: Match): PlayerStats[] {
  const idx = playerIndex(match);
  const stats = new Map<string, PlayerStats>();
  for (const [id, p] of idx) {
    stats.set(id, {
      playerId: id,
      team: p.team,
      name: p.name,
      number: p.number,
      position: p.position,
      starter: p.starter,
      seconds: 0,
      points: 0,
      fg: { m: 0, a: 0, pct: null },
      two: { m: 0, a: 0, pct: null },
      three: { m: 0, a: 0, pct: null },
      ft: { m: 0, a: 0, pct: null },
      efgPct: null,
      rebounds: { off: 0, def: 0, total: 0 },
      assists: 0,
      steals: 0,
      blocks: 0,
      turnovers: 0,
      fouls: 0,
      plusMinus: 0,
      bestStreak: 0,
      shotCount: 0,
      xfg: null,
      pointsAboveExpected: 0,
      clutchPoints: 0,
    });
  }
  const onCourt: Record<Side, Set<string>> = {
    home: new Set(match.starters.home),
    away: new Set(match.starters.away),
  };
  const lastT: Record<Side, number> = { home: 0, away: 0 };
  const addTime = (side: Side, t: number) => {
    const dt = Math.max(0, t - lastT[side]);
    for (const id of onCourt[side]) { const st = stats.get(id); if (st) st.seconds += dt; }
    lastT[side] = t;
  };
  const curStreak = new Map<string, number>();
  const totalT = match.quarters * match.quarterSeconds;

  for (const ev of events) {
    if (ev.type === 'period') {
      if (ev.label.startsWith('Final')) {
        addTime('home', ev.t);
        addTime('away', ev.t);
      } else if (ev.label.startsWith('Inicio')) {
        lastT.home = ev.t;
        lastT.away = ev.t;
      }
    } else if (ev.type === 'sub') {
      addTime(ev.team, ev.t);
      onCourt[ev.team].delete(ev.playerOut);
      onCourt[ev.team].add(ev.playerIn);
    } else if (ev.type === 'shot') {
      const s = stats.get(ev.player);
      if (!s) continue;
      s.shotCount += 1;
      s.xfg = (s.xfg ?? 0) + ev.parabola.xfg;
      s.pointsAboveExpected -= ev.parabola.xfg * ev.points;
      if (ev.shotType === 'FT') {
        s.ft.a += 1;
        if (ev.outcome === 'made') { s.ft.m += 1; s.points += 1; s.pointsAboveExpected += 1; }
      } else {
        s.fg.a += 1;
        if (ev.shotType === '3P') { s.three.a += 1; if (ev.outcome === 'made') s.three.m += 1; }
        else { s.two.a += 1; if (ev.outcome === 'made') s.two.m += 1; }
        if (ev.outcome === 'made') { s.fg.m += 1; s.points += ev.points; s.pointsAboveExpected += ev.points; }
      }
      if (ev.outcome === 'made') {
        if (ev.flags.clutch) s.clutchPoints += ev.points;
        const cs = (curStreak.get(ev.player) ?? 0) + 1;
        curStreak.set(ev.player, cs);
        if (cs > s.bestStreak) s.bestStreak = cs;
        for (const id of onCourt[ev.team]) { const st = stats.get(id); if (st) st.plusMinus += ev.points; }
        for (const id of onCourt[otherSide(ev.team)]) { const st = stats.get(id); if (st) st.plusMinus -= ev.points; }
      } else {
        curStreak.set(ev.player, 0);
      }
      if (ev.assistedBy) { const st = stats.get(ev.assistedBy); if (st) st.assists += 1; }
      if (ev.blockedBy) { const st = stats.get(ev.blockedBy); if (st) st.blocks += 1; }
    } else if (ev.type === 'rebound') {
      const s = stats.get(ev.player);
      if (!s) continue;
      s.rebounds.total += 1;
      if (ev.offDef === 'off') s.rebounds.off += 1;
      else s.rebounds.def += 1;
    } else if (ev.type === 'turnover') {
      const st = stats.get(ev.player);
      if (st) st.turnovers += 1;
      if (ev.stolenBy) { const sb = stats.get(ev.stolenBy); if (sb) sb.steals += 1; }
    } else if (ev.type === 'foul') {
      const st = stats.get(ev.player);
      if (st) st.fouls += 1;
    }
  }
  addTime('home', totalT);
  addTime('away', totalT);

  const out: PlayerStats[] = [];
  for (const s of stats.values()) {
    s.fg.pct = pct(s.fg.m, s.fg.a);
    s.two.pct = pct(s.two.m, s.two.a);
    s.three.pct = pct(s.three.m, s.three.a);
    s.ft.pct = pct(s.ft.m, s.ft.a);
    s.efgPct = s.fg.a ? ((s.fg.m + 0.5 * s.three.m) / s.fg.a) * 100 : null;
    s.xfg = s.shotCount ? (s.xfg! / s.shotCount) * 100 : null;
    out.push(s);
  }
  return out;
}

// ── Zones, quarters, play types, shot profile ───────────────────────────────
export interface ZoneStat {
  zone: string;
  label: string;
  made: number;
  attempted: number;
  pct: number | null;
  points: number;
  xfg: number | null;
  expectedPoints: number;
  aboveExpected: number;
}

export function computeZoneStats(shots: readonly ShotEvent[]): ZoneStat[] {
  const map = new Map<string, ZoneStat>();
  for (const zone of ZONE_ORDER) {
    map.set(zone, { zone, label: ZONE_LABELS[zone], made: 0, attempted: 0, pct: null, points: 0, xfg: null, expectedPoints: 0, aboveExpected: 0 });
  }
  const xfgSum = new Map<string, number>();
  for (const s of shots) {
    const z = map.get(s.zone);
    if (!z) continue;
    z.attempted += 1;
    z.expectedPoints += s.parabola.xfg * s.points;
    xfgSum.set(s.zone, (xfgSum.get(s.zone) ?? 0) + s.parabola.xfg);
    if (s.outcome === 'made') { z.made += 1; z.points += s.points; }
  }
  for (const z of map.values()) {
    z.pct = pct(z.made, z.attempted);
    z.xfg = z.attempted ? ((xfgSum.get(z.zone) ?? 0) / z.attempted) * 100 : null;
    z.aboveExpected = z.points - z.expectedPoints;
  }
  return ZONE_ORDER.map((zone) => map.get(zone)!);
}

export interface QuarterTeamStats {
  points: number;
  fg: ShootingLine;
  three: ShootingLine;
  ft: ShootingLine;
  rebounds: number;
  assists: number;
  turnovers: number;
  fouls: number;
}
export interface QuarterStats {
  q: number;
  home: QuarterTeamStats;
  away: QuarterTeamStats;
}

export function computeQuarterStats(events: readonly MatchEvent[], quarters: number): QuarterStats[] {
  const out: QuarterStats[] = [];
  for (let q = 1; q <= quarters; q++) {
    const mk = (): QuarterTeamStats => ({ points: 0, fg: { m: 0, a: 0, pct: null }, three: { m: 0, a: 0, pct: null }, ft: { m: 0, a: 0, pct: null }, rebounds: 0, assists: 0, turnovers: 0, fouls: 0 });
    const row: QuarterStats = { q, home: mk(), away: mk() };
    for (const ev of events) {
      if (ev.q !== q) continue;
      if (ev.type === 'shot') {
        const t = row[ev.team];
        if (ev.shotType === 'FT') {
          t.ft.a += 1;
          if (ev.outcome === 'made') { t.ft.m += 1; t.points += 1; }
        } else {
          t.fg.a += 1;
          if (ev.shotType === '3P') { t.three.a += 1; if (ev.outcome === 'made') t.three.m += 1; }
          if (ev.outcome === 'made') { t.fg.m += 1; t.points += ev.points; }
          if (ev.assistedBy) t.assists += 1;
        }
      } else if (ev.type === 'rebound') row[ev.team].rebounds += 1;
      else if (ev.type === 'turnover') row[ev.team].turnovers += 1;
      else if (ev.type === 'foul') row[ev.team].fouls += 1;
    }
    for (const side of ['home', 'away'] as Side[]) {
      const t = row[side];
      t.fg.pct = pct(t.fg.m, t.fg.a);
      t.three.pct = pct(t.three.m, t.three.a);
      t.ft.pct = pct(t.ft.m, t.ft.a);
    }
    out.push(row);
  }
  return out;
}

export interface PlayTypeStat {
  playType: string;
  attempts: number;
  made: number;
  pct: number | null;
  points: number;
  ppp: number | null;
  frequency: number;
}

export function computePlayTypeStats(shots: readonly ShotEvent[]): PlayTypeStat[] {
  const fga = shots.filter((s) => s.shotType !== 'FT');
  const map = new Map<string, PlayTypeStat>();
  for (const pt of PLAY_TYPE_ORDER) map.set(pt, { playType: pt, attempts: 0, made: 0, pct: null, points: 0, ppp: null, frequency: 0 });
  for (const s of fga) {
    const row = map.get(s.playType) ?? { playType: s.playType, attempts: 0, made: 0, pct: null, points: 0, ppp: null, frequency: 0 };
    row.attempts += 1;
    if (s.outcome === 'made') { row.made += 1; row.points += s.points; }
    map.set(s.playType, row);
  }
  const total = fga.length || 1;
  return [...map.values()]
    .filter((r) => r.attempts > 0)
    .map((r) => ({ ...r, pct: pct(r.made, r.attempts), ppp: r.attempts ? r.points / r.attempts : null, frequency: (r.attempts / total) * 100 }))
    .sort((a, b) => b.attempts - a.attempts);
}

export interface ProfileRow {
  id: string;
  label: string;
  attempts: number;
  made: number;
  pct: number | null;
  points: number;
  xfg: number | null;
  aboveExpected: number;
}

export function computeShotProfile(shots: readonly ShotEvent[]): ProfileRow[] {
  const buckets: Array<{ id: string; label: string; test: (s: ShotEvent) => boolean }> = [
    { id: 'paint', label: 'Pintura', test: (s) => s.shotType === '2P' && s.zone === 'paint_center' },
    { id: 'mid', label: 'T2 exterior', test: (s) => s.shotType === '2P' && s.zone !== 'paint_center' },
    { id: 'corner3', label: 'Triple esquina', test: (s) => s.shotType === '3P' && (s.zone === 'corner_l' || s.zone === 'corner_r') },
    { id: 'above3', label: 'Triple frontal/45°', test: (s) => s.shotType === '3P' && s.zone !== 'corner_l' && s.zone !== 'corner_r' },
    { id: 'ft', label: 'Tiros libres', test: (s) => s.shotType === 'FT' },
  ];
  return buckets.map((b) => {
    const list = shots.filter(b.test);
    const made = list.filter((s) => s.outcome === 'made');
    const points = made.reduce((a, s) => a + s.points, 0);
    const expected = list.reduce((a, s) => a + s.parabola.xfg * s.points, 0);
    const xfg = list.length ? (list.reduce((a, s) => a + s.parabola.xfg, 0) / list.length) * 100 : null;
    return {
      id: b.id,
      label: b.label,
      attempts: list.length,
      made: made.length,
      pct: pct(made.length, list.length),
      points,
      xfg,
      aboveExpected: points - expected,
    };
  });
}

// ── Momentum / score timeline ───────────────────────────────────────────────
export interface MomentumPoint {
  t: number;
  q: number;
  clock: number;
  home: number;
  away: number;
  diff: number;
  eventId: string;
  team: Side;
  points: number;
}

export function computeMomentum(events: readonly MatchEvent[]): MomentumPoint[] {
  const out: MomentumPoint[] = [{ t: 0, q: 1, clock: 600, home: 0, away: 0, diff: 0, eventId: 'start', team: 'home', points: 0 }];
  for (const ev of events) {
    if (ev.type !== 'shot' || ev.outcome !== 'made') continue;
    out.push({
      t: ev.t,
      q: ev.q,
      clock: ev.clock,
      home: ev.scoreAfter.home,
      away: ev.scoreAfter.away,
      diff: ev.scoreAfter.home - ev.scoreAfter.away,
      eventId: ev.id,
      team: ev.team,
      points: ev.points,
    });
  }
  return out;
}

// ── Parabola sampling (side elevation, metres) ──────────────────────────────
export function parabolaCoefficients(shot: ShotEvent): { a: number; b: number; c: number; d: number } {
  const p = shot.parabola;
  const d = p.targetDistanceM;
  const h0 = p.releaseHeightM;
  const tan = Math.tan((p.entryAngleDeg * Math.PI) / 180);
  const a = (h0 - 3.05 - d * tan) / (d * d);
  const b = -tan - 2 * a * d;
  return { a, b, c: h0, d };
}

export function sampleParabola(shot: ShotEvent, n = 32): Array<[number, number]> {
  const { a, b, c, d } = parabolaCoefficients(shot);
  const pts: Array<[number, number]> = [];
  for (let i = 0; i <= n; i++) {
    const x = (i / n) * d;
    pts.push([x, c + b * x + a * x * x]);
  }
  return pts;
}

// ── Full export ─────────────────────────────────────────────────────────────
export function buildFullExport(match: Match, events: readonly MatchEvent[]) {
  const shots = events.filter(isShot);
  const streaks = computeStreaks(events, match);
  const teamStats = computeBothTeamStats(events);
  const playerStats = computePlayerStats(events, match);
  const zones = computeZoneStats(shots);
  const quarters = computeQuarterStats(events, match.quarters);
  const playTypes = computePlayTypeStats(shots);
  const profile = computeShotProfile(shots);
  const momentum = computeMomentum(events);
  const idx = playerIndex(match);
  return {
    schema: 'shotcoach.match.v1',
    generatedAt: new Date().toISOString(),
    match: {
      ...match,
      teams: {
        home: { ...match.teams.home, roster: match.teams.home.roster },
        away: { ...match.teams.away, roster: match.teams.away.roster },
      },
    },
    summary: {
      finalScore: match.finalScore,
      winner: match.finalScore.home >= match.finalScore.away ? 'home' : 'away',
      margin: Math.abs(match.finalScore.home - match.finalScore.away),
      quarterScores: match.quarterScores,
      leadChanges: streaks.leadChanges.length,
      ties: streaks.ties,
      biggestLead: streaks.biggestLead,
      maxRun: streaks.maxRun ? { team: streaks.maxRun.team, points: streaks.maxRun.points, q: streaks.maxRun.q, startT: streaks.maxRun.startT, endT: streaks.maxRun.endT } : null,
      totalShots: shots.length,
      clutchShots: shots.filter((s) => s.flags.clutch).length,
    },
    teamStats,
    playerStats,
    zones,
    quarters,
    playTypes,
    shotProfile: profile,
    runs: streaks.runs.map((r) => ({
      ...r,
      shots: r.shots.map((s) => s.id),
      scorers: r.scorers.map((sc) => ({ ...sc, name: idx.get(sc.playerId)?.name ?? sc.playerId })),
    })),
    bigRuns: streaks.bigRuns.map((r) => ({ id: r.id, team: r.team, points: r.points, startT: r.startT, endT: r.endT, q: r.q, startScore: r.startScore, endScore: r.endScore, shotIds: r.shots.map((s) => s.id) })),
    streaks: {
      teamMakeStreaks: streaks.teamMakeStreaks,
      playerMakeStreaks: streaks.playerMakeStreaks.map((s) => ({ ...s, name: idx.get(s.playerId)?.name ?? s.playerId })),
      droughts: streaks.droughts,
      leadChanges: streaks.leadChanges,
      clutch: streaks.clutch,
    },
    momentum,
    events: events.map((ev) => {
      if (ev.type !== 'shot') return ev;
      return { ...ev, parabola: { ...ev.parabola, curve: sampleParabola(ev, 24).map(([x, y]) => [+x.toFixed(2), +y.toFixed(2)]) } };
    }),
  };
}

export function shotsToCsv(events: readonly MatchEvent[], match: Match): string {
  const idx = playerIndex(match);
  const header = [
    'id', 'cuarto', 'reloj', 't_seg', 'equipo', 'jugador', 'dorsal', 'resultado', 'puntos', 'tipo', 'zona',
    'u', 'v', 'distancia_m', 'tipo_jugada', 'asistencia', 'tapón', 'tipo_fallo', 'xFG', 'altura_salida_m',
    'altura_max_m', 'angulo_entrada', 'angulo_salida', 'tiempo_vuelo_s', 'tipo_arco', 'transicion', 'segunda_oportunidad',
    'tras_perdida', 'clutch', 'reloj_posesion', 'marcador_local', 'marcador_visitante',
  ];
  const rows = events.filter(isShot).map((s) => {
    const p = idx.get(s.player);
    return [
      s.id, s.q, formatClock(s.clock), s.t, s.team === 'home' ? match.teams.home.name : match.teams.away.name,
      p?.name ?? s.player, p?.number ?? '', s.outcome === 'made' ? 'anotado' : 'fallado', s.points, s.shotType,
      ZONE_LABELS[s.zone] ?? s.zone, s.u, s.v, s.distanceM, s.playType, s.assistedBy ? idx.get(s.assistedBy)?.name ?? s.assistedBy : '',
      s.blockedBy ? idx.get(s.blockedBy)?.name ?? s.blockedBy : '', s.missType ? MISS_LABELS[s.missType] ?? s.missType : '',
      s.parabola.xfg, s.parabola.releaseHeightM, s.parabola.apexHeightM, s.parabola.entryAngleDeg, s.parabola.releaseAngleDeg,
      s.parabola.flightTimeS, s.parabola.arcType === 'high' ? 'alto' : s.parabola.arcType === 'normal' ? 'normal' : 'plano', s.flags.fastBreak ? 'sí' : 'no', s.flags.secondChance ? 'sí' : 'no',
      s.flags.offTurnover ? 'sí' : 'no', s.flags.clutch ? 'sí' : 'no', s.shotClock, s.scoreAfter.home, s.scoreAfter.away,
    ].map((v) => {
      const str = String(v ?? '');
      return /[",;\n]/.test(str) ? `"${str.replace(/"/g, '""')}"` : str;
    }).join(';');
  });
  return [header.join(';'), ...rows].join('\n');
}

export function boxScoreToCsv(events: readonly MatchEvent[], match: Match): string {
  const players = computePlayerStats(events, match);
  const header = ['equipo', 'dorsal', 'jugador', 'posicion', 'titular', 'minutos', 'puntos', 'TC', 'T2', 'T3', 'TL', 'TC%', 'eFG%', 'REB', 'REBO', 'REBD', 'AST', 'ROB', 'TAP', 'PER', 'FP', '±', 'mejor_racha', 'xFG%', 'pts_sobre_esperado'];
  const rows = players.map((p) => [
    p.team === 'home' ? match.teams.home.name : match.teams.away.name, p.number, p.name, p.position, p.starter ? 'sí' : 'no',
    formatMinutes(p.seconds), p.points, `${p.fg.m}/${p.fg.a}`, `${p.two.m}/${p.two.a}`, `${p.three.m}/${p.three.a}`, `${p.ft.m}/${p.ft.a}`,
    p.fg.pct == null ? '' : p.fg.pct.toFixed(1), p.efgPct == null ? '' : p.efgPct.toFixed(1), p.rebounds.total, p.rebounds.off, p.rebounds.def,
    p.assists, p.steals, p.blocks, p.turnovers, p.fouls, p.plusMinus, p.bestStreak, p.xfg == null ? '' : p.xfg.toFixed(1), p.pointsAboveExpected.toFixed(1),
  ].map((v) => {
    const str = String(v ?? '');
    return /[",;\n]/.test(str) ? `"${str.replace(/"/g, '""')}"` : str;
  }).join(';'));
  return [header.join(';'), ...rows].join('\n');
}

export function eventsToCsv(events: readonly MatchEvent[], match: Match): string {
  const idx = playerIndex(match);
  const header = ['id', 'tipo', 'cuarto', 'reloj', 't_seg', 'equipo', 'jugador', 'detalle', 'marcador_local', 'marcador_visitante'];
  const rows = events.map((ev) => {
    const teamName = ev.type === 'period' ? '' : ev.team === 'home' ? match.teams.home.name : match.teams.away.name;
    let player = '';
    let detail = '';
    if (ev.type === 'shot') {
      player = idx.get(ev.player)?.name ?? ev.player;
      detail = `${ev.outcome === 'made' ? 'Anotado' : 'Fallado'} ${ev.shotType} (${ZONE_LABELS[ev.zone] ?? ev.zone})${ev.assistedBy ? ` · asist. ${idx.get(ev.assistedBy)?.name}` : ''}${ev.blockedBy ? ` · tapón ${idx.get(ev.blockedBy)?.name}` : ''}`;
    } else if (ev.type === 'rebound') {
      player = idx.get(ev.player)?.name ?? ev.player;
      detail = `Rebote ${ev.offDef === 'off' ? 'ofensivo' : 'defensivo'}`;
    } else if (ev.type === 'turnover') {
      player = idx.get(ev.player)?.name ?? ev.player;
      detail = `${TURNOVER_LABELS[ev.kind] ?? ev.kind}${ev.stolenBy ? ` · robo ${idx.get(ev.stolenBy)?.name}` : ''}`;
    } else if (ev.type === 'foul') {
      player = idx.get(ev.player)?.name ?? ev.player;
      detail = FOUL_LABELS[ev.kind] ?? ev.kind;
    } else if (ev.type === 'timeout') {
      detail = 'Tiempo muerto';
    } else if (ev.type === 'sub') {
      player = idx.get(ev.playerIn)?.name ?? ev.playerIn;
      detail = `Entra por ${idx.get(ev.playerOut)?.name ?? ev.playerOut}`;
    } else if (ev.type === 'period') {
      detail = ev.label;
    } else if (ev.type === 'action') {
      detail = `${ev.detail || ACTION_KIND_LABELS[ev.kind] || ev.kind}${ev.tEnd && ev.tEnd > ev.t ? ` (${(ev.tEnd - ev.t).toFixed(1)} s)` : ''}`;
    }
    return [ev.id, ev.type, ev.q, formatClock(ev.clock), ev.t, teamName, player, detail, ev.scoreAfter.home, ev.scoreAfter.away]
      .map((v) => {
        const str = String(v ?? '');
        return /[",;\n]/.test(str) ? `"${str.replace(/"/g, '""')}"` : str;
      }).join(';');
  });
  return [header.join(';'), ...rows].join('\n');
}
