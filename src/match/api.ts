import type { Match, MatchEvent } from './analytics';

export interface MatchMeta {
  video: { fps: number; width: number; height: number; frames: number; durationS: number };
  workSize?: { width: number; height: number };
  downscaled?: boolean;
  detector: string;
  camera?: {
    mode: 'fixed' | 'tracking';
    refFrame?: number;
    refTime?: number;
    coverage?: number;
    tracked?: number;
    lost?: number;
    focal?: number;
  };
  calibration: { rim: { u: number; v: number; radiusU: number }; paint: number[][] };
  shots: number;
  made: number;
  miss: number;
  actions?: { count: number; byKind: Record<string, number> };
  rejectedFlights: number;
  attackingTeam: 'home' | 'away';
  switchAtHalf: boolean;
  partial?: boolean;
  progress?: number;
  stages: Array<{ id: string; title: string; desc: string }>;
  notes: string[];
}

export interface MatchDataset {
  schema: string;
  generatedAt: string;
  match: Match;
  events: MatchEvent[];
  meta: MatchMeta;
}

export interface JobStatus {
  id: string;
  status: 'queued' | 'processing' | 'done' | 'error';
  stage: string;
  progress: number;
  detail: string;
  shots?: number;
  partial?: boolean;
  error?: string;
}

export interface ClipInfo {
  id: string;
  url: string;
  start: number;
  end: number;
  durationS: number;
}

export interface UploadConfig {
  rim: { u: number; v: number; radiusU: number };
  paint: number[][];
  teams: { home: { name: string; short: string }; away: { name: string; short: string } };
  players: { home: Array<{ number: number; name: string }>; away: Array<{ number: number; name: string }> };
  competition: string;
  venue: string;
  date: string;
  quarterSeconds: number;
  attackingTeam: 'home' | 'away';
  switchAtHalf: boolean;
  detector: 'auto' | 'hsv' | 'yolo' | 'dfine' | 'ballnet';
  cameraMode?: 'fixed' | 'tracking';
  refTime?: number;
  stride: number;
  scanWidth: number;
  maxScanWidth?: number;
  chunkSeconds?: number;
}

async function errorFrom(res: Response): Promise<string> {
  try {
    const data = await res.json();
    if (data && typeof data.error === 'string') return data.error;
    if (data && typeof data.detail === 'string') return data.detail;
  } catch {
    /* not JSON */
  }
  return `Error ${res.status}`;
}

export async function uploadMatch(
  file: File,
  config: UploadConfig,
): Promise<{ id: string; video_url: string; status_url: string; result_url: string }> {
  const fd = new FormData();
  fd.append('file', file);
  fd.append('config', JSON.stringify(config));
  const res = await fetch('/api/match/upload', { method: 'POST', body: fd });
  if (!res.ok) throw new Error(await errorFrom(res));
  return res.json();
}

export async function getJob(id: string): Promise<JobStatus> {
  const res = await fetch(`/api/match/jobs/${encodeURIComponent(id)}`, { cache: 'no-store' });
  if (!res.ok) throw new Error(await errorFrom(res));
  return res.json();
}

export async function getMatch(id: string): Promise<MatchDataset> {
  const res = await fetch(`/api/match/jobs/${encodeURIComponent(id)}/match.json`, { cache: 'no-store' });
  if (!res.ok) throw new Error(await errorFrom(res));
  return res.json();
}

export async function extractFrame(file: File): Promise<Blob> {
  const fd = new FormData();
  fd.append('file', file);
  const res = await fetch('/api/match/frame', { method: 'POST', body: fd });
  if (!res.ok) throw new Error(await errorFrom(res));
  return res.blob();
}

export function getVideoUrl(id: string): string {
  return `/api/match/jobs/${encodeURIComponent(id)}/video`;
}

export async function postClips(jobId: string, ids: string[]): Promise<ClipInfo[]> {
  const res = await fetch(`/api/match/jobs/${encodeURIComponent(jobId)}/clips`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ids }),
  });
  if (!res.ok) throw new Error(await errorFrom(res));
  const data = await res.json();
  return Array.isArray(data?.clips) ? (data.clips as ClipInfo[]) : [];
}

export function getClipUrl(jobId: string, id: string): string {
  return `/api/match/jobs/${encodeURIComponent(jobId)}/clips/${encodeURIComponent(id)}.webm`;
}

export function exportZipUrl(jobId: string, ids?: string[]): string {
  const base = `/api/match/jobs/${encodeURIComponent(jobId)}/export.zip`;
  if (!ids || ids.length === 0) return base;
  return `${base}?ids=${encodeURIComponent(ids.join(','))}`;
}

/**
 * Export the ZIP with the dataset the coach is looking at (including review
 * corrections), so partido.json matches the screen instead of the server copy.
 */
export async function postExportZip(
  jobId: string,
  dataset: unknown,
  ids: string[],
): Promise<Blob> {
  const res = await fetch(exportZipUrl(jobId), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ dataset, ids }),
  });
  if (!res.ok) throw new Error(await errorFrom(res));
  return res.blob();
}
