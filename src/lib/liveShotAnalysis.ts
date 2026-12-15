import { BallDetector, type BallDetectorOptions } from './ballDetection';
import type { RgbaFrame, RimEllipse } from './cameraGuidance';
import {
  BallTracker,
  analyseTrack,
  type BallTrackerOptions,
  type DetectedShot,
  type ShotAnalysisOptions,
} from './shotDetection';

export interface LiveShotAnalysisOptions {
  detector?: BallDetectorOptions;
  tracker?: BallTrackerOptions;
  analysis?: ShotAnalysisOptions;
  /** Minimum time between two emitted shots on the analysis clock. */
  cooldownMs?: number;
}

/**
 * Stateful per-recording pipeline: ball detector → tracker → rim geometry
 * classifier, with a cooldown so a rebound or bounce is not counted twice.
 */
export class LiveShotAnalysis {
  private readonly rim: RimEllipse;
  private readonly detector: BallDetector;
  private readonly tracker: BallTracker;
  private readonly analysis: ShotAnalysisOptions;
  private readonly cooldownMs: number;
  private lastEmitMs = -Infinity;

  constructor(rim: RimEllipse, options: LiveShotAnalysisOptions = {}) {
    this.rim = rim;
    this.detector = new BallDetector(options.detector);
    this.tracker = new BallTracker(options.tracker);
    this.analysis = options.analysis ?? {};
    this.cooldownMs = options.cooldownMs ?? 1200;
  }

  /** Feed one analysis frame. Returns a shot when a new flight is classified. */
  pushFrame(frame: RgbaFrame, tMs: number): DetectedShot | null {
    const candidates = this.detector.detect(frame);
    const step = this.tracker.update(candidates, tMs);
    if (!step.finished) return null;
    const shot = analyseTrack(step.finished, this.rim, this.analysis);
    if (!shot) return null;
    if (tMs - this.lastEmitMs < this.cooldownMs) return null;
    this.lastEmitMs = tMs;
    return shot;
  }
}
