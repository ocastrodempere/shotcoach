import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, ClipboardCheck, Play, TriangleAlert, VideoOff } from 'lucide-react';
import type { DeviceCameraStatus } from '../hooks/useDeviceCamera';
import { useCameraGuidance } from '../hooks/useCameraGuidance';
import { toCoverRect, type RimEllipse } from '../lib/cameraGuidance';
import { Button } from './ui/button';

interface CameraSetupProps {
  stream: MediaStream | null;
  status: DeviceCameraStatus;
  error: string | null;
  onStartCamera: () => void;
  onReady: (rim: RimEllipse | null) => void;
  onBack: () => void;
}

const CHECKLIST = [
  'Col·loca el mòbil en horitzontal i estable, en trípode o ben recolzat.',
  'Enquadra el tirador sencer, sense tallar el cap ni els peus.',
  "Deixa marge superior per veure l'arc sencer i l'entrada al cèrcol.",
  'Busca bona llum a la pista i evita contrallums forts.',
];

export function CameraSetup({ stream, status, error, onStartCamera, onReady, onBack }: CameraSetupProps) {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  const [isPortrait, setIsPortrait] = useState(() =>
    typeof window === 'undefined' ? false : window.innerHeight > window.innerWidth,
  );
  const [frameSize, setFrameSize] = useState({ width: 0, height: 0 });
  const [videoSize, setVideoSize] = useState({ width: 0, height: 0 });
  const { stable, stableProgress, hoopConfirmed, hoopBox, ready } = useCameraGuidance(videoRef, stream);

  useEffect(() => {
    if (status === 'idle') onStartCamera();
  }, [status, onStartCamera]);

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

  const handleReady = () => onReady(hoopBox?.rim ?? null);

  return (
    <section className="setup-screen" aria-labelledby="setup-title">
      <h2 id="setup-title" className="sr-only">
        Enquadra la sessió abans de gravar
      </h2>
      <div ref={frameRef} className="setup-camera">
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
        {stream && hoopRect && (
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
            <span className={`setup-pill ${hoopConfirmed ? 'is-ok' : ''}`}>
              <span className="setup-pill__dot" aria-hidden="true" />
              {hoopConfirmed ? 'Aro detectat' : 'Enfoca el cèrcol'}
            </span>
          </div>
        )}
        <Button
          variant="secondary"
          size="sm"
          onClick={() => setShowHelp((open) => !open)}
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

      {stream && (
        <div className="setup-actions">
          <Button variant="primary" disabled={!ready} onClick={handleReady}>
            <Play className="h-4 w-4" aria-hidden="true" />
            Començar
          </Button>
          {!ready && (
            <Button variant="ghost" size="sm" onClick={handleReady} className="text-white hover:bg-white/10">
              Continuar igual
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
