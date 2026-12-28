import { BallDetector, type BallCandidate, type BallDetectorOptions } from './ballDetection';
import type { HoopBox, RgbaFrame, RimEllipse } from './cameraGuidance';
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
  /**
   * Horizontal crop of the source frame that was sampled into the analysis
   * canvas (the hook draws only this region around the rim). Candidates are
   * remapped back to full-frame normalised coordinates for the tracker.
   */
  crop?: AnalysisCrop;
}

export interface AnalysisCrop {
  /** Left edge of the crop in full-frame normalised x (0..1). */
  x0: number;
  /** Crop width as a fraction of the full frame width. */
  width: number;
}

/** Crop covering 75% of the frame width, centred left of the rim (the shooter side in side view). */
export function cropAroundRim(rim: RimEllipse, width = 0.75): AnalysisCrop {
  const x0 = Math.min(Math.max(rim.cx - 0.5, 0), 1 - width);
  return { x0, width };
}

/** Map candidates detected in a cropped canvas back to full-frame coordinates. */
export function remapCandidates(
  candidates: readonly BallCandidate[],
  crop: AnalysisCrop,
): BallCandidate[] {
  return candidates.map((c) => ({ ...c, x: crop.x0 + c.x * crop.width }));
}

/** Convert a hoop found in cropped-canvas coordinates to a full-frame rim ellipse. */
export function rimFromCropHoop(
  box: HoopBox & { rim: RimEllipse },
  crop: AnalysisCrop,
): RimEllipse {
  return {
    cx: crop.x0 + box.rim.cx * crop.width,
    cy: box.rim.cy,
    rx: box.rim.rx * crop.width,
    ry: box.rim.ry,
  };
}

/**
 * Stateful per-recording pipeline: ball detector → live multi-track tracker →
 * rim-geometry classifier. Emits a shot as soon as the ball crosses the rim or
 * its track ends lost in the net, with a cooldown against double counting.
 */
export class LiveShotAnalysis {
  private readonly detector: BallDetector;
  private readonly tracker: LiveShotTracker;
  private readonly crop?: AnalysisCrop;

  constructor(rim: RimEllipse, options: LiveShotAnalysisOptions = {}) {
    this.crop = options.crop;
    this.detector = new BallDetector(options.detector);
    this.tracker = new LiveShotTracker(rim, {
      ...options.tracker,
      analysis: options.analysis ?? options.tracker?.analysis,
      cooldownMs: options.cooldownMs ?? options.tracker?.cooldownMs,
    });
  }

  /** True when the last frame was mostly covered by a passer-by (occluded). */
  get lastFrameOccluded(): boolean {
    return this.detector.lastFrameOccluded;
  }

  /** Feed one analysis frame. Returns a shot when a new flight is classified. */
  pushFrame(frame: RgbaFrame, tMs: number): DetectedShot | null {
    const detected = this.detector.detect(frame);
    const candidates = this.crop ? remapCandidates(detected, this.crop) : detected;
    return this.tracker.update(candidates, tMs);
  }
}
