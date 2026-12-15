import { useEffect, useRef, type RefObject } from 'react';
import type { RimEllipse } from '../lib/cameraGuidance';
import { LiveShotAnalysis } from '../lib/liveShotAnalysis';
import type { DetectedShot, TrackPoint } from '../lib/shotDetection';

/**
 * Analysis frame width in pixels: the reference phone video was validated at
 * 640×360, where the ball is 8–45 px across; 640 is still cheap enough at
 * 30 Hz on a modern phone with typed-array buffers.
 */
const SAMPLE_WIDTH = 640;
/** Minimum gap between analysed frames (about 30 Hz). */
const MIN_SAMPLE_INTERVAL_MS = 33;

/**
 * Samples the live preview video into a small canvas and feeds the on-device
 * shot pipeline. Does not touch the MediaStream, so recording is unaffected.
 */
export function useLiveShotDetection(
  videoRef: RefObject<HTMLVideoElement | null>,
  calibration: RimEllipse | null,
  enabled: boolean,
  onDetected: (shot: DetectedShot) => void,
  onTrackUpdate?: (trackId: number, points: readonly TrackPoint[], tMs: number) => void,
): void {
  const onDetectedRef = useRef(onDetected);
  const onTrackUpdateRef = useRef(onTrackUpdate);

  useEffect(() => {
    onDetectedRef.current = onDetected;
  }, [onDetected]);

  useEffect(() => {
    onTrackUpdateRef.current = onTrackUpdate;
  }, [onTrackUpdate]);

  useEffect(() => {
    if (!enabled || !calibration) return;
    const video = videoRef.current;
    if (!video) return;
    const canvas = document.createElement('canvas');
    const context = canvas.getContext('2d', { willReadFrequently: true });
    if (!context) return;

    const analysis = new LiveShotAnalysis(calibration, {
      tracker: {
        onTrackUpdate: (trackId, points, tMs) => onTrackUpdateRef.current?.(trackId, points, tMs),
      },
    });
    let frameHandle = 0;
    let lastSampleMs = -Infinity;

    const sample = (now: number) => {
      frameHandle = requestAnimationFrame(sample);
      if (now - lastSampleMs < MIN_SAMPLE_INTERVAL_MS) return;
      if (video.readyState < 2 || video.videoWidth === 0 || video.videoHeight === 0) return;
      lastSampleMs = now;

      const width = SAMPLE_WIDTH;
      const height = Math.max(1, Math.round((width * video.videoHeight) / video.videoWidth));
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      try {
        context.drawImage(video, 0, 0, width, height);
        const image = context.getImageData(0, 0, width, height);
        const shot = analysis.pushFrame({ width, height, data: image.data }, now);
        if (shot) onDetectedRef.current(shot);
      } catch {
        // A frame can be unavailable while the stream resizes; try the next one.
      }
    };

    frameHandle = requestAnimationFrame(sample);
    return () => cancelAnimationFrame(frameHandle);
  }, [enabled, calibration, videoRef]);
}
