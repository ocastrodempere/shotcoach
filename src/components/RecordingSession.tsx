import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Check, Square, TriangleAlert, Undo2, Volume2, VolumeX, X } from 'lucide-react';
import type { RimEllipse } from '../lib/cameraGuidance';
import type { DetectedShot, TrackPoint } from '../lib/shotDetection';
import { ShotTrailStore, drawShotTrails } from '../lib/shotTrail';
import {
  DEFAULT_AUDIO_ALERT_SETTINGS,
  reportText,
  shotAudio,
  shouldReport,
  type AudioAlertSettings,
} from '../lib/audioAlerts';
import {
  evaluateGoal,
  zonesAndPointsForEvents,
  type SessionModeConfig,
} from '../lib/sessionModes';
import {
  formatDuration,
  pickRecordingMimeType,
  removeLastShot,
  tallyShots,
  type DetectionStats,
  type ShotEvent,
  type ShotOutcome,
  type ShotPlayer,
} from '../lib/session';
import type { BallColor } from '../lib/ballDetection';
import { useLiveShotDetection } from '../hooks/useLiveShotDetection';
import { Button } from './ui/button';

export interface FinishedRecording {
  blob: Blob;
  mimeType: string;
  durationMs: number;
  startedAt: string;
  events: ShotEvent[];
  /** Rim ellipse used for automatic detection, or null for manual-only sessions. */
  rim: RimEllipse | null;
  /** Session mode selected before recording (libre when none was chosen). */
  mode?: SessionModeConfig;
  /** Live-analysis counters for the summary quality card. */
  detectionStats?: DetectionStats | null;
  /** Video width / height, used to project shots on the court map. */
  frameAspect: number;
}

interface RecordingSessionProps {
  stream: MediaStream;
  calibration: RimEllipse | null;
  onFinish: (recording: FinishedRecording) => void;
  audioSettings?: AudioAlertSettings;
  mode?: SessionModeConfig;
  /** Called when the hoop is re-found after an occlusion shifted the rim. */
  onRimRecalibrated?: (rim: RimEllipse) => void;
  /** Ball colour learned from the setup calibration shot, if any. */
  ballColor?: BallColor | null;
}

export function RecordingSession({
  stream,
  calibration,
  onFinish,
  audioSettings: audioSettingsProp,
  mode: modeProp,
  onRimRecalibrated,
  ballColor,
}: RecordingSessionProps) {
  const audioSettings = audioSettingsProp ?? DEFAULT_AUDIO_ALERT_SETTINGS;
  const sessionMode: SessionModeConfig = modeProp ?? { type: 'libre' };
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const startedAtRef = useRef(performance.now());
  const startedAtIsoRef = useRef(new Date().toISOString());
  const eventsRef = useRef<ShotEvent[]>([]);
  const onFinishRef = useRef(onFinish);
  const noticeTimerRef = useRef<number | null>(null);
  const noticeSeqRef = useRef(0);
  const calibrationRef = useRef(calibration);
  calibrationRef.current = calibration;
  const modeRef = useRef(sessionMode);
  modeRef.current = sessionMode;
  const finishedRef = useRef(false);
  const [currentPlayer, setCurrentPlayer] = useState<ShotPlayer>('A');
  const currentPlayerRef = useRef<ShotPlayer>('A');
  const trailStoreRef = useRef(new ShotTrailStore());
  const trailCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const statsRef = useRef<DetectionStats | null>(null);

  const [events, setEvents] = useState<ShotEvent[]>([]);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [confirmingStop, setConfirmingStop] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ id: number; outcome: ShotOutcome } | null>(null);
  const [audioStopped, setAudioStopped] = useState(false);
  const audioStoppedRef = useRef(false);
  const [ballSeen, setBallSeen] = useState(false);
  const ballSeenRef = useRef(false);
  const [occluded, setOccluded] = useState(false);
  const lastBallSeenRef = useRef(-Infinity);
  const audioSettingsRef = useRef(audioSettings);
  audioSettingsRef.current = audioSettings;
  const lastReportRef = useRef(0);

  useEffect(() => {
    onFinishRef.current = onFinish;
  }, [onFinish]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.srcObject = stream;
    video.muted = true;
    void video.play().catch(() => undefined);
  }, [stream]);

  useEffect(() => {
    if (typeof MediaRecorder === 'undefined') {
      setError('Aquest navegador no pot gravar vídeo. Prova amb Chrome, Edge o Safari actualitzats.');
      return;
    }

    const mimeType = pickRecordingMimeType();
    let recorder: MediaRecorder;
    try {
      recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
    } catch {
      setError("No s'ha pogut iniciar la gravació en aquest navegador.");
      return;
    }

    chunksRef.current = [];
    startedAtRef.current = performance.now();
    startedAtIsoRef.current = new Date().toISOString();
    recorderRef.current = recorder;

    recorder.ondataavailable = (event) => {
      if (event.data.size > 0) chunksRef.current.push(event.data);
    };
    recorder.onerror = () => {
      setError("La gravació s'ha aturat per un problema del navegador.");
    };
    recorder.onstop = () => {
      const blob = new Blob(chunksRef.current, { type: recorder.mimeType || mimeType || 'video/webm' });
      const video = videoRef.current;
      const frameAspect =
        video && video.videoWidth > 0 && video.videoHeight > 0
          ? video.videoWidth / video.videoHeight
          : 16 / 9;
      onFinishRef.current({
        blob,
        mimeType: blob.type,
        durationMs: performance.now() - startedAtRef.current,
        startedAt: startedAtIsoRef.current,
        events: [...eventsRef.current],
        rim: calibrationRef.current,
        mode: modeRef.current,
        detectionStats: statsRef.current,
        frameAspect,
      });
    };

    const timer = window.setInterval(() => {
      setElapsedMs(performance.now() - startedAtRef.current);
    }, 250);

    recorder.start(1000);

    return () => {
      window.clearInterval(timer);
      if (recorder.state !== 'inactive') recorder.stop();
    };
  }, [stream]);

  const finishRecording = useCallback(() => {
    if (finishedRef.current) return;
    finishedRef.current = true;
    const recorder = recorderRef.current;
    if (recorder && recorder.state === 'recording') recorder.stop();
  }, []);

  /** Evaluate the session-mode goal after a shot; auto-finish when it ends. */
  const checkGoalFinish = useCallback(() => {
    const cfg = modeRef.current;
    if (cfg.type === 'libre' || finishedRef.current) return;
    const video = videoRef.current;
    const frameAspect =
      video && video.videoWidth > 0 && video.videoHeight > 0
        ? video.videoWidth / video.videoHeight
        : 16 / 9;
    const { zonesById, pointsById } = zonesAndPointsForEvents(
      eventsRef.current,
      calibrationRef.current,
      frameAspect,
    );
    const result = evaluateGoal(cfg, eventsRef.current, {
      nowMs: performance.now(),
      startedAtMs: startedAtRef.current,
      zonesById,
      pointsById,
    });
    if (result.finished) finishRecording();
  }, [finishRecording]);

  const markShot = useCallback(
    (outcome: ShotOutcome, release?: { x: number; y: number }, player?: ShotPlayer) => {
      const id =
        typeof crypto !== 'undefined' && 'randomUUID' in crypto
          ? crypto.randomUUID()
          : `${Date.now()}-${eventsRef.current.length}`;
      const next = [
        ...eventsRef.current,
        {
          id,
          outcome,
          elapsedMs: performance.now() - startedAtRef.current,
          ...(release ? { releaseX: release.x, releaseY: release.y } : {}),
          ...(player ? { player } : {}),
        },
      ];
      eventsRef.current = next;
      setEvents(next);
    },
    [],
  );

  /** Play the per-shot sound and, on multiples, the spoken tally report. */
  const announceShot = useCallback((outcome: ShotOutcome) => {
    if (audioStoppedRef.current) return;
    const settings = audioSettingsRef.current;
    if (settings.perShotSound) {
      shotAudio.playPreset(outcome === 'made' ? settings.madeSound : settings.missSound);
    }
    const total = eventsRef.current.length;
    if (settings.spokenReport && shouldReport(total, settings.reportEvery)) {
      if (lastReportRef.current !== total) {
        lastReportRef.current = total;
        shotAudio.speak(reportText(tallyShots(eventsRef.current).makes, total));
      }
    }
  }, []);

  const markShotWithAudio = useCallback(
    (outcome: ShotOutcome, release?: { x: number; y: number }) => {
      const player = modeRef.current.type === 'duelo' ? currentPlayerRef.current : undefined;
      markShot(outcome, release, player);
      announceShot(outcome);
      checkGoalFinish();
    },
    [markShot, announceShot, checkGoalFinish],
  );

  const undoLastShot = useCallback(() => {
    const next = removeLastShot(eventsRef.current);
    eventsRef.current = next;
    setEvents(next);
    if (eventsRef.current.length < lastReportRef.current) {
      lastReportRef.current = eventsRef.current.length;
    }
  }, []);

  const handleDetectedShot = useCallback(
    (shot: DetectedShot) => {
      trailStoreRef.current.onShot(shot);
      markShotWithAudio(shot.outcome, { x: shot.releaseX, y: shot.releaseY });
      noticeSeqRef.current += 1;
      setNotice({ id: noticeSeqRef.current, outcome: shot.outcome });
      if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
      noticeTimerRef.current = window.setTimeout(() => {
        noticeTimerRef.current = null;
        setNotice(null);
      }, 2600);
    },
    [markShotWithAudio],
  );

  const stopAudio = useCallback(() => {
    audioStoppedRef.current = true;
    setAudioStopped(true);
    shotAudio.stopSpeaking();
  }, []);

  const reactivateAudio = useCallback(() => {
    audioStoppedRef.current = false;
    setAudioStopped(false);
    shotAudio.unlock();
  }, []);

  // Unlock audio (the setup "Començar" tap already did) and silence speech on exit.
  useEffect(() => {
    shotAudio.unlock();
    return () => shotAudio.stopSpeaking();
  }, []);

  useEffect(
    () => () => {
      if (noticeTimerRef.current !== null) window.clearTimeout(noticeTimerRef.current);
    },
    [],
  );

  const handleTrackUpdate = useCallback(
    (trackId: number, points: readonly TrackPoint[], tMs: number) => {
      trailStoreRef.current.ingest(trackId, points, tMs);
      // Detection health: a moving track with a few points counts as "ball seen".
      const first = points[0];
      const last = points[points.length - 1];
      if (
        first &&
        last &&
        points.length >= 4 &&
        tMs - last.t <= 700 &&
        Math.hypot(last.x - first.x, last.y - first.y) > 0.02
      ) {
        lastBallSeenRef.current = tMs;
      }
    },
    [],
  );

  const handleOcclusionChange = useCallback((value: boolean) => {
    setOccluded(value);
  }, []);

  const handleStats = useCallback((stats: DetectionStats) => {
    statsRef.current = stats;
  }, []);

  useLiveShotDetection(
    videoRef,
    calibration,
    true,
    handleDetectedShot,
    handleTrackUpdate,
    handleOcclusionChange,
    onRimRecalibrated,
    ballColor,
    handleStats,
  );

  // Paint the live ball trail (and the 2 s post-shot fade) on an overlay canvas.
  useEffect(() => {
    let handle = 0;
    const draw = (now: number) => {
      handle = requestAnimationFrame(draw);
      const canvas = trailCanvasRef.current;
      const video = videoRef.current;
      if (!canvas || !video) return;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const width = Math.max(1, Math.round(canvas.clientWidth * dpr));
      const height = Math.max(1, Math.round(canvas.clientHeight * dpr));
      if (canvas.width !== width || canvas.height !== height) {
        canvas.width = width;
        canvas.height = height;
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      const seenNow = now - lastBallSeenRef.current < 700;
      if (seenNow !== ballSeenRef.current) {
        ballSeenRef.current = seenNow;
        setBallSeen(seenNow);
      }
      ctx.clearRect(0, 0, width, height);
      if (video.videoWidth <= 0 || video.videoHeight <= 0) return;
      drawShotTrails(ctx, trailStoreRef.current.drawItems(now), {
        srcWidth: video.videoWidth,
        srcHeight: video.videoHeight,
        dstWidth: width,
        dstHeight: height,
      });
    };
    handle = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(handle);
  }, []);

  const tally = tallyShots(events);

  // Time mode finishes itself when the countdown reaches zero.
  useEffect(() => {
    if (sessionMode.type === 'tiempo' && sessionMode.durationMs && elapsedMs >= sessionMode.durationMs) {
      finishRecording();
    }
  }, [elapsedMs, sessionMode, finishRecording]);

  const goalProgress = useMemo(() => {
    if (sessionMode.type === 'libre') return null;
    const video = videoRef.current;
    const frameAspect =
      video && video.videoWidth > 0 && video.videoHeight > 0
        ? video.videoWidth / video.videoHeight
        : 16 / 9;
    const { zonesById, pointsById } = zonesAndPointsForEvents(events, calibration, frameAspect);
    return evaluateGoal(sessionMode, events, {
      nowMs: startedAtRef.current + elapsedMs,
      startedAtMs: startedAtRef.current,
      zonesById,
      pointsById,
    }).progress.text;
  }, [events, calibration, elapsedMs, sessionMode]);

  return (
    <section
      aria-labelledby="recording-title"
      className="recording-screen animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-4"
    >
      <header className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 id="recording-title" className="truncate text-xl font-bold text-ink">
            Gravant la sessió de tir
          </h2>
          <p className="text-sm text-ink-muted">
            {calibration
              ? 'Pas 3 · Detecció automàtica activa: els tirs es compten sols i pots corregir-los manualment.'
              : 'Pas 3 · Marca cada tir tot just després de llançar-lo.'}
          </p>
        </div>
        {(audioSettings.perShotSound || audioSettings.spokenReport) &&
          (audioStopped ? (
            <Button
              variant="ghost"
              size="sm"
              onClick={reactivateAudio}
              aria-pressed="true"
              className="shrink-0"
            >
              <Volume2 className="h-4 w-4" aria-hidden="true" />
              Àudio aturat
            </Button>
          ) : (
            <Button
              variant="ghost"
              size="sm"
              onClick={stopAudio}
              aria-label="Aturar els avisos d'àudio"
              className="shrink-0"
            >
              <VolumeX className="h-4 w-4" aria-hidden="true" />
              Aturar àudio
            </Button>
          ))}
      </header>

      <div className="video-frame video-frame--recording">
        <video ref={videoRef} className="camera-preview" autoPlay playsInline muted aria-label="Gravació de la sessió" />
        <canvas ref={trailCanvasRef} className="shot-trail-canvas" aria-hidden="true" />
        <div className="hud" aria-label={`Tirs ${tally.shots}, encistellats ${tally.makes}`}>
          <span className="hud__timer">
            <span className="hud__rec-dot" aria-hidden="true" /> REC {formatDuration(elapsedMs)}
          </span>
          <strong className="hud__score">
            {tally.shots} / {tally.makes}
          </strong>
          <span className="hud__labels">Tirs · Encistellats</span>
          <span className="hud__percentage">{tally.percentage}%</span>
          {goalProgress && <span className="hud__goal">{goalProgress}</span>}
          {calibration && (
            <span className="hud__detector" data-seen={ballSeen} data-occluded={occluded}>
              {occluded ? '○ vista tapada' : ballSeen ? '● pilota vista' : '○ sense pilota'}
            </span>
          )}
        </div>
        {notice && (
          <div
            key={notice.id}
            role="status"
            aria-live="polite"
            className={`shot-notice shot-notice--${notice.outcome}`}
          >
            {notice.outcome === 'made' ? 'Tir detectat: encistellat!' : 'Tir detectat: fallat!'}
          </div>
        )}
      </div>

      {error && (
        <div role="alert" className="flex items-start gap-2 rounded-control border border-danger-ink/30 bg-danger-surface px-3.5 py-3 text-sm leading-relaxed text-danger-ink">
          <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
          <span>{error}</span>
        </div>
      )}

      {confirmingStop ? (
        <div
          className="rounded-card border border-danger-ink/30 bg-danger-surface p-5 text-center"
          role="group"
          aria-label="Confirmar la fi de la sessió"
        >
          <p className="text-base font-bold text-danger-ink">Vols acabar la sessió i veure el resum?</p>
          <div className="mt-4 flex flex-wrap justify-center gap-3">
            <Button variant="danger" onClick={finishRecording}>
              Sí, acaba
            </Button>
            <Button variant="secondary" onClick={() => setConfirmingStop(false)}>
              Continuar gravant
            </Button>
          </div>
        </div>
      ) : (
        <div className="recording-controls grid grid-cols-2 gap-3">
          {sessionMode.type === 'duelo' && (
            <div className="recording-duel-row col-span-2 flex items-center justify-between gap-3">
              <span className="text-sm font-semibold text-ink">
                Torn: {currentPlayer} · A {tallyShots(events.filter((e) => e.player === 'A')).makes} — B{' '}
                {tallyShots(events.filter((e) => e.player === 'B')).makes}
              </span>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  const next = currentPlayerRef.current === 'A' ? 'B' : 'A';
                  currentPlayerRef.current = next;
                  setCurrentPlayer(next);
                }}
              >
                Canvia torn
              </Button>
            </div>
          )}
          <Button variant="successSoft" className="min-h-16 text-base" onClick={() => markShotWithAudio('made')}>
            <Check className="h-5 w-5" aria-hidden="true" />
            Encistellat
          </Button>
          <Button variant="secondary" className="min-h-16 text-base" onClick={() => markShotWithAudio('miss')}>
            <X className="h-5 w-5" aria-hidden="true" />
            Fallat
          </Button>
          <Button variant="ghost" className="min-h-16 text-base" onClick={undoLastShot} disabled={events.length === 0}>
            <Undo2 className="h-5 w-5" aria-hidden="true" />
            Desfer l'últim
          </Button>
          <Button variant="danger" className="min-h-16 text-base" onClick={() => setConfirmingStop(true)}>
            <Square className="h-4 w-4" fill="currentColor" aria-hidden="true" />
            Acabar
          </Button>
        </div>
      )}
    </section>
  );
}
