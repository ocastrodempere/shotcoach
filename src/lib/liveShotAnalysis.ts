import { BallDetector, type BallDetectorOptions } from './ballDetection';
import type { RgbaFrame, RimEllipse } from './cameraGuidance';
import {
  LiveShotTracker,
  type LiveShotTrackerOptions,
  type DetectedShot,
  type ShotAnalysisOptions,
} from './shotDetection';

export interface LiveShotAnalysisOptions {
  detector?: BallDetectorOptions;
  tracker?: LiveShotTrackerOptions;
  analysis?: ShotAnalysisOptions;
  /** Minimum time between two emitted shots on the analysis clock. */
  cooldownMs?: number;
}

/**
 * Stateful per-recording pipeline: ball detector → live multi-track tracker →
 * rim-geometry classifier. Emits a shot as soon as the ball crosses the rim or
 * its track ends lost in the net, with a cooldown against double counting.
 */
export class LiveShotAnalysis {
  private readonly detector: BallDetector;
  private readonly tracker: LiveShotTracker;

  constructor(rim: RimEllipse, options: LiveShotAnalysisOptions = {}) {
    this.detector = new BallDetector(options.detector);
    this.tracker = new LiveShotTracker(rim, {
      ...options.tracker,
      analysis: options.analysis ?? options.tracker?.analysis,
      cooldownMs: options.cooldownMs ?? options.tracker?.cooldownMs,
    });
  }

  /** Feed one analysis frame. Returns a shot when a new flight is classified. */
  pushFrame(frame: RgbaFrame, tMs: number): DetectedShot | null {
    const candidates = this.detector.detect(frame);
    return this.tracker.update(candidates, tMs);
  }
}
