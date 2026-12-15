import { describe, expect, it } from 'vitest';
import type { ShotEvent } from './session';
import {
  evaluateGoal,
  zonesAndPointsForEvents,
  type SessionModeConfig,
} from './sessionModes';

let seq = 0;
function ev(outcome: 'made' | 'miss', extra: Partial<ShotEvent> = {}): ShotEvent {
  seq += 1;
  return { id: `e${seq}`, outcome, elapsedMs: seq * 1000, ...extra };
}
function seqOf(outcomes: Array<'made' | 'miss'>, extra?: Partial<ShotEvent>): ShotEvent[] {
  return outcomes.map((o) => ev(o, extra));
}
const CTX = { nowMs: 0, startedAtMs: 0 };

describe('evaluateGoal', () => {
  it('libre never finishes on its own', () => {
    const cfg: SessionModeConfig = { type: 'libre' };
    const r = evaluateGoal(cfg, seqOf(['made', 'miss']), CTX);
    expect(r.finished).toBe(false);
    expect(r.stats.attempts).toBe(2);
  });

  it('intentos finishes at the attempt target', () => {
    const cfg: SessionModeConfig = { type: 'intentos', target: 3 };
    expect(evaluateGoal(cfg, seqOf(['made', 'miss']), CTX).finished).toBe(false);
    const r = evaluateGoal(cfg, seqOf(['made', 'miss', 'made']), CTX);
    expect(r.finished).toBe(true);
    expect(r.reached).toBe(true);
    expect(r.progress.current).toBe(3);
  });

  it('aciertos finishes at the made target regardless of misses', () => {
    const cfg: SessionModeConfig = { type: 'aciertos', target: 2 };
    const r = evaluateGoal(cfg, seqOf(['miss', 'made', 'miss', 'made']), CTX);
    expect(r.finished).toBe(true);
    expect(r.stats.makes).toBe(2);
  });

  it('racha resets on a miss and finishes at the consecutive target', () => {
    const cfg: SessionModeConfig = { type: 'racha', target: 3 };
    const mid = evaluateGoal(cfg, seqOf(['made', 'made', 'miss', 'made']), CTX);
    expect(mid.finished).toBe(false);
    expect(mid.stats.currentStreak).toBe(1);
    expect(mid.stats.bestStreak).toBe(2);
    const done = evaluateGoal(cfg, seqOf(['made', 'made', 'miss', 'made', 'made', 'made']), CTX);
    expect(done.finished).toBe(true);
    expect(done.stats.bestStreak).toBe(3);
  });

  it('tiempo finishes when the duration elapses', () => {
    const cfg: SessionModeConfig = { type: 'tiempo', durationMs: 60_000 };
    expect(evaluateGoal(cfg, seqOf(['made']), { nowMs: 59_000, startedAtMs: 0 }).finished).toBe(false);
    expect(evaluateGoal(cfg, seqOf(['made']), { nowMs: 60_000, startedAtMs: 0 }).finished).toBe(true);
  });

  it('hastaFallar finishes at the first miss with the previous run as score', () => {
    const cfg: SessionModeConfig = { type: 'hastaFallar' };
    const r = evaluateGoal(cfg, seqOf(['made', 'made', 'miss', 'made']), CTX);
    expect(r.finished).toBe(true);
    expect(r.stats.runBeforeFirstMiss).toBe(2);
    expect(evaluateGoal(cfg, seqOf(['made', 'made']), CTX).finished).toBe(false);
  });

  it('contrarreloj records the completion time of the target make', () => {
    const cfg: SessionModeConfig = { type: 'contrarreloj', target: 2 };
    const events = [ev('made'), ev('miss'), ev('made')];
    const r = evaluateGoal(cfg, events, CTX);
    expect(r.finished).toBe(true);
    expect(r.stats.completionMs).toBe(events[2].elapsedMs);
  });

  it('puntos sums made shot values only', () => {
    const cfg: SessionModeConfig = { type: 'puntos', target: 5 };
    const events = seqOf(['made', 'miss', 'made']);
    const points = new Map(events.map((e, i) => [e.id, [3, 0, 2][i]]));
    const r = evaluateGoal(cfg, events, { ...CTX, pointsById: points });
    expect(r.finished).toBe(true);
    expect(r.stats.points).toBe(5);
  });

  it('zonas counts distinct zones with a made shot', () => {
    const cfg: SessionModeConfig = { type: 'zonas', target: 2 };
    const events = seqOf(['made', 'made', 'miss']);
    const zones = new Map([
      [events[0].id, 'zone-a'],
      [events[1].id, 'zone-a'],
      [events[2].id, 'zone-b'],
    ]);
    const r = evaluateGoal(cfg, events, { ...CTX, zonesById: zones });
    expect(r.finished).toBe(false);
    expect(r.stats.distinctZonesMade).toBe(1);
  });

  it('duelo finishes when a player reaches the makes target', () => {
    const cfg: SessionModeConfig = { type: 'duelo', target: 2 };
    const events = [
      ev('made', { player: 'A' }),
      ev('made', { player: 'B' }),
      ev('miss', { player: 'A' }),
      ev('made', { player: 'A' }),
    ];
    const r = evaluateGoal(cfg, events, CTX);
    expect(r.finished).toBe(true);
    expect(r.stats.winner).toBe('A');
    expect(r.stats.playerMakes).toEqual({ A: 2, B: 1 });
  });
});

describe('zonesAndPointsForEvents', () => {
  it('assigns a zone and 2/3 points to made releases, 0 to misses', () => {
    const rim = { cx: 0.6, cy: 0.4, rx: 0.015, ry: 0.007 };
    const made = ev('made', { releaseX: 0.35, releaseY: 0.55 });
    const miss = ev('miss', { releaseX: 0.35, releaseY: 0.55 });
    const manual = ev('made');
    const { zonesById, pointsById } = zonesAndPointsForEvents([made, miss, manual], rim, 16 / 9);
    expect(zonesById.get(made.id)).toBeTruthy();
    expect([2, 3]).toContain(pointsById.get(made.id));
    expect(pointsById.get(miss.id)).toBe(0);
    // Manual shots have no release point: default 2 points, no zone.
    expect(pointsById.get(manual.id)).toBe(2);
    expect(zonesById.has(manual.id)).toBe(false);
  });
});
