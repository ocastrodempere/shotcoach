import { useEffect, useRef, useState, type PointerEvent } from 'react';
import { ArrowLeft, ClipboardCheck, Play, TriangleAlert, VideoOff, Volume2 } from 'lucide-react';
import type { DeviceCameraStatus } from '../hooks/useDeviceCamera';
import { useCameraGuidance } from '../hooks/useCameraGuidance';
import {
  refineRimCx,
  rimFromTwoTaps,
  toCoverPoint,
  toCoverRect,
  type RimEllipse,
} from '../lib/cameraGuidance';
import { enterCameraDisplayMode } from '../lib/cameraDisplay';
import {
  DEFAULT_AUDIO_ALERT_SETTINGS,
  SOUND_PRESET_LABELS,
  reportText,
  shotAudio,
  type AudioAlertSettings,
  type ShotSoundPreset,
} from '../lib/audioAlerts';
import type { BallColor } from '../lib/ballDetection';
import { Button } from './ui/button';

interface CameraSetupProps {
  stream: MediaStream | null;
  status: DeviceCameraStatus;
  error: string | null;
  onStartCamera: () => void;
  onReady: (rim: RimEllipse | null) => void;
  onBack: () => void;
  /** Optional controlled audio-alert settings (falls back to internal state). */
  audioSettings?: AudioAlertSettings;
  onAudioSettingsChange?: (settings: AudioAlertSettings) => void;
  /** Receives the ball colour learned from the calibration shot, if any. */
  onBallColorLearned?: (color: BallColor | null) => void;
}

const SOUND_PRESETS: ShotSoundPreset[] = ['swish', 'chime', 'beep', 'thud', 'none'];

const CHECKLIST = [
  'Col·loca el mòbil en horitzontal i estable, en trípode o ben recolzat.',
  'Enquadra el tirador sencer, sense tallar el cap ni els peus.',
  "Deixa marge superior per veure l'arc sencer i l'entrada al cèrcol.",
  'Busca bona llum a la pista i evita contrallums forts.',
];

export function CameraSetup({
  stream,
  status,
  error,
  onStartCamera,
  onReady,
  onBack,
  audioSettings: audioSettingsProp,
  onAudioSettingsChange,
  onBallColorLearned,
}: CameraSetupProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  const [showAudio, setShowAudio] = useState(false);
  const [ownAudioSettings, setOwnAudioSettings] = useState(DEFAULT_AUDIO_ALERT_SETTINGS);
  const audioSettings = audioSettingsProp ?? ownAudioSettings;
  const updateAudioSettings = (patch: Partial<AudioAlertSettings>) => {
    const next = { ...audioSettings, ...patch };
    if (onAudioSettingsChange) onAudioSettingsChange(next);
    else setOwnAudioSettings(next);
  };
  const [isPortrait, setIsPortrait] = useState(() =>
    typeof window === 'undefined' ? false : window.innerHeight > window.innerWidth,
  );
  const [frameSize, setFrameSize] = useState({ width: 0, height: 0 });
  const [videoSize, setVideoSize] = useState({ width: 0, height: 0 });
  const [manualMode, setManualMode] = useState(false);
  const [manualCenter, setManualCenter] = useState<{ x: number; y: number } | null>(null);
  const [manualRim, setManualRim] = useState<RimEllipse | null>(null);
  const [calibratedRim, setCalibratedRim] = useState<RimEllipse | null>(null);
  const [pendingRim, setPendingRim] = useState<RimEllipse | null>(null);
  const [calibrationRequested, setCalibrationRequested] = useState(false);
  const [zoomCaps, setZoomCaps] = useState<{ min: number; max: number } | null>(null);
  const [zoomValue, setZoomValue] = useState(1);

  useEffect(() => {
    setZoomValue(1);
    const track = stream?.getVideoTracks()[0];
    const caps = track?.getCapabilities?.() as
      | { zoom?: { min: number; max: number } }
      | undefined;
    setZoomCaps(caps?.zoom ? { min: caps.zoom.min, max: caps.zoom.max } : null);
  }, [stream]);

  // Lock exposure/focus where the platform allows it: auto-exposure hunting
  // when people cross the lens otherwise destabilises detection mid-session.
  useEffect(() => {
    const track = stream?.getVideoTracks()[0];
    if (!track?.getCapabilities) return;
    const caps = track.getCapabilities() as unknown as {
      exposureMode?: string[];
      focusMode?: string[];
    };
    const advanced: Record<string, string> = {};
    if (caps.exposureMode?.includes('manual')) advanced.exposureMode = 'manual';
    if (caps.focusMode?.includes('manual')) advanced.focusMode = 'manual';
    if (Object.keys(advanced).length === 0) return;
    void track
      .applyConstraints({ advanced: [advanced] } as unknown as MediaTrackConstraints)
      .catch(() => undefined);
  }, [stream]);

  const applyZoom = async (value: number) => {
    setZoomValue(value);
    const track = stream?.getVideoTracks()[0];
    if (!track) return;
    try {
      await track.applyConstraints({
        advanced: [{ zoom: value }],
      } as unknown as MediaTrackConstraints);
    } catch {
      try {
        await track.applyConstraints({ zoom: value } as unknown as MediaTrackConstraints);
      } catch {
        // Zoom unsupported on this device/browser: keep the normal framing.
      }
    }
  };
  const handleCalibrationShot = (
    shot: Parameters<typeof refineRimCx>[1],
    color: BallColor | null,
  ) => {
    if (!pendingRim) return;
    setCalibratedRim(refineRimCx(pendingRim, shot));
    onBallColorLearned?.(color);
    setCalibrationRequested(false);
    setPendingRim(null);
  };

  const { stable, stableProgress, hoopConfirmed, hoopBox, ready, lightStable } =
    useCameraGuidance(
    videoRef,
    stream,
    calibrationRequested && !calibratedRim
      ? { rim: pendingRim, onShot: handleCalibrationShot }
      : undefined,
  );
  const rimCandidate = calibratedRim ?? manualRim ?? hoopBox?.rim ?? null;
  const startCalibration = () => {
    if (!rimCandidate) return;
    setPendingRim(rimCandidate);
    setCalibrationRequested(true);
  };

  useEffect(() => {
    if (status === 'idle') onStartCamera();
  }, [status, onStartCamera]);

  useEffect(() => {
    setManualMode(false);
    setManualCenter(null);
    setManualRim(null);
    setCalibratedRim(null);
    setPendingRim(null);
    setCalibrationRequested(false);
  }, [stream]);

  useEffect(() => {
    const updateOrientation = () => setIsPortrait(window.innerHeight > window.innerWidth);
    updateOrientation();
    window.addEventListener('resize', updateOrientation);
    return () => window.removeEventListener('resize', updateOrientation);
  }, []);

  useEffect(() => {
    const frame = frameRef.current;
    if (!frame) return;
    const updateFrameSize = () => {
      const width = frame.clientWidth;
      const height = frame.clientHeight;
      setFrameSize((prev) => (prev.width === width && prev.height === height ? prev : { width, height }));
    };
    updateFrameSize();
    const observer = new ResizeObserver(updateFrameSize);
    observer.observe(frame);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const video = videoRef.current;
    if (!video || !stream) return;
    video.srcObject = stream;
    video.muted = true;
    void video.play().catch(() => undefined);
    const updateVideoSize = () => {
      const width = video.videoWidth;
      const height = video.videoHeight;
      setVideoSize((prev) => (prev.width === width && prev.height === height ? prev : { width, height }));
    };
    updateVideoSize();
    video.addEventListener('loadedmetadata', updateVideoSize);
    video.addEventListener('resize', updateVideoSize);
    return () => {
      video.removeEventListener('loadedmetadata', updateVideoSize);
      video.removeEventListener('resize', updateVideoSize);
    };
  }, [stream]);

  const hasFrameGeometry =
    frameSize.width > 0 && frameSize.height > 0 && videoSize.width > 0 && videoSize.height > 0;
  const frameLayer = hasFrameGeometry
    ? toCoverRect(
        { x: 0, y: 0, width: 1, height: 1, score: 1 },
        frameSize.width,
        frameSize.height,
        videoSize.width,
        videoSize.height,
      )
    : null;
  const hoopRect = hoopBox && hasFrameGeometry
    ? toCoverRect(hoopBox, frameSize.width, frameSize.height, videoSize.width, videoSize.height)
    : null;
  const manualRimRect = manualRim && hasFrameGeometry
    ? toCoverRect(
        {
          x: manualRim.cx - manualRim.rx,
          y: manualRim.cy - manualRim.ry,
          width: manualRim.rx * 2,
          height: manualRim.ry * 2,
          score: 1,
        },
        frameSize.width,
        frameSize.height,
        videoSize.width,
        videoSize.height,
      )
    : null;
  const manualCenterRect = manualCenter && hasFrameGeometry
    ? toCoverRect(
        { x: manualCenter.x - 0.012, y: manualCenter.y - 0.02, width: 0.024, height: 0.04, score: 1 },
        frameSize.width,
        frameSize.height,
        videoSize.width,
        videoSize.height,
      )
    : null;

  const handleReady = () => {
    // User-gesture handlers: re-enter fullscreen for the recording screen
    // (it can be dropped during setup) and unlock audio before recording.
    void enterCameraDisplayMode();
    shotAudio.unlock();
    onReady(calibratedRim ?? manualRim ?? hoopBox?.rim ?? null);
  };

  const handleFramePointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (!manualMode || !hasFrameGeometry) return;
    const frame = frameRef.current;
    if (!frame) return;
    const rect = frame.getBoundingClientRect();
    const point = toCoverPoint(
      event.clientX - rect.left,
      event.clientY - rect.top,
      frameSize.width,
      frameSize.height,
      videoSize.width,
      videoSize.height,
    );
    if (!manualCenter) {
      setManualCenter(point);
      return;
    }
    const rim = rimFromTwoTaps(manualCenter, point, videoSize.width / videoSize.height);
    setManualRim(rim);
    setManualCenter(null);
    setManualMode(false);
  };

  const canStart = Boolean(calibratedRim || manualRim) || ready;

  return (
    <section className="setup-screen" aria-labelledby="setup-title">
      <h2 id="setup-title" className="sr-only">
        Enquadra la sessió abans de gravar
      </h2>
      <div
        ref={frameRef}
        className="setup-camera"
        onPointerDown={handleFramePointerDown}
        style={{ cursor: stream && manualMode ? 'crosshair' : undefined }}
      >
        <video
          ref={videoRef}
          className="setup-camera__video"
          autoPlay
          playsInline
          muted
          aria-label="Vista prèvia de la càmera"
        />
        {!stream && (
          <div className="video-placeholder" role="status">
            <VideoOff className="h-10 w-10 text-brand-300" aria-hidden="true" />
            <p>{status === 'requesting' ? 'Activant la càmera…' : 'La vista prèvia apareixerà aquí'}</p>
            {error && (
              <p
                role="alert"
                className="max-w-md rounded-control border border-danger-ink/30 bg-danger-surface px-3.5 py-3 text-sm leading-relaxed text-danger-ink"
              >
                {error}
              </p>
            )}
            {status !== 'requesting' && (
              <Button variant="primary" onClick={onStartCamera}>
                {error ? 'Tornar-ho a provar' : 'Activar la càmera'}
              </Button>
            )}
          </div>
        )}
        {stream && frameLayer && (
          <div
            className="frame-guide-layer"
            style={{
              left: `${frameLayer.left}%`,
              top: `${frameLayer.top}%`,
              width: `${frameLayer.width}%`,
              height: `${frameLayer.height}%`,
            }}
          >
            <div className="frame-guide" aria-hidden="true">
              <span className="frame-guide__line frame-guide__line--v1" />
              <span className="frame-guide__line frame-guide__line--v2" />
              <span className="frame-guide__line frame-guide__line--h1" />
              <span className="frame-guide__line frame-guide__line--h2" />
              <span className="frame-guide__box frame-guide__box--arc" />
              <span className="frame-guide__box frame-guide__box--shooter" />
              <span className="frame-guide__label frame-guide__label--arc">Arc i cèrcol</span>
              <span className="frame-guide__label frame-guide__label--shooter">Tirador complet</span>
            </div>
          </div>
        )}
        {stream && hoopRect && !manualRim && !manualMode && (
          <span
            className="hoop-detected"
            style={{
              left: `${hoopRect.left}%`,
              top: `${hoopRect.top}%`,
              width: `${hoopRect.width}%`,
              height: `${hoopRect.height}%`,
            }}
            aria-hidden="true"
          />
        )}
        {stream && manualRimRect && (
          <span
            className="hoop-detected"
            style={{
              left: `${manualRimRect.left}%`,
              top: `${manualRimRect.top}%`,
              width: `${manualRimRect.width}%`,
              height: `${manualRimRect.height}%`,
              borderRadius: '50%',
            }}
            aria-hidden="true"
          />
        )}
        {stream && manualCenterRect && (
          <span
            className="hoop-detected"
            style={{
              left: `${manualCenterRect.left}%`,
              top: `${manualCenterRect.top}%`,
              width: `${manualCenterRect.width}%`,
              height: `${manualCenterRect.height}%`,
              borderRadius: '50%',
            }}
            aria-hidden="true"
          />
        )}
        {stream && isPortrait && (
          <p className="orientation-warning" role="status">
            <TriangleAlert className="h-5 w-5 shrink-0" aria-hidden="true" />
            Gira el mòbil en horitzontal.
          </p>
        )}
      </div>

      <div className="setup-topbar">
        <Button variant="secondary" size="sm" onClick={onBack} aria-label="Enrere" title="Enrere">
          <ArrowLeft className="h-4 w-4" aria-hidden="true" />
        </Button>
        {stream && (
          <div className="setup-checks" role="status" aria-live="polite">
            <span className={`setup-pill ${stable ? 'is-ok' : ''}`}>
              <span className="setup-pill__dot" aria-hidden="true" />
              {stable ? 'Estable' : 'Mantén quiet'}
              {!stable && (
                <span className="setup-pill__progress" aria-hidden="true">
                  <span style={{ width: `${Math.round(stableProgress * 100)}%` }} />
                </span>
              )}
            </span>
            <span className={`setup-pill ${hoopConfirmed || manualRim || calibratedRim ? 'is-ok' : ''}`}>
              <span className="setup-pill__dot" aria-hidden="true" />
              {manualMode
                ? manualCenter
                  ? 'Toca la vora del cèrcol'
                  : 'Toca el centre del cèrcol'
                : calibratedRim
                  ? 'Aro calibrat'
                  : manualRim
                    ? 'Aro manual'
                    : hoopConfirmed
                      ? (hoopBox?.score ?? 0) < 0.7
                        ? 'Aro poc segur'
                        : 'Aro detectat'
                      : 'Enfoca el cèrcol'}
            </span>
            <span className={`setup-pill ${lightStable ? 'is-ok' : ''}`}>
              <span className="setup-pill__dot" aria-hidden="true" />
              {lightStable ? 'Llum estable' : 'Llum inestable'}
            </span>
          </div>
        )}
        <Button
          variant="secondary"
          size="sm"
          onClick={() => {
            setShowAudio((open) => !open);
            setShowHelp(false);
          }}
          aria-label="Configuració d'àudio"
          aria-expanded={showAudio}
          title="Configuració d'àudio"
        >
          <Volume2 className="h-4 w-4" aria-hidden="true" />
        </Button>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => {
            setShowHelp((open) => !open);
            setShowAudio(false);
          }}
          aria-label={showHelp ? "Tanca l'ajuda d'enquadrament" : "Ajuda d'enquadrament"}
          aria-expanded={showHelp}
          title="Ajuda d'enquadrament"
        >
          <ClipboardCheck className="h-4 w-4" aria-hidden="true" />
        </Button>
      </div>

      {showHelp && (
        <div className="setup-sheet" role="dialog" aria-label="Ajuda d'enquadrament">
          <div className="flex items-start gap-2">
            <ClipboardCheck className="mt-0.5 h-4 w-4 shrink-0 text-brand-300" aria-hidden="true" />
            <div>
              <h3 className="text-sm font-bold text-white">Abans de començar</h3>
              <ul className="mt-2 list-disc space-y-1.5 pl-4 text-[0.8rem] leading-snug text-white/85 marker:text-brand-300">
                {CHECKLIST.map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </div>
          </div>
          <Button
            variant="secondary"
            size="sm"
            loading={status === 'requesting'}
            disabled={status === 'requesting'}
            onClick={onStartCamera}
          >
            {status === 'requesting' ? 'Activant la càmera…' : 'Reactivar la càmera'}
          </Button>
          <p className="text-xs leading-relaxed text-white/65">
            Si la imatge es talla, allunya una mica el mòbil o baixa l'enquadrament fins que es vegin el tirador i el cèrcol.
          </p>
        </div>
      )}

      {showAudio && (
        <div className="setup-sheet" role="dialog" aria-label="Configuració d'àudio">
          <div className="flex items-center gap-2">
            <Volume2 className="h-4 w-4 shrink-0 text-brand-300" aria-hidden="true" />
            <h3 className="text-sm font-bold text-white">Avisos d'àudio</h3>
          </div>

          <label className="audio-field">
            <span>So en cada tir</span>
            <input
              type="checkbox"
              checked={audioSettings.perShotSound}
              onChange={(e) => updateAudioSettings({ perShotSound: e.target.checked })}
            />
          </label>
          <label className="audio-field">
            <span>So si encerta</span>
            <select
              aria-label="So si encerta"
              value={audioSettings.madeSound}
              disabled={!audioSettings.perShotSound}
              onChange={(e) =>
                updateAudioSettings({ madeSound: e.target.value as ShotSoundPreset })
              }
            >
              {SOUND_PRESETS.map((preset) => (
                <option key={preset} value={preset}>
                  {SOUND_PRESET_LABELS[preset]}
                </option>
              ))}
            </select>
          </label>
          <label className="audio-field">
            <span>So si falla</span>
            <select
              aria-label="So si falla"
              value={audioSettings.missSound}
              disabled={!audioSettings.perShotSound}
              onChange={(e) =>
                updateAudioSettings({ missSound: e.target.value as ShotSoundPreset })
              }
            >
              {SOUND_PRESETS.map((preset) => (
                <option key={preset} value={preset}>
                  {SOUND_PRESET_LABELS[preset]}
                </option>
              ))}
            </select>
          </label>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                shotAudio.unlock();
                shotAudio.playPreset(audioSettings.madeSound);
              }}
            >
              <Play className="h-4 w-4" aria-hidden="true" />
              Prova encert
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                shotAudio.unlock();
                shotAudio.playPreset(audioSettings.missSound);
              }}
            >
              <Play className="h-4 w-4" aria-hidden="true" />
              Prova fallada
            </Button>
          </div>

          <label className="audio-field">
            <span>Informe parlat</span>
            <input
              type="checkbox"
              checked={audioSettings.spokenReport}
              onChange={(e) => updateAudioSettings({ spokenReport: e.target.checked })}
            />
          </label>
          <label className="audio-field">
            <span>Anuncia cada (tirs)</span>
            <input
              type="number"
              aria-label="Anuncia cada tirs"
              min={5}
              max={500}
              step={5}
              value={audioSettings.reportEvery}
              disabled={!audioSettings.spokenReport}
              onChange={(e) => {
                const value = Math.trunc(Number(e.target.value));
                if (Number.isFinite(value)) {
                  updateAudioSettings({ reportEvery: Math.min(500, Math.max(5, value)) });
                }
              }}
            />
          </label>
          <Button
            variant="ghost"
            size="sm"
            className="self-start text-white hover:bg-white/10"
            onClick={() => {
              shotAudio.unlock();
              shotAudio.speak(reportText(27, 50));
            }}
          >
            <Play className="h-4 w-4" aria-hidden="true" />
            Prova la veu
          </Button>
          <p className="text-xs leading-relaxed text-white/65">
            Durant la gravació pots aturar tots els avisos amb el botó «Aturar àudio».
          </p>
        </div>
      )}

      {stream && (
        <div className="setup-actions">
          {([0.5, 1, 2] as const).map((value) => {
            const supported = zoomCaps !== null && value >= zoomCaps.min && value <= zoomCaps.max;
            return (
              <Button
                key={value}
                variant={zoomValue === value ? 'primary' : 'ghost'}
                size="sm"
                disabled={!supported}
                onClick={() => void applyZoom(value)}
                aria-label={`Zoom ${value}×`}
                aria-pressed={zoomValue === value}
                title={supported ? `Zoom ${value}×` : 'Zoom no disponible en aquest dispositiu'}
                className="text-white hover:bg-white/10"
              >
                {value}×
              </Button>
            );
          })}
          {rimCandidate && !calibratedRim && (
            <Button
              variant={calibrationRequested ? 'primary' : 'secondary'}
              size="sm"
              disabled={calibrationRequested}
              onClick={startCalibration}
              className={calibrationRequested ? '' : 'text-white hover:bg-white/10'}
              title="Fes un tir a cistella perquè l'app centri l'aro on creua el baló"
            >
              {calibrationRequested ? 'Tira a cistella…' : 'Calibrar amb un tir'}
            </Button>
          )}
          {calibratedRim && (
            <Button variant="primary" size="sm" disabled className="opacity-80">
              Aro calibrat
            </Button>
          )}
          <Button variant="primary" disabled={!canStart} onClick={handleReady}>
            <Play className="h-4 w-4" aria-hidden="true" />
            Començar
          </Button>
          <Button
            variant={manualMode ? 'primary' : 'secondary'}
            size="sm"
            onClick={() => {
              setManualMode((open) => !open);
              setManualCenter(null);
              if (!manualMode) {
                // A fresh manual adjustment supersedes any calibrated rim and
                // cancels an in-flight calibration shot.
                setManualRim(null);
                setCalibratedRim(null);
                setCalibrationRequested(false);
                setPendingRim(null);
              }
            }}
          >
            {manualMode ? 'Cancel·la ajust' : 'Ajustar aro'}
          </Button>
          {!canStart && (
            <Button variant="ghost" size="sm" onClick={handleReady} className="text-white hover:bg-white/10">
              Continuar igual
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
