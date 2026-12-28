import { useEffect, useRef, useState, type RefObject } from 'react';
import {
  HoopTracker,
  StabilityTracker,
  detectHoop,
  estimateLightStability,
  estimateShift,
  toGrayscale,
  type HoopBox,
  type RimEllipse,
  type RgbaFrame,
} from '../lib/cameraGuidance';
import { BallDetector, type BallColor } from '../lib/ballDetection';
import { LiveShotTracker, type DetectedShot } from '../lib/shotDetection';

const SAMPLE_INTERVAL_MS = 100;
const SAMPLE_WIDTH = 160;
const HOOP_SAMPLE_WIDTH = 640;
const HOOP_CONFIRM_SAMPLES = 5;
const HOOP_MAX_MISSES = 3;

export interface CameraGuidance {
  stable: boolean;
  stableProgress: number;
  hoopConfirmed: boolean;
  hoopBox: HoopBox | null;
  ready: boolean;
  /** Lighting is steady (no flicker/exposure hunting over the last samples). */
  lightStable: boolean;
  meanLuminance: number;
}

/**
 * Optional one-shot rim calibration: while `rim` is non-null, frames are also
 * run through the ball detector + tracker and the first classified shot is
 * reported via `onShot` (its rim-row crossing refines the rim centre).
 */
export interface CalibrationOptions {
  rim: RimEllipse | null;
  onShot: (shot: DetectedShot, ballColor: BallColor | null) => void;
}

const IDLE_GUIDANCE: CameraGuidance = {
  stable: false,
  stableProgress: 0,
  hoopConfirmed: false,
  hoopBox: null,
  ready: false,
  lightStable: false,
  meanLuminance: 0,
};

function sameBox(a: HoopBox | null, b: HoopBox | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
}

function sameGuidance(prev: CameraGuidance, next: CameraGuidance): boolean {
  return (
    prev.stable === next.stable &&
    prev.stableProgress === next.stableProgress &&
    prev.hoopConfirmed === next.hoopConfirmed &&
    prev.ready === next.ready &&
    prev.lightStable === next.lightStable &&
    sameBox(prev.hoopBox, next.hoopBox)
  );
}

/**
 * Samples the setup preview ~10x/s to decide whether the camera is steady and a
 * hoop is visible. Heuristic v0: see the caveat in cameraGuidance.ts; the UI must
 * keep a manual way to continue.
 */
export function useCameraGuidance(
  videoRef: RefObject<HTMLVideoElement | null>,
  stream: MediaStream | null,
  calibration?: CalibrationOptions,
): CameraGuidance {
  const [guidance, setGuidance] = useState<CameraGuidance>(IDLE_GUIDANCE);
  const calibrationRef = useRef(calibration);
  calibrationRef.current = calibration;

  useEffect(() => {
    if (!stream) {
      setGuidance(IDLE_GUIDANCE);
      return;
    }
    const canvas = document.createElement('canvas');
    const context = canvas.getContext('2d', { willReadFrequently: true });
    const hoopCanvas = document.createElement('canvas');
    const hoopContext = hoopCanvas.getContext('2d', { willReadFrequently: true });
    if (!context || !hoopContext) {
      setGuidance(IDLE_GUIDANCE);
      return;
    }

    const stability = new StabilityTracker();
    const hoopTracker = new HoopTracker(HOOP_CONFIRM_SAMPLES, 0.06, HOOP_MAX_MISSES);
    let calibDetector: BallDetector | null = null;
    let calibTracker: LiveShotTracker | null = null;
    const lightMeans: number[] = [];
    const calibSamples = new Map<
      number,
      { r: number; g: number; b: number; n: number; points: readonly import('../lib/shotDetection').TrackPoint[] }
    >();
    const sampleColorAt = (
      data: Uint8ClampedArray,
      w: number,
      h: number,
      x: number,
      y: number,
    ): BallColor | null => {
      const cx = Math.round(x * w);
      const cy = Math.round(y * h);
      if (cx < 1 || cy < 1 || cx >= w - 1 || cy >= h - 1) return null;
      let r = 0;
      let g = 0;
      let b = 0;
      let n = 0;
      for (let dy = -1; dy <= 1; dy++) {
        for (let dx = -1; dx <= 1; dx++) {
          const p = ((cy + dy) * w + (cx + dx)) * 4;
          r += data[p];
          g += data[p + 1];
          b += data[p + 2];
          n++;
        }
      }
      return n ? { r: Math.round(r / n), g: Math.round(g / n), b: Math.round(b / n) } : null;
    };
    let prevGray: Float32Array | null = null;
    let prevWidth = 0;
    let prevHeight = 0;
    let cancelled = false;

    const tick = () => {
      if (cancelled) return;
      const video = videoRef.current;
      if (
        document.hidden ||
        !video ||
        video.readyState < 2 ||
        video.videoWidth === 0 ||
        video.videoHeight === 0
      ) {
        return;
      }

      const width = SAMPLE_WIDTH;
      const height = Math.max(1, Math.round((SAMPLE_WIDTH * video.videoHeight) / video.videoWidth));
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
        prevGray = null;
      }

      let hoopFound: HoopBox | null = null;
      const hoopW = HOOP_SAMPLE_WIDTH;
      const hoopH = Math.max(1, Math.round((hoopW * video.videoHeight) / video.videoWidth));
      try {
        context.drawImage(video, 0, 0, width, height);
        if (hoopCanvas.width !== hoopW || hoopCanvas.height !== hoopH) {
          hoopCanvas.width = hoopW;
          hoopCanvas.height = hoopH;
        }
        hoopContext.drawImage(video, 0, 0, hoopW, hoopH);
        const hoopImage = hoopContext.getImageData(0, 0, hoopW, hoopH);
        hoopFound = detectHoop({ width: hoopW, height: hoopH, data: hoopImage.data });

        const calib = calibrationRef.current;
        if (calib?.rim) {
          if (!calibTracker) {
            calibDetector = new BallDetector();
            calibTracker = new LiveShotTracker(calib.rim, {
              gapMs: 700,
              onTrackUpdate: (trackId, points) => {
                const last = points[points.length - 1];
                if (!last) return;
                const c = sampleColorAt(hoopImage.data, hoopW, hoopH, last.x, last.y);
                if (!c) return;
                const prev = calibSamples.get(trackId);
                const n = (prev?.n ?? 0) + 1;
                calibSamples.set(trackId, {
                  r: ((prev?.r ?? 0) * (n - 1) + c.r) / n,
                  g: ((prev?.g ?? 0) * (n - 1) + c.g) / n,
                  b: ((prev?.b ?? 0) * (n - 1) + c.b) / n,
                  n,
                  points,
                });
              },
            });
          }
          const shot = calibTracker.update(
            calibDetector!.detect({ width: hoopW, height: hoopH, data: hoopImage.data }),
            performance.now(),
          );
          if (shot) {
            let bestId = -1;
            let bestDist = Infinity;
            for (const [id, s] of calibSamples) {
              for (const p of s.points) {
                if (p.t > shot.tMs) continue;
                const d = Math.hypot(p.x - shot.releaseX, p.y - shot.releaseY);
                if (d < bestDist) {
                  bestDist = d;
                  bestId = id;
                }
              }
            }
            const sampled = bestId >= 0 ? calibSamples.get(bestId) : undefined;
            calib.onShot(
              shot,
              sampled
                ? { r: Math.round(sampled.r), g: Math.round(sampled.g), b: Math.round(sampled.b) }
                : null,
            );
          }
        } else {
          calibTracker = null;
          calibDetector = null;
          calibSamples.clear();
        }
      } catch {
        return;
      }

      const imageData = context.getImageData(0, 0, width, height);
      const frame: RgbaFrame = { width, height, data: imageData.data };
      const gray = toGrayscale(frame);
      const now = performance.now();
      const shift =
        prevGray && prevWidth === width && prevHeight === height
          ? estimateShift(prevGray, gray, width, height)
          : Infinity;
      const stable = stability.update(shift, now);
      prevGray = gray;
      prevWidth = width;
      prevHeight = height;

      let meanLuminance = 0;
      for (let i = 0; i < gray.length; i++) meanLuminance += gray[i];
      meanLuminance = gray.length ? meanLuminance / gray.length : 0;
      lightMeans.push(meanLuminance);
      if (lightMeans.length > 30) lightMeans.shift();
      const light = estimateLightStability(lightMeans);

      const tracked = hoopTracker.update(hoopFound);
      const next: CameraGuidance = {
        stable,
        stableProgress: Math.round(stability.progressAt(now) * 100) / 100,
        hoopConfirmed: tracked !== null,
        hoopBox: tracked,
        ready: stable && tracked !== null,
        lightStable: light.stable,
        meanLuminance: light.mean,
      };
      setGuidance((prev) => (sameGuidance(prev, next) ? prev : next));
    };

    const intervalId = window.setInterval(tick, SAMPLE_INTERVAL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(intervalId);
    };
  }, [stream, videoRef]);

  return guidance;
}
