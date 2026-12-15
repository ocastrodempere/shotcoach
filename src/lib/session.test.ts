import { describe, expect, it } from 'vitest';
import {
  buildSessionExport,
  extensionForMimeType,
  formatDuration,
  pickRecordingMimeType,
  removeLastShot,
  tallyShots,
  type ShotEvent,
} from './session';

const shot = (outcome: ShotEvent['outcome'], elapsedMs: number, id = `${outcome}-${elapsedMs}`): ShotEvent => ({
  id,
  outcome,
  elapsedMs,
});

describe('tallyShots', () => {
  it('returns zeros for an empty session', () => {
    expect(tallyShots([])).toEqual({ shots: 0, makes: 0, misses: 0, percentage: 0 });
  });

  it('counts made and missed shots with a rounded percentage', () => {
    expect(tallyShots([shot('made', 1000), shot('miss', 2000), shot('made', 3000)])).toEqual({
      shots: 3,
      makes: 2,
      misses: 1,
      percentage: 67,
    });
  });
});

describe('removeLastShot', () => {
  it('removes the last event without mutating the original list', () => {
    const events = [shot('made', 1000), shot('miss', 2000)];

    expect(removeLastShot(events)).toEqual([shot('made', 1000)]);
    expect(events).toHaveLength(2);
  });
});

describe('formatDuration', () => {
  it('formats minutes and seconds, and hours when needed', () => {
    expect(formatDuration(65_000)).toBe('01:05');
    expect(formatDuration(3_661_000)).toBe('1:01:01');
  });
});

describe('recording helpers', () => {
  it('picks the first supported recording mime type', () => {
    const supported = (mimeType: string) => mimeType.includes('mp4');

    expect(pickRecordingMimeType(supported)).toBe('video/mp4;codecs=avc1,mp4a.40.2');
    expect(pickRecordingMimeType(() => false)).toBe('');
    expect(extensionForMimeType('video/mp4;codecs=avc1')).toBe('mp4');
    expect(extensionForMimeType('video/webm;codecs=vp9')).toBe('webm');
  });

  it('builds the downloadable session export', () => {
    const events = [shot('made', 1000), shot('miss', 2000)];

    expect(
      buildSessionExport({
        startedAt: '2026-12-15T10:00:00.000Z',
        durationMs: 3000,
        mimeType: 'video/webm',
        events,
      }),
    ).toEqual({
      source: 'device-camera',
      startedAt: '2026-12-15T10:00:00.000Z',
      durationMs: 3000,
      mimeType: 'video/webm',
      tally: { shots: 2, makes: 1, misses: 1, percentage: 50 },
      events,
    });
  });
});
