export type ShotOutcome = 'made' | 'miss';

/** Player tag used by the duel (A vs B) session mode. */
export type ShotPlayer = 'A' | 'B';

export interface ShotEvent {
  id: string;
  outcome: ShotOutcome;
  elapsedMs: number;
  /** Normalised camera-frame release position when detected automatically. */
  releaseX?: number;
  releaseY?: number;
  /** Shooter in duel mode; absent in solo modes. */
  player?: ShotPlayer;
}

export interface SessionTally {
  shots: number;
  makes: number;
  misses: number;
  percentage: number;
}

/** Live-analysis counters kept alongside a finished recording. */
export interface DetectionStats {
  processedFrames: number;
  occludedFrames: number;
  ballSeenFrames: number;
}

export interface SessionExport {
  source: 'device-camera';
  startedAt: string;
  durationMs: number;
  mimeType: string;
  tally: SessionTally;
  events: ShotEvent[];
}

export function tallyShots(events: readonly ShotEvent[]): SessionTally {
  const makes = events.filter((event) => event.outcome === 'made').length;
  const shots = events.length;

  return {
    shots,
    makes,
    misses: shots - makes,
    percentage: shots === 0 ? 0 : Math.round((makes / shots) * 100),
  };
}

export function removeLastShot(events: readonly ShotEvent[]): ShotEvent[] {
  return events.slice(0, -1);
}

export function formatDuration(durationMs: number): string {
  const totalSeconds = Math.max(0, Math.floor(durationMs / 1000));
  const seconds = totalSeconds % 60;
  const minutes = Math.floor(totalSeconds / 60) % 60;
  const hours = Math.floor(totalSeconds / 3600);
  const secondsText = String(seconds).padStart(2, '0');
  const minutesText = String(minutes).padStart(2, '0');

  return hours > 0 ? `${hours}:${minutesText}:${secondsText}` : `${minutesText}:${secondsText}`;
}

const RECORDING_MIME_CANDIDATES = [
  'video/mp4;codecs=avc1,mp4a.40.2',
  'video/mp4;codecs=avc1',
  'video/mp4',
  'video/webm;codecs=vp9,opus',
  'video/webm;codecs=vp8,opus',
  'video/webm',
] as const;

export function pickRecordingMimeType(
  isSupported: (mimeType: string) => boolean = (mimeType) =>
    typeof MediaRecorder !== 'undefined' && MediaRecorder.isTypeSupported(mimeType),
): string {
  return RECORDING_MIME_CANDIDATES.find((mimeType) => isSupported(mimeType)) ?? '';
}

export function extensionForMimeType(mimeType: string): 'mp4' | 'webm' {
  return mimeType.includes('mp4') ? 'mp4' : 'webm';
}

export function buildSessionExport(input: {
  startedAt: string;
  durationMs: number;
  mimeType: string;
  events: readonly ShotEvent[];
}): SessionExport {
  return {
    source: 'device-camera',
    startedAt: input.startedAt,
    durationMs: input.durationMs,
    mimeType: input.mimeType,
    tally: tallyShots(input.events),
    events: [...input.events],
  };
}
