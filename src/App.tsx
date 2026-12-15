import { useCallback, useState } from 'react';
import { CameraSetup } from './components/CameraSetup';
import { RecordingSession, type FinishedRecording } from './components/RecordingSession';
import { SessionSummary } from './components/SessionSummary';
import { SourcePicker } from './components/SourcePicker';
import { Button } from './components/ui/button';
import { Card } from './components/ui/card';
import { enterCameraDisplayMode, exitCameraDisplayMode } from './lib/cameraDisplay';
import { useDeviceCamera } from './hooks/useDeviceCamera';

type Screen = 'picker' | 'setup' | 'recording' | 'summary';

export function App() {
  const camera = useDeviceCamera();
  const stopCamera = camera.stop;
  const [screen, setScreen] = useState<Screen>('picker');
  const [recording, setRecording] = useState<FinishedRecording | null>(null);

  const handleSelectDevice = () => {
    void enterCameraDisplayMode();
    setScreen('setup');
  };

  const handleFinish = useCallback(
    (finished: FinishedRecording) => {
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
    setScreen('picker');
  };

  const handleReset = () => {
    setRecording(null);
    exitCameraDisplayMode();
    stopCamera();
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
          onReady={() => setScreen('recording')}
          onBack={handleBackToPicker}
        />
      </>
    );
  }

  return (
    <div className="mx-auto min-h-screen w-full max-w-wide px-4 py-5 sm:px-6 sm:py-6">
      <h1 className="sr-only">ShotCoach — Sessió de tir</h1>
      <header className="mb-6 flex flex-wrap items-center justify-between gap-3 rounded-card-lg bg-chrome px-5 py-4 text-chrome-ink shadow-sm">
        <div>
          <p className="text-xl font-black tracking-[0.18em] text-white uppercase">
            Shot<span className="text-brand-300">Coach</span>
          </p>
          <p className="mt-1 text-sm text-brand-100">Sessió de tir · CB Prat Lab</p>
        </div>
        <span className="rounded-full bg-white/15 px-3 py-1 text-xs font-bold">localhost · v0</span>
      </header>

      <main>
        {screen === 'picker' && <SourcePicker onSelectDevice={handleSelectDevice} />}

        {screen === 'recording' &&
          (camera.stream ? (
            <RecordingSession stream={camera.stream} onFinish={handleFinish} />
          ) : (
            <Card className="p-6" aria-labelledby="no-camera-title">
              <h2 id="no-camera-title" className="text-xl font-extrabold text-ink">
                La càmera ja no està disponible
              </h2>
              <Button variant="primary" className="mt-4" onClick={handleBackToPicker}>
                Tornar a l'inici
              </Button>
            </Card>
          ))}

        {screen === 'summary' && recording && <SessionSummary recording={recording} onReset={handleReset} />}
      </main>
    </div>
  );
}
