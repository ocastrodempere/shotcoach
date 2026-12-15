import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, ClipboardCheck, Play, TriangleAlert, VideoOff } from 'lucide-react';
import type { DeviceCameraStatus } from '../hooks/useDeviceCamera';
import { useCameraGuidance } from '../hooks/useCameraGuidance';
import { toCoverRect } from '../lib/cameraGuidance';
import { Button } from './ui/button';
import { Card, CardHead } from './ui/card';

interface CameraSetupProps {
  stream: MediaStream | null;
  status: DeviceCameraStatus;
  error: string | null;
  onStartCamera: () => void;
  onReady: () => void;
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

  const hoopRect =
    hoopBox && frameSize.width > 0 && frameSize.height > 0 && videoSize.width > 0 && videoSize.height > 0
      ? toCoverRect(hoopBox, frameSize.width, frameSize.height, videoSize.width, videoSize.height)
      : null;

  return (
    <section aria-labelledby="setup-title">
      <Button variant="ghost" size="sm" className="mb-4" onClick={onBack}>
        <ArrowLeft className="h-4 w-4" aria-hidden="true" />
        Enrere
      </Button>
      <p className="text-xs font-bold tracking-[0.14em] text-brand-text uppercase">Pas 2 · Col·loca la càmera del mòbil</p>
      <h2 id="setup-title" className="mt-2 text-3xl font-extrabold text-ink">
        Enquadra la sessió abans de gravar
      </h2>

      <div className="mt-5 grid items-start gap-4 lg:grid-cols-[minmax(0,1.7fr)_minmax(270px,1fr)]">
        <div ref={frameRef} className="video-frame">
          <video ref={videoRef} className="camera-preview" autoPlay playsInline muted aria-label="Vista prèvia de la càmera" />
          {!stream && (
            <div className="video-placeholder" role="status">
              <VideoOff className="h-10 w-10 text-brand-300" aria-hidden="true" />
              <p>{status === 'requesting' ? 'Activant la càmera…' : 'La vista prèvia apareixerà aquí'}</p>
            </div>
          )}
          {stream && (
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
              Estàs en vertical: gira el dispositiu perquè quedi en horitzontal.
            </p>
          )}
        </div>

        <Card className="flex flex-col gap-3 p-5">
          <CardHead title="Abans de començar" icon={ClipboardCheck} />
          <ul className="list-disc space-y-2 pl-5 leading-relaxed text-ink-soft marker:text-brand-500">
            {CHECKLIST.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>

          {stream && (
            <div
              className="flex flex-col gap-2 rounded-control border border-line bg-brand-surface/40 px-3.5 py-3"
              role="status"
              aria-live="polite"
            >
              <div className="flex flex-col gap-1">
                <p className="flex items-center gap-2 text-sm font-semibold text-ink-soft">
                  <span
                    className={`h-2.5 w-2.5 shrink-0 rounded-full ${stable ? 'bg-success-fill' : 'bg-slate-400'}`}
                    aria-hidden="true"
                  />
                  {stable ? 'Càmera estable' : 'Mantén el mòbil quiet'}
                </p>
                {!stable && (
                  <span className="block h-1 w-full overflow-hidden rounded-full bg-slate-200" aria-hidden="true">
                    <span
                      className="block h-full rounded-full bg-brand-500 transition-[width] duration-150"
                      style={{ width: `${Math.round(stableProgress * 100)}%` }}
                    />
                  </span>
                )}
              </div>
              <p className="flex items-center gap-2 text-sm font-semibold text-ink-soft">
                <span
                  className={`h-2.5 w-2.5 shrink-0 rounded-full ${hoopConfirmed ? 'bg-success-fill' : 'bg-slate-400'}`}
                  aria-hidden="true"
                />
                {hoopConfirmed ? 'Aro detectat' : 'Enfoca el cèrcol dins la zona «Arc i cèrcol»'}
              </p>
            </div>
          )}

          {error && (
            <div role="alert" className="flex items-start gap-2 rounded-control border border-danger-ink/30 bg-danger-surface px-3.5 py-3 text-sm leading-relaxed text-danger-ink">
              <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
              <span>{error}</span>
            </div>
          )}

          <Button variant="secondary" loading={status === 'requesting'} disabled={status === 'requesting'} onClick={onStartCamera}>
            {status === 'requesting' ? 'Activant la càmera…' : stream ? 'Reactivar la càmera' : error ? 'Tornar-ho a provar' : 'Activar la càmera'}
          </Button>
          <Button variant="primary" size="lg" disabled={!stream || !ready} onClick={onReady}>
            <Play className="h-4 w-4" aria-hidden="true" />
            Tot a punt · Començar la sessió
          </Button>
          {stream && !ready && (
            <Button variant="ghost" size="sm" onClick={onReady}>
              Continuar igual (sense comprovació)
            </Button>
          )}
          <p className="text-xs leading-relaxed text-ink-muted">
            Si la imatge es talla, allunya una mica el mòbil o baixa l'enquadrament fins que es vegin el tirador i el cèrcol.
          </p>
        </Card>
      </div>
    </section>
  );
}
