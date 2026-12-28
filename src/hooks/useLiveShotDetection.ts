import { useEffect, useRef, type RefObject } from 'react';
import { detectHoop, type HoopBox, type RimEllipse } from '../lib/cameraGuidance';
import {
  LiveShotAnalysis,
  cropAroundRim,
  rimFromCropHoop,
  type AnalysisCrop,
} from '../lib/liveShotAnalysis';
import type { DetectedShot, TrackPoint } from '../lib/shotDetection';
import type { BallColor } from '../lib/ballDetection';
import type { DetectionStats } from '../lib/session';

/**
 * Analysis canvas width in pixels. The hook samples a 75%-width crop around
 * the rim, so 512 crop pixels ≈ the validated 640 px full-frame pitch, at
 * ~35% less detector work per frame — phones are the bottleneck here.
 */
const SAMPLE_WIDTH = 512;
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
  onOcclusionChange?: (occluded: boolean) => void,
  onRecalibrated?: (rim: RimEllipse) => void,
  ballColor?: BallColor | null,
  onStats?: (stats: DetectionStats) => void,
): void {
  const onDetectedRef = useRef(onDetected);
  const onTrackUpdateRef = useRef(onTrackUpdate);
  const onOcclusionRef = useRef(onOcclusionChange);
  const onRecalibratedRef = useRef(onRecalibrated);
  const ballColorRef = useRef(ballColor);
  const onStatsRef = useRef(onStats);

  useEffect(() => {
    onDetectedRef.current = onDetected;
  }, [onDetected]);

  useEffect(() => {
    onTrackUpdateRef.current = onTrackUpdate;
  }, [onTrackUpdate]);

  useEffect(() => {
    onOcclusionRef.current = onOcclusionChange;
  }, [onOcclusionChange]);

  useEffect(() => {
    onRecalibratedRef.current = onRecalibrated;
  }, [onRecalibrated]);

  useEffect(() => {
    ballColorRef.current = ballColor;
  }, [ballColor]);

  useEffect(() => {
    onStatsRef.current = onStats;
  }, [onStats]);

  useEffect(() => {
    if (!enabled || !calibration) return;
    const video = videoRef.current;
    if (!video) return;
    const canvas = document.createElement('canvas');
    const context = canvas.getContext('2d', { willReadFrequently: true });
    if (!context) return;

    // Sample only a crop around the rim (75% of the width): the ball gets
    // ~1.3x more pixels than with a full-frame 640 px canvas, which matters
    // at gym distance. Candidates are remapped to full-frame coordinates.
    let currentRim = calibration;
    let crop: AnalysisCrop = cropAroundRim(currentRim);
    let seenThisFrame = false;
    const makeAnalysis = () =>
      new LiveShotAnalysis(currentRim, {
        crop,
        detector: { ballColor: ballColorRef.current ?? undefined },
        analysis: {
          frameAspect:
            video.videoWidth > 0 && video.videoHeight > 0
              ? video.videoWidth / video.videoHeight
              : undefined,
        },
        tracker: {
          // 700 ms gap keeps flights alive across backboard/lights occlusions
          // on busy phones; stitching covers longer ones.
          gapMs: 700,
          maxTracks: 12,
          stitch: true,
          onTrackUpdate: (trackId, points, tMs) => {
            const first = points[0];
            const last = points[points.length - 1];
            if (
              first &&
              last &&
              points.length >= 4 &&
              tMs - last.t <= 700 &&
              Math.hypot(last.x - first.x, last.y - first.y) > 0.02
            ) {
              seenThisFrame = true;
            }
            onTrackUpdateRef.current?.(trackId, points, tMs);
          },
        },
      });
    let analysis = makeAnalysis();
    let frameHandle = 0;
    let lastSampleMs = -Infinity;
    let wasOccluded = false;
    let processedFrames = 0;
    let occludedFrames = 0;
    let ballSeenFrames = 0;
    const emitStats = () =>
      onStatsRef.current?.({ processedFrames, occludedFrames, ballSeenFrames });

    const sample = (now: number) => {
      frameHandle = requestAnimationFrame(sample);
      if (now - lastSampleMs < MIN_SAMPLE_INTERVAL_MS) return;
      if (video.readyState < 2 || video.videoWidth === 0 || video.videoHeight === 0) return;
      lastSampleMs = now;

      const width = SAMPLE_WIDTH;
      const srcX = crop.x0 * video.videoWidth;
      const srcW = crop.width * video.videoWidth;
      const height = Math.max(1, Math.round((width * video.videoHeight) / srcW));
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      try {
        context.drawImage(video, srcX, 0, srcW, video.videoHeight, 0, 0, width, height);
        const image = context.getImageData(0, 0, width, height);
        const frame = { width, height, data: image.data };
        seenThisFrame = false;
        const shot = analysis.pushFrame(frame, now);
        if (shot) onDetectedRef.current(shot);
        processedFrames++;
        if (analysis.lastFrameOccluded) occludedFrames++;
        if (seenThisFrame) ballSeenFrames++;
        if (processedFrames % 30 === 0) emitStats();

        const occluded = analysis.lastFrameOccluded;
        if (occluded !== wasOccluded) {
          wasOccluded = occluded;
          onOcclusionRef.current?.(occluded);
          if (!occluded) {
            // The passer-by has left: re-find the hoop in case the camera
            // was bumped while covered. Accept it only near the expected
            // rim (same hoop), then restart analysis on the new rim/crop.
            const found = detectHoop(frame);
            if (found?.rim) {
              const newRim = rimFromCropHoop(found as HoopBox & { rim: RimEllipse }, crop);
              const dist = Math.hypot(newRim.cx - currentRim.cx, newRim.cy - currentRim.cy);
              if (dist > 0.02 && dist < 0.15) {
                currentRim = newRim;
                crop = cropAroundRim(currentRim);
                analysis = makeAnalysis();
                onRecalibratedRef.current?.(newRim);
              }
            }
          }
        }
      } catch {
        // A frame can be unavailable while the stream resizes; try the next one.
      }
    };

    frameHandle = requestAnimationFrame(sample);
    return () => {
      emitStats();
      cancelAnimationFrame(frameHandle);
    };
  }, [enabled, calibration, videoRef]);
}
