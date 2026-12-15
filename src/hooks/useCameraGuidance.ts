import { useEffect, useState, type RefObject } from 'react';
import {
  HoopTracker,
  StabilityTracker,
  detectHoop,
  estimateShift,
  toGrayscale,
  type HoopBox,
  type RgbaFrame,
} from '../lib/cameraGuidance';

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
}

const IDLE_GUIDANCE: CameraGuidance = {
  stable: false,
  stableProgress: 0,
  hoopConfirmed: false,
  hoopBox: null,
  ready: false,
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
): CameraGuidance {
  const [guidance, setGuidance] = useState<CameraGuidance>(IDLE_GUIDANCE);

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

      const tracked = hoopTracker.update(hoopFound);
      const next: CameraGuidance = {
        stable,
        stableProgress: Math.round(stability.progressAt(now) * 100) / 100,
        hoopConfirmed: tracked !== null,
        hoopBox: tracked,
        ready: stable && tracked !== null,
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
