import { describe, expect, it } from 'vitest';
import {
  bestForMode,
  buildRecord,
  isRecord,
  loadRecords,
  saveRecords,
  type SessionRecord,
} from './sessionRecords';
import type { GoalResult } from './sessionModes';

function stats(partial: Partial<GoalResult['stats']> = {}): GoalResult['stats'] {
  return {
    attempts: 10,
    makes: 6,
    misses: 4,
    bestStreak: 3,
    currentStreak: 0,
    runBeforeFirstMiss: 2,
    points: 14,
    distinctZonesMade: 4,
    durationMs: 120_000,
    completionMs: undefined,
    playerMakes: { A: 0, B: 0 },
    winner: undefined,
    ...partial,
  };
}

function memoryStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => void map.set(k, v),
  };
}

describe('buildRecord / bestForMode / isRecord', () => {
  it('contrarreloj keeps completion time and lower is better', () => {
    const fast = buildRecord({ type: 'contrarreloj', target: 10 }, true, stats({ completionMs: 90_000 }), '2026-12-15T00:00:00Z');
    const slow = buildRecord({ type: 'contrarreloj', target: 10 }, true, stats({ completionMs: 150_000 }), '2026-12-15T01:00:00Z');
    expect(fast.metric).toBe(90_000);
    expect(bestForMode([slow, fast], 'contrarreloj')?.id).toBe(fast.id);
    expect(isRecord(fast, [])).toBe(true);
    expect(isRecord(slow, [fast])).toBe(false);
  });

  it('racha keeps best streak and only reached sessions count', () => {
    const reached = buildRecord({ type: 'racha', target: 8 }, true, stats({ bestStreak: 8 }), '2026-12-15T00:00:00Z');
    const partial = buildRecord({ type: 'racha', target: 8 }, false, stats({ bestStreak: 5 }), '2026-12-15T01:00:00Z');
    expect(reached.metric).toBe(8);
    expect(partial.counted).toBe(false);
    expect(bestForMode([partial, reached], 'racha')?.id).toBe(reached.id);
  });

  it('intentos counts every finished session by makes', () => {
    const rec = buildRecord({ type: 'intentos', target: 50 }, true, stats({ makes: 31 }), '2026-12-15T00:00:00Z');
    expect(rec.counted).toBe(true);
    expect(rec.metric).toBe(31);
  });

  it('libre sessions are stored but never counted as records', () => {
    const rec = buildRecord({ type: 'libre' }, false, stats(), '2026-12-15T00:00:00Z');
    expect(rec.counted).toBe(false);
    expect(bestForMode([rec], 'libre')).toBeUndefined();
  });
});

describe('persistence', () => {
  it('round-trips through an injected storage', () => {
    const storage = memoryStorage();
    const rec = buildRecord({ type: 'intentos', target: 50 }, true, stats({ makes: 20 }), '2026-12-15T00:00:00Z');
    saveRecords([rec], storage);
    const loaded = loadRecords(storage);
    expect(loaded).toHaveLength(1);
    expect(loaded[0].id).toBe(rec.id);
    const asSessionRecord: SessionRecord = loaded[0];
    expect(asSessionRecord.metric).toBe(20);
  });

  it('returns empty on missing or corrupt storage', () => {
    expect(loadRecords(memoryStorage())).toEqual([]);
    const corrupt = { getItem: () => '{broken', setItem: () => undefined };
    expect(loadRecords(corrupt)).toEqual([]);
  });
});

describe('malformed entries (#35)', () => {
  it('drops records that do not match the shape instead of crashing', () => {
    const storage = memoryStorage();
    const good = buildRecord({ type: 'intentos', target: 50 }, true, stats({ makes: 20 }), '2026-12-15T00:00:00Z');
    const broken = JSON.stringify([
      good,
      null,
      'nope',
      { id: 'x' },
      { ...good, id: '', at: '2026-12-15T00:00:00Z' },
      { ...good, mode: 'unknown-mode' },
      { ...good, metric: 'NaN' },
      { ...good, direction: 'sideways' },
      { ...good, counted: 'yes' },
      { ...good, winner: 'C' },
    ]);
    storage.setItem('shotcoach-records-v1', broken);
    const loaded = loadRecords(storage);
    expect(loaded).toHaveLength(1);
    expect(loaded[0].id).toBe(good.id);
    // The start screen reads bestForMode on these: must not throw.
    expect(bestForMode(loaded, 'intentos')?.id).toBe(good.id);
  });

  it('ignores a non-array payload', () => {
    const storage = memoryStorage();
    storage.setItem('shotcoach-records-v1', JSON.stringify({ records: [] }));
    expect(loadRecords(storage)).toEqual([]);
  });
});
