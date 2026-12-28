import { useCallback, useEffect, useRef, useState } from 'react';

export type DeviceCameraStatus = 'idle' | 'requesting' | 'ready' | 'error';

function cameraErrorMessage(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === 'NotAllowedError') {
      return "Permís de càmera denegat. Activa'l per a aquest lloc i torna-ho a provar.";
    }
    if (error.name === 'NotFoundError' || error.name === 'OverconstrainedError') {
      return "No s'ha trobat cap càmera en aquest dispositiu.";
    }
    if (error.name === 'NotReadableError') {
      return "La càmera està en ús en una altra aplicació. Tanca-la i torna-ho a provar.";
    }
  }

  return "No s'ha pogut obrir la càmera d'aquest dispositiu.";
}

export function useDeviceCamera() {
  const [stream, setStream] = useState<MediaStream | null>(null);
  const [status, setStatus] = useState<DeviceCameraStatus>('idle');
  const [error, setError] = useState<string | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  // Increments on every start/stop so stale permission resolutions are ignored.
  const requestRef = useRef(0);

  const stop = useCallback(() => {
    requestRef.current += 1;
    streamRef.current?.getTracks().forEach((track) => track.stop());
    streamRef.current = null;
    setStream(null);
    setStatus('idle');
    setError(null);
  }, []);

  const start = useCallback(async () => {
    const requestId = requestRef.current + 1;
    requestRef.current = requestId;
    streamRef.current?.getTracks().forEach((track) => track.stop());
    streamRef.current = null;
    setStream(null);
    setStatus('requesting');
    setError(null);

    if (!navigator.mediaDevices?.getUserMedia) {
      setStatus('error');
      setError('Aquest navegador no permet accedir a la càmera. Prova amb Chrome, Edge o Safari actualitzats.');
      return;
    }

    try {
      const mediaStream = await navigator.mediaDevices.getUserMedia({
        video: {
          facingMode: { ideal: 'environment' },
          width: { ideal: 1920 },
          height: { ideal: 1080 },
        },
        audio: false,
      });
      if (requestId !== requestRef.current) {
        // stop() or a newer start() happened while permission was pending.
        mediaStream.getTracks().forEach((track) => track.stop());
        return;
      }
      streamRef.current = mediaStream;
      setStream(mediaStream);
      setStatus('ready');
    } catch (caught) {
      if (requestId !== requestRef.current) return;
      setStatus('error');
      setError(cameraErrorMessage(caught));
    }
  }, []);

  useEffect(() => stop, [stop]);

  return { stream, status, error, start, stop };
}
