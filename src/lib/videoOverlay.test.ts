import { describe, expect, it, vi } from 'vitest';
import type { ShotEvent } from './session';
import { drawVideoHud, tallyAt } from './videoOverlay';

const events: ShotEvent[] = [
  { id: 'a', outcome: 'made', elapsedMs: 1000 },
  { id: 'b', outcome: 'miss', elapsedMs: 3000 },
  { id: 'c', outcome: 'made', elapsedMs: 5000 },
];

describe('tallyAt', () => {
  it('counts only events up to the given playback time', () => {
    expect(tallyAt(events, 0)).toEqual({ shots: 0, makes: 0, misses: 0, percentage: 0 });
    expect(tallyAt(events, 3000)).toEqual({ shots: 2, makes: 1, misses: 1, percentage: 50 });
    expect(tallyAt(events, 60_000)).toEqual({ shots: 3, makes: 2, misses: 1, percentage: 67 });
  });
});

function fakeCtx() {
  const texts: Array<{ text: string; fillStyle: unknown }> = [];
  const ctx = {
    fillStyle: '',
    strokeStyle: '',
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
    fillRect: vi.fn(),
    roundRect: vi.fn(),
    beginPath: vi.fn(),
    arc: vi.fn(),
    fill: vi.fn(),
    fillText: vi.fn(function (this: { fillStyle: string }, text: string) {
      texts.push({ text, fillStyle: this.fillStyle });
    }),
    measureText: vi.fn((text: string) => ({ width: text.length * 10 })),
  };
  return { ctx, texts };
}

describe('drawVideoHud', () => {
  it('draws REC and the cumulative total at the given time', () => {
    const { ctx, texts } = fakeCtx();
    drawVideoHud(ctx, 1280, 720, 5000, events);
    const drawn = texts.map((t) => t.text);
    expect(drawn.some((t) => t.includes('REC'))).toBe(true);
    expect(drawn).toContain('3 / 2');
    expect(drawn).toContain('67%');
  });

  it('shows 0 / 0 before the first shot', () => {
    const { ctx, texts } = fakeCtx();
    drawVideoHud(ctx, 1280, 720, 0, events);
    expect(texts.map((t) => t.text)).toContain('0 / 0');
  });
});
