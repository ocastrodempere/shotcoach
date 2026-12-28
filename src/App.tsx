import { Suspense, lazy, useCallback, useState, type ReactNode } from 'react';
import { CameraSetup } from './components/CameraSetup';
import { RecordingSession, type FinishedRecording } from './components/RecordingSession';

// Loaded only when a session finishes: keeps the shot-map code out of the
// recording screen's initial bundle (faster first paint on the phone).
const SessionSummary = lazy(() =>
  import('./components/SessionSummary').then((m) => ({ default: m.SessionSummary })),
);
import { SourcePicker } from './components/SourcePicker';
import { Button } from './components/ui/button';
import { Card } from './components/ui/card';
import { enterCameraDisplayMode, exitCameraDisplayMode } from './lib/cameraDisplay';
import type { RimEllipse } from './lib/cameraGuidance';
import {
  DEFAULT_AUDIO_ALERT_SETTINGS,
  type AudioAlertSettings,
} from './lib/audioAlerts';
import {
  evaluateGoal,
  zonesAndPointsForEvents,
  type SessionModeConfig,
} from './lib/sessionModes';
import {
  bestForMode,
  buildRecord,
  isRecord,
  loadRecords,
  saveRecords,
  type SessionRecord,
} from './lib/sessionRecords';
import type { BallColor } from './lib/ballDetection';
import { useDeviceCamera } from './hooks/useDeviceCamera';

type Screen = 'picker' | 'setup' | 'recording' | 'summary';

/**
 * App shell mirroring CB Prat Lab: light canvas with the brand wash, floating
 * header capsule carrying the club crest and wordmark, page content below.
 */
function AppShell({ children }: { children: ReactNode }) {
  return (
    <div className="min-h-dvh bg-canvas bg-[radial-gradient(130%_55%_at_50%_-8%,var(--color-brand-surface),transparent_78%)]">
      <h1 className="sr-only">ShotCoach — Sessió de tir</h1>
      <header className="sticky top-0 z-40 px-3 pt-[calc(env(safe-area-inset-top,0px)+0.5rem)] pb-1">
        <div className="mx-auto flex h-14 w-full max-w-page items-center gap-2.5 rounded-full border border-line bg-surface/95 px-2.5 shadow-sm backdrop-blur-md">
          <img
            src="/brand/shotcoach-symbol-light.svg"
            alt="ShotCoach"
            className="h-8 w-8 shrink-0 rounded-control object-contain dark:hidden"
          />
          <img
            src="/brand/shotcoach-symbol.svg"
            alt=""
            aria-hidden="true"
            className="hidden h-8 w-8 shrink-0 rounded-control object-contain dark:block"
          />
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm leading-tight font-bold text-ink">ShotCoach</p>
            <p className="truncate text-2xs leading-tight text-ink-muted">Sessió de tir</p>
          </div>
          <span className="shrink-0 rounded-full bg-brand-50 px-2.5 py-1 text-2xs font-semibold text-brand-700 dark:bg-brand-950/50 dark:text-brand-300">
            Andromeda LAB
          </span>
        </div>
      </header>
      <main className="mx-auto w-full max-w-page px-page pt-4 pb-[calc(1.5rem+env(safe-area-inset-bottom))]">
        {children}
      </main>
    </div>
  );
}

export function App() {
  const camera = useDeviceCamera();
  const stopCamera = camera.stop;
  const [screen, setScreen] = useState<Screen>('picker');
  const [recording, setRecording] = useState<FinishedRecording | null>(null);
  const [rimCalibration, setRimCalibration] = useState<RimEllipse | null>(null);
  const [audioSettings, setAudioSettings] = useState<AudioAlertSettings>(
    DEFAULT_AUDIO_ALERT_SETTINGS,
  );
  const [sessionMode, setSessionMode] = useState<SessionModeConfig>({ type: 'libre' });
  const [ballColor, setBallColor] = useState<BallColor | null>(null);
  const [records, setRecords] = useState<SessionRecord[]>(() => loadRecords());
  const [lastRecordOutcome, setLastRecordOutcome] = useState<{
    record: SessionRecord;
    isRecord: boolean;
    previousBest?: SessionRecord;
  } | null>(null);

  const handleSelectDevice = () => {
    void enterCameraDisplayMode();
    setRimCalibration(null);
    setScreen('setup');
  };

  const handleSetupReady = useCallback((rim: RimEllipse | null) => {
    setRimCalibration(rim);
    setScreen('recording');
  }, []);

  const handleFinish = useCallback(
    (finished: FinishedRecording) => {
      const mode = finished.mode ?? { type: 'libre' as const };
      const { zonesById, pointsById } = zonesAndPointsForEvents(
        finished.events,
        finished.rim,
        finished.frameAspect,
      );
      const result = evaluateGoal(mode, finished.events, {
        nowMs: finished.durationMs,
        startedAtMs: 0,
        zonesById,
        pointsById,
      });
      const record = buildRecord(mode, result.reached, result.stats, new Date().toISOString());
      const existing = loadRecords();
      const outcome = {
        record,
        isRecord: isRecord(record, existing),
        previousBest: bestForMode(existing, mode.type),
      };
      const next = [...existing, record];
      saveRecords(next);
      setRecords(next);
      setLastRecordOutcome(outcome);
      setRecording(finished);
      exitCameraDisplayMode();
      stopCamera();
      setScreen('summary');
    },
    [stopCamera],
  );

  const handleBackToPicker = () => {
    exitCameraDisplayMode();
    stopCamera();
    setRimCalibration(null);
    setScreen('picker');
  };

  const handleReset = () => {
    setRecording(null);
    exitCameraDisplayMode();
    stopCamera();
    setRimCalibration(null);
    setScreen('picker');
  };

  if (screen === 'setup') {
    return (
      <>
        <h1 className="sr-only">ShotCoach — Sessió de tir</h1>
        <CameraSetup
          stream={camera.stream}
          status={camera.status}
          error={camera.error}
          onStartCamera={camera.start}
          onReady={handleSetupReady}
          onBack={handleBackToPicker}
          audioSettings={audioSettings}
          onAudioSettingsChange={setAudioSettings}
          onBallColorLearned={setBallColor}
        />
      </>
    );
  }

  return (
    <AppShell>
      {screen === 'picker' && (
        <SourcePicker
          onSelectDevice={handleSelectDevice}
          mode={sessionMode}
          onModeChange={setSessionMode}
          records={records}
        />
      )}

      {screen === 'recording' &&
        (camera.stream ? (
          <RecordingSession
            stream={camera.stream}
            calibration={rimCalibration}
            onFinish={handleFinish}
            audioSettings={audioSettings}
            mode={sessionMode}
            onRimRecalibrated={setRimCalibration}
            ballColor={ballColor}
          />
        ) : (
          <Card className="mx-auto max-w-narrow p-6 text-center" aria-labelledby="no-camera-title">
            <h2 id="no-camera-title" className="text-xl font-bold text-ink">
              La càmera ja no està disponible
            </h2>
            <Button variant="primary" className="mt-4" onClick={handleBackToPicker}>
              Tornar a l'inici
            </Button>
          </Card>
        ))}

      {screen === 'summary' && recording && (
        <Suspense
          fallback={<div className="p-6 text-center text-sm text-ink-muted">Carregant resum…</div>}
        >
          <SessionSummary
            recording={recording}
            onReset={handleReset}
            recordOutcome={lastRecordOutcome}
          />
        </Suspense>
      )}
    </AppShell>
  );
}
