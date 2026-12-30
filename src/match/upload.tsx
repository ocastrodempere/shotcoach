import { useEffect, useRef, useState } from 'react';
import { IconCheck, IconTheme, IconUpload, IconVideo } from './icons';
import { extractFrame, uploadMatch, type UploadConfig } from './api';

interface CalPoint {
  u: number;
  v: number;
}

const CAL_STEPS = [
  { key: 'rim', label: 'Centro del aro', hint: 'Pulsa el centro del aro en la imagen' },
  { key: 'rimEdge', label: 'Borde del aro', hint: 'Pulsa el borde exterior del aro' },
  { key: 'paintBL', label: 'Pintura: fondo izq.', hint: 'Esquina izquierda de la pintura en la línea de fondo' },
  { key: 'paintBR', label: 'Pintura: fondo der.', hint: 'Esquina derecha de la pintura en la línea de fondo' },
  { key: 'paintFL', label: 'Pintura: T.L. izq.', hint: 'Esquina izquierda de la pintura en la línea de tiros libres' },
  { key: 'paintFR', label: 'Pintura: T.L. der.', hint: 'Esquina derecha de la pintura en la línea de tiros libres' },
];

const MARK_COLORS = ['#ffb020', '#ffb020', '#7fb2e5', '#7fb2e5', '#7fb2e5', '#7fb2e5'];

function parseRoster(text: string): Array<{ number: number; name: string }> {
  const out: Array<{ number: number; name: string }> = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const m = line.match(/^(\d+)\s*[,;:.\-]?\s+(.+)$/);
    if (m) out.push({ number: parseInt(m[1], 10), name: m[2].trim() });
    else out.push({ number: 0, name: line });
  }
  return out;
}

function CalibCanvas({
  frame,
  points,
  onPick,
}: {
  frame: HTMLImageElement;
  points: CalPoint[];
  onPick: (u: number, v: number) => void;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  // Keyboard crosshair: arrows move it, Enter/Space marks the point (#23).
  const [cursor, setCursor] = useState({ u: 0.5, v: 0.5 });
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const draw = () => {
      const rect = canvas.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const W = Math.max(1, Math.round(rect.width));
      const H = Math.max(1, Math.round(rect.height));
      if (canvas.width !== Math.round(W * dpr) || canvas.height !== Math.round(H * dpr)) {
        canvas.width = Math.round(W * dpr);
        canvas.height = Math.round(H * dpr);
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, W, H);
      ctx.drawImage(frame, 0, 0, W, H);
      const P = points.map((p) => [p.u * W, p.v * H] as [number, number]);
      if (P.length >= 6) {
        ctx.beginPath();
        ctx.moveTo(P[2][0], P[2][1]);
        ctx.lineTo(P[3][0], P[3][1]);
        ctx.lineTo(P[5][0], P[5][1]);
        ctx.lineTo(P[4][0], P[4][1]);
        ctx.closePath();
        ctx.fillStyle = 'rgba(0,84,166,0.22)';
        ctx.fill();
        ctx.strokeStyle = '#8fc0f0';
        ctx.lineWidth = 2;
        ctx.stroke();
      } else if (P.length >= 4) {
        ctx.beginPath();
        ctx.moveTo(P[2][0], P[2][1]);
        ctx.lineTo(P[3][0], P[3][1]);
        ctx.strokeStyle = '#8fc0f0';
        ctx.lineWidth = 2;
        ctx.stroke();
      }
      if (P.length >= 2) {
        const r = Math.hypot(P[1][0] - P[0][0], P[1][1] - P[0][1]);
        ctx.beginPath();
        ctx.arc(P[0][0], P[0][1], r, 0, Math.PI * 2);
        ctx.strokeStyle = '#ffb020';
        ctx.lineWidth = 2;
        ctx.stroke();
      }
      // Crosshair for keyboard calibration
      const cx = cursor.u * W;
      const cy = cursor.v * H;
      ctx.beginPath();
      ctx.moveTo(cx - 12, cy);
      ctx.lineTo(cx + 12, cy);
      ctx.moveTo(cx, cy - 12);
      ctx.lineTo(cx, cy + 12);
      ctx.strokeStyle = 'rgba(255,255,255,0.9)';
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.beginPath();
      ctx.arc(cx, cy, 4, 0, Math.PI * 2);
      ctx.strokeStyle = '#ffb020';
      ctx.lineWidth = 2;
      ctx.stroke();
      points.forEach((p, i) => {
        const x = p.u * W;
        const y = p.v * H;
        ctx.beginPath();
        ctx.arc(x, y, 9, 0, Math.PI * 2);
        ctx.fillStyle = 'rgba(8,14,22,0.82)';
        ctx.fill();
        ctx.strokeStyle = MARK_COLORS[i] ?? '#fff';
        ctx.lineWidth = 2;
        ctx.stroke();
        ctx.fillStyle = '#fff';
        ctx.font = "700 11px 'Barlow Condensed', 'Barlow', system-ui, sans-serif";
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(String(i + 1), x, y + 0.5);
      });
    };
    draw();
    const ro = new ResizeObserver(draw);
    ro.observe(canvas);
    return () => ro.disconnect();
  }, [frame, points, cursor]);

  const step = 0.02;
  const move = (du: number, dv: number) =>
    setCursor((c) => ({
      u: Math.min(1, Math.max(0, c.u + du)),
      v: Math.min(1, Math.max(0, c.v + dv)),
    }));

  return (
    <canvas
      ref={ref}
      className="calib-canvas"
      tabIndex={0}
      role="application"
      style={{ aspectRatio: `${frame.naturalWidth} / ${frame.naturalHeight}` }}
      onClick={(e) => {
        const rect = e.currentTarget.getBoundingClientRect();
        const u = (e.clientX - rect.left) / rect.width;
        const v = (e.clientY - rect.top) / rect.height;
        setCursor({ u, v });
        onPick(u, v);
      }}
      onKeyDown={(e) => {
        const k = e.shiftKey ? step / 4 : step;
        if (e.key === 'ArrowLeft') move(-k, 0);
        else if (e.key === 'ArrowRight') move(k, 0);
        else if (e.key === 'ArrowUp') move(0, -k);
        else if (e.key === 'ArrowDown') move(0, k);
        else if (e.key === 'Enter' || e.key === ' ') onPick(cursor.u, cursor.v);
        else return;
        e.preventDefault();
      }}
      aria-label="Fotograma del vídeo para calibrar el aro y la pintura. Flechas para mover la cruz y Enter para marcar el punto."
    />
  );
}

export function UploadScreen({
  theme,
  onToggleTheme,
  onUploaded,
}: {
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  onUploaded: (job: { id: string; videoUrl: string; fileName: string }) => void;
}) {
  const [file, setFile] = useState<File | null>(null);
  const [videoUrl, setVideoUrl] = useState<string | null>(null);
  const [meta, setMeta] = useState<{ width: number; height: number; duration: number } | null>(null);
  const [frame, setFrame] = useState<HTMLImageElement | null>(null);
  const [points, setPoints] = useState<CalPoint[]>([]);
  const [drag, setDrag] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [sampleBusy, setSampleBusy] = useState(false);
  const [competition, setCompetition] = useState('');
  const [date, setDate] = useState(() => new Date().toISOString().slice(0, 10));
  const [venue, setVenue] = useState('');
  const [homeName, setHomeName] = useState('Local');
  const [homeShort, setHomeShort] = useState('LOC');
  const [awayName, setAwayName] = useState('Visitante');
  const [awayShort, setAwayShort] = useState('VIS');
  const [quarterSeconds, setQuarterSeconds] = useState('');
  const [attacking, setAttacking] = useState<'home' | 'away'>('home');
  const [switchHalf, setSwitchHalf] = useState(false);
  const [rosterHome, setRosterHome] = useState('');
  const [rosterAway, setRosterAway] = useState('');
  const [detector, setDetector] = useState<'auto' | 'hsv' | 'yolo' | 'dfine' | 'ballnet'>('auto');
  const [cameraMode, setCameraMode] = useState<'fixed' | 'tracking'>('fixed');
  const [refTime, setRefTime] = useState(0);
  const [stride, setStride] = useState(3);
  const [maxScanWidth, setMaxScanWidth] = useState(1280);
  const inputRef = useRef<HTMLInputElement>(null);
  const videoElRef = useRef<HTMLVideoElement | null>(null);

  useEffect(() => {
    return () => {
      if (videoUrl) URL.revokeObjectURL(videoUrl);
    };
  }, [videoUrl]);

  const seekTo = (t: number) => {
    const v = videoElRef.current;
    if (!v) return;
    const dur = v.duration || 0;
    const clamped = Math.max(0, Math.min(dur > 0 ? Math.max(0, dur - 0.05) : t, t));
    try {
      v.currentTime = clamped;
    } catch {
      /* noop */
    }
  };

  const changeCameraMode = (mode: 'fixed' | 'tracking') => {
    setCameraMode(mode);
    if (mode === 'tracking' && meta && meta.duration > 0) {
      const t = Math.min(5, Math.max(0, meta.duration * 0.1));
      setRefTime(t);
      seekTo(t);
      setPoints([]);
    }
  };

  const changeRefTime = (t: number) => {
    setRefTime(t);
    seekTo(t);
    setPoints([]);
  };

  const loadFile = (f: File) => {
    if (!f.type.startsWith('video/') && !/\.(mp4|mov|m4v|webm|avi|mkv)$/i.test(f.name)) {
      setError('El archivo debe ser un vídeo (.mp4, .mov, .m4v…).');
      return;
    }
    if (videoUrl) URL.revokeObjectURL(videoUrl);
    const url = URL.createObjectURL(f);
    setFile(f);
    setVideoUrl(url);
    setMeta(null);
    setFrame(null);
    setPoints([]);
    setError(null);
    const video = document.createElement('video');
    video.preload = 'auto';
    video.muted = true;
    video.playsInline = true;
    video.src = url;
    videoElRef.current = video;
    video.onloadedmetadata = () => {
      setMeta({ width: video.videoWidth, height: video.videoHeight, duration: video.duration || 0 });
      const t0 = cameraMode === 'tracking' ? Math.min(5, Math.max(0, (video.duration || 1) * 0.1)) : Math.min(0.5, Math.max(0, (video.duration || 1) * 0.1));
      if (cameraMode === 'tracking') setRefTime(t0);
      video.currentTime = t0;
    };
    video.onseeked = () => {
      const c = document.createElement('canvas');
      c.width = video.videoWidth;
      c.height = video.videoHeight;
      const ctx = c.getContext('2d');
      if (!ctx) return;
      ctx.drawImage(video, 0, 0);
      const img = new Image();
      img.onload = () => setFrame(img);
      img.src = c.toDataURL('image/jpeg', 0.9);
    };
    video.onerror = () => {
      void (async () => {
        try {
          const blob = await extractFrame(f);
          const frameUrl = URL.createObjectURL(blob);
          const img = new Image();
          img.onload = () => {
            setMeta({ width: img.naturalWidth, height: img.naturalHeight, duration: 0 });
            setFrame(img);
            URL.revokeObjectURL(frameUrl);
          };
          img.onerror = () => {
            URL.revokeObjectURL(frameUrl);
            setError('No se pudo leer el vídeo. Prueba con un MP4 H.264 o WebM.');
          };
          img.src = frameUrl;
        } catch {
          setError('No se pudo leer el vídeo. Prueba con un MP4 H.264 o WebM.');
        }
      })();
    };
  };

  const loadSample = async () => {
    setSampleBusy(true);
    setError(null);
    try {
      const res = await fetch('/sample/partido-ejemplo.json');
      if (!res.ok) throw new Error('No se encontró el partido de ejemplo');
      const sample = await res.json();
      const vid = await fetch(sample.video);
      if (!vid.ok) throw new Error('No se encontró el vídeo de ejemplo');
      const blob = await vid.blob();
      const f = new File([blob], 'partido-ejemplo.webm', { type: 'video/webm' });
      loadFile(f);
      const cfg = sample.config;
      setCompetition(cfg.competition || '');
      setDate(cfg.date || new Date().toISOString().slice(0, 10));
      setVenue(cfg.venue || '');
      setHomeName(cfg.teams?.home?.name || 'Local');
      setHomeShort(cfg.teams?.home?.short || 'LOC');
      setAwayName(cfg.teams?.away?.name || 'Visitante');
      setAwayShort(cfg.teams?.away?.short || 'VIS');
      setQuarterSeconds(cfg.quarterSeconds ? String(cfg.quarterSeconds) : '');
      setAttacking(cfg.attackingTeam === 'away' ? 'away' : 'home');
      setSwitchHalf(Boolean(cfg.switchAtHalf));
      setDetector(cfg.detector === 'hsv' ? 'hsv' : cfg.detector === 'yolo' ? 'yolo' : cfg.detector === 'dfine' ? 'dfine' : cfg.detector === 'ballnet' ? 'ballnet' : 'auto');
      const rosterText = (list: Array<{ number: number; name: string }> | undefined) =>
        (list || []).map((p) => (p.number ? `${p.number}, ${p.name}` : p.name)).join('\n');
      setRosterHome(rosterText(cfg.players?.home));
      setRosterAway(rosterText(cfg.players?.away));
      const r = cfg.rim;
      const pts: CalPoint[] = [
        { u: r.u, v: r.v },
        { u: r.u + r.radiusU, v: r.v },
        ...cfg.paint.map((p: number[]) => ({ u: p[0], v: p[1] })),
      ];
      setPoints(pts);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'No se pudo cargar el ejemplo');
    } finally {
      setSampleBusy(false);
    }
  };

  const pick = (u: number, v: number) => {
    if (points.length >= CAL_STEPS.length) return;
    setPoints((prev) => [...prev, { u: Math.min(1, Math.max(0, u)), v: Math.min(1, Math.max(0, v)) }]);
  };

  const undo = () => setPoints((prev) => prev.slice(0, -1));
  const resetCalib = () => setPoints([]);

  const submit = async () => {
    if (!file || !meta) {
      setError('Selecciona primero un vídeo del partido.');
      return;
    }
    if (points.length < CAL_STEPS.length) {
      setError('Completa la calibración: aro (centro y borde) y las 4 esquinas de la pintura.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const [rimC, rimE, pBL, pBR, pFL, pFR] = points;
      const radiusU = Math.hypot(rimE.u - rimC.u, (rimE.v - rimC.v) * (meta.height / meta.width));
      const qs = quarterSeconds.trim() ? Math.max(1, parseInt(quarterSeconds, 10) || 0) : 0;
      const config: UploadConfig = {
        rim: { u: rimC.u, v: rimC.v, radiusU: Math.max(0.002, radiusU) },
        paint: [
          [pBL.u, pBL.v],
          [pBR.u, pBR.v],
          [pFL.u, pFL.v],
          [pFR.u, pFR.v],
        ],
        teams: {
          home: { name: homeName.trim() || 'Local', short: (homeShort.trim() || 'LOC').slice(0, 4).toUpperCase() },
          away: { name: awayName.trim() || 'Visitante', short: (awayShort.trim() || 'VIS').slice(0, 4).toUpperCase() },
        },
        players: { home: parseRoster(rosterHome), away: parseRoster(rosterAway) },
        competition: competition.trim() || 'Partido',
        venue: venue.trim(),
        date,
        quarterSeconds: qs,
        attackingTeam: attacking,
        switchAtHalf: switchHalf,
        detector,
        cameraMode,
        refTime: cameraMode === 'tracking' ? refTime : undefined,
        stride: cameraMode === 'tracking' ? stride : 3,
        scanWidth: 960,
        maxScanWidth,
      };
      const res = await uploadMatch(file, config);
      onUploaded({ id: res.id, videoUrl: res.video_url, fileName: file.name });
    } catch (e) {
      setError(e instanceof Error ? e.message : 'No se pudo subir el vídeo');
      setBusy(false);
    }
  };

  const step = points.length;
  const activeStep = step < CAL_STEPS.length ? CAL_STEPS[step] : null;

  return (
    <div className="app">
      <header className="topbar">
        <div className="topbar-inner">
          <div className="brand">
            <><img className="brand-mark brand-mark-light" src="/brand/shotcoach-symbol-light.svg" alt="" width={30} height={30} /><img className="brand-mark brand-mark-dark" src="/brand/shotcoach-symbol.svg" alt="" aria-hidden="true" width={30} height={30} /></>
            <div>
              <p className="brand-name">ShotCoach</p>
              <p className="brand-sub">Análisis de partido</p>
            </div>
          </div>
          <div className="top-actions">
            <button
              type="button"
              className="btn btn-secondary btn-icon"
              onClick={onToggleTheme}
              aria-label={theme === 'dark' ? 'Cambiar a tema claro' : 'Cambiar a tema oscuro'}
              title={theme === 'dark' ? 'Tema claro' : 'Tema oscuro'}
            >
              <IconTheme width={16} height={16} />
            </button>
          </div>
        </div>
      </header>

      <main className="main">
        <div className="upload-head">
          <div>
            <h1>Sube el vídeo del partido</h1>
            <p>
              Cámara fija o móvil (PTZ que sigue la acción). Marca el aro y las 4 esquinas de la pintura en un
              fotograma; el resto lo hace el ordenador: detecta el balón, reconstruye cada vuelo en 3D y extrae tiros,
              zonas, parábolas, rachas, acciones y datos exportables.
            </p>
          </div>
        </div>
        <div className="steps-strip" aria-hidden="true">
          <span className={file ? 'on' : 'on'}><b>1</b> Vídeo</span>
          <span className={file && step < CAL_STEPS.length ? 'on' : file ? 'on' : ''}><b>2</b> Calibración</span>
          <span className={step >= CAL_STEPS.length ? 'on' : ''}><b>3</b> Datos del partido</span>
          <span><b>4</b> Análisis</span>
        </div>

        <div className="upload-grid">
          <div className="stack">
            {!file && (
              <label
                className={`dropzone${drag ? ' drag' : ''}`}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDrag(true);
                }}
                onDragLeave={() => setDrag(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setDrag(false);
                  const f = e.dataTransfer.files?.[0];
                  if (f) loadFile(f);
                }}
              >
                <input
                  ref={inputRef}
                  type="file"
                  accept="video/*,.mp4,.mov,.m4v,.webm"
                  onChange={(e) => {
                    const f = e.target.files?.[0];
                    if (f) loadFile(f);
                  }}
                />
                <IconUpload width={26} height={26} />
                <b>Arrastra aquí el vídeo del partido</b>
                <span className="muted small">o pulsa para elegirlo. MP4, MOV o M4V. Cámara fija o móvil (PTZ).</span>
              </label>
            )}

            {file && frame && (
              <div className="card">
                <div className="card-head">
                  <h3>Calibra el aro y la pintura</h3>
                  <span className="muted small">
                    {meta ? `${meta.width} × ${meta.height}${meta.duration ? `, ${Math.round(meta.duration)} s` : ''}` : ''}
                  </span>
                </div>
                {cameraMode === 'tracking' && (
                  <div className="ref-frame">
                    <label className="field">
                      Fotograma de referencia (donde se vea la pintura)
                      <input
                        type="range"
                        min={0}
                        max={Math.max(0.1, (meta?.duration || 1) - 0.1)}
                        step={0.1}
                        value={refTime}
                        onChange={(e) => changeRefTime(Number(e.target.value))}
                        aria-label="Segundo del fotograma de referencia"
                      />
                    </label>
                    <span className="muted small tabular">
                      {refTime.toFixed(1).replace('.', ',')} s · calibra el aro y la pintura sobre este fotograma; la
                      cámara se sigue a partir de él.
                    </span>
                  </div>
                )}
                <div className="calib-wrap">
                  <CalibCanvas frame={frame} points={points} onPick={pick} />
                  <div className="calib-badge">
                    {activeStep ? `${step + 1}/6 · ${activeStep.hint}` : 'Calibración completa'}
                  </div>
                </div>
                <ol className="calib-steps">
                  {CAL_STEPS.map((s, i) => (
                    <li key={s.key} className={i < step ? 'done' : i === step ? 'active' : ''}>
                      <span className="step-dot">{i < step ? <IconCheck width={11} height={11} /> : i + 1}</span>
                      {s.label}
                    </li>
                  ))}
                </ol>
                <div className="calib-actions">
                  <button type="button" className="btn btn-secondary btn-sm" onClick={undo} disabled={step === 0}>
                    Deshacer
                  </button>
                  <button type="button" className="btn btn-ghost btn-sm" onClick={resetCalib} disabled={step === 0}>
                    Reiniciar puntos
                  </button>
                  <span className="spacer" />
                  <button type="button" className="btn btn-ghost btn-sm" onClick={() => inputRef.current?.click()}>
                    Cambiar vídeo
                  </button>
                  <input
                    ref={inputRef}
                    type="file"
                    accept="video/*,.mp4,.mov,.m4v,.webm"
                    style={{ display: 'none' }}
                    onChange={(e) => {
                      const f = e.target.files?.[0];
                      if (f) loadFile(f);
                    }}
                  />
                </div>
              </div>
            )}

            {!file && (
              <div className="sample-card">
                <div className="grow">
                  <b>¿No tienes un vídeo a mano?</b>
                  <div className="muted small">
                    Carga un partido de ejemplo (24 s, cámara elevada, 8 tiros: triples, pintura, fallos y un aire) con
                    la calibración ya marcada.
                  </div>
                </div>
                <button type="button" className="btn btn-secondary" onClick={loadSample} disabled={sampleBusy}>
                  <IconVideo width={15} height={15} /> {sampleBusy ? 'Cargando…' : 'Cargar partido de ejemplo'}
                </button>
              </div>
            )}
          </div>

          <div className="stack">
            <div className="card">
              <div className="form-section">
                <h3>Datos del partido</h3>
                <div className="form-grid">
                  <label className="field">
                    Competición
                    <input value={competition} onChange={(e) => setCompetition(e.target.value)} placeholder="Liga EBA, amistoso…" />
                  </label>
                  <label className="field">
                    Fecha
                    <input type="date" value={date} onChange={(e) => setDate(e.target.value)} />
                  </label>
                  <label className="field">
                    Pabellón
                    <input value={venue} onChange={(e) => setVenue(e.target.value)} placeholder="Nombre del pabellón" />
                  </label>
                  <label className="field">
                    Cámara
                    <select value={cameraMode} onChange={(e) => changeCameraMode(e.target.value as 'fixed' | 'tracking')}>
                      <option value="fixed">Fija (un aro visible)</option>
                      <option value="tracking">Móvil PTZ (sigue la acción)</option>
                    </select>
                    <span className="hint">
                      Con cámara móvil se sigue el encuadre por homografía sobre el parqué y se detectan acciones
                      (ataques, bloqueos, saques de banda y de fondo…).
                    </span>
                  </label>
                  <label className="field">
                    Detector de balón
                    <select value={detector} onChange={(e) => setDetector(e.target.value as typeof detector)}>
                      <option value="auto">Automático ({cameraMode === 'tracking' ? 'D-FINE si está instalado' : 'YOLO si está instalado'})</option>
                      <option value="ballnet">Balón PTZ (entrenado con esta cámara)</option>
                      <option value="dfine">D-FINE baloncesto (balón, aro y persona)</option>
                      <option value="hsv">Color HSV (vídeos sintéticos o fondos limpios)</option>
                      <option value="yolo">YOLOv8n ONNX</option>
                    </select>
                    <span className="hint">
                      El modelo PTZ necesita data/models/ballnet-ptz.onnx; D-FINE, data/models/dfine-s-ball-fp16.onnx; YOLO, data/models/yolov8n.onnx.
                    </span>
                  </label>
                  <label className="field">
                    Calidad de análisis
                    <select value={maxScanWidth} onChange={(e) => setMaxScanWidth(Number(e.target.value))}>
                      <option value={1920}>Alta (hasta 1080p)</option>
                      <option value={1280}>Equilibrada (hasta 720p)</option>
                      <option value={960}>Rápida (hasta 540p)</option>
                      <option value={640}>Muy rápida (hasta 360p)</option>
                    </select>
                    <span className="hint">
                      Si el vídeo supera este ancho, se reduce automáticamente para analizarlo. El vídeo original se
                      conserva para los clips y la revisión.
                    </span>
                  </label>
                  {cameraMode === 'tracking' && (
                    <label className="field">
                      Velocidad de análisis
                      <select value={stride} onChange={(e) => setStride(Number(e.target.value))}>
                        <option value={3}>Equilibrada (1 de cada 3 fotogramas)</option>
                        <option value={5}>Rápida (1 de cada 5)</option>
                        <option value={8}>Muy rápida (1 de cada 8)</option>
                      </select>
                      <span className="hint">
                        Con cámara móvil el detector analiza cada fotograma muestreado; más rápido = menos muestras y
                        menos precisión en vuelos cortos.
                      </span>
                    </label>
                  )}
                </div>
              </div>

              <div className="form-section">
                <h3>Equipos</h3>
                <div className="form-grid">
                  <label className="field">
                    Local
                    <input value={homeName} onChange={(e) => setHomeName(e.target.value)} />
                  </label>
                  <label className="field">
                    Siglas local
                    <input value={homeShort} onChange={(e) => setHomeShort(e.target.value)} maxLength={4} />
                  </label>
                  <label className="field">
                    Visitante
                    <input value={awayName} onChange={(e) => setAwayName(e.target.value)} />
                  </label>
                  <label className="field">
                    Siglas visitante
                    <input value={awayShort} onChange={(e) => setAwayShort(e.target.value)} maxLength={4} />
                  </label>
                </div>
                <div className="form-grid" style={{ marginTop: 10 }}>
                  <label className="field">
                    Equipo que ataca el aro visible
                    <select value={attacking} onChange={(e) => setAttacking(e.target.value as 'home' | 'away')}>
                      <option value="home">{homeName || 'Local'}</option>
                      <option value="away">{awayName || 'Visitante'}</option>
                    </select>
                  </label>
                  <label className="field">
                    Duración del cuarto (s)
                    <input
                      type="number"
                      min={1}
                      value={quarterSeconds}
                      onChange={(e) => setQuarterSeconds(e.target.value)}
                      placeholder="Auto (según el vídeo)"
                    />
                    <span className="hint">Vacío = reparte la duración del vídeo en 4 cuartos. Un partido FIBA son 600 s.</span>
                  </label>
                </div>
                <label className="check-row">
                  <input type="checkbox" checked={switchHalf} onChange={(e) => setSwitchHalf(e.target.checked)} />
                  Los equipos cambian de aro al descanso (mitad del vídeo)
                </label>
              </div>

              <div className="form-section">
                <h3>Jugadores (opcional)</h3>
                <div className="form-grid">
                  <label className="field">
                    Plantilla local
                    <textarea
                      value={rosterHome}
                      onChange={(e) => setRosterHome(e.target.value)}
                      placeholder={'7, Juan Pérez\n10, Marc Soler\n23, Ale Ruiz'}
                    />
                    <span className="hint">Una línea por jugador: dorsal, nombre.</span>
                  </label>
                  <label className="field">
                    Plantilla visitante
                    <textarea
                      value={rosterAway}
                      onChange={(e) => setRosterAway(e.target.value)}
                      placeholder={'4, Pau Vidal\n9, Sergi Mas'}
                    />
                    <span className="hint">Los tiros quedan como «Sin asignar» hasta que los asignes en la revisión.</span>
                  </label>
                </div>
              </div>

              {error && (
                <div className="error-box" role="alert" style={{ marginTop: 12 }}>
                  {error}
                </div>
              )}

              <div className="calib-actions" style={{ marginTop: 16 }}>
                <button type="button" className="btn btn-primary" onClick={submit} disabled={busy || !file || step < CAL_STEPS.length}>
                  <IconUpload width={15} height={15} /> {busy ? 'Subiendo…' : 'Analizar partido'}
                </button>
                <span className="muted small">
                  {!file
                    ? 'Selecciona un vídeo para empezar.'
                    : step < CAL_STEPS.length
                      ? `Faltan ${CAL_STEPS.length - step} puntos de calibración.`
                      : 'Calibración lista. El análisis se ejecuta en el ordenador local.'}
                </span>
              </div>
            </div>
          </div>
        </div>
      </main>

      <footer className="footer">
        <span>ShotCoach, análisis de partido</span>
        <span>Procesado local, sin subir el vídeo a la nube.</span>
      </footer>
    </div>
  );
}
