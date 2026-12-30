import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ACTION_KIND_LABELS,
  MISS_LABELS,
  ZONE_LABELS,
  computeBothTeamStats,
  computeStreaks,
  formatClock,
  formatMatchTime,
  isShot,
  type MatchEvent,
  type ShotEvent,
  type Side,
} from './analytics';
import { getJob, getMatch, type JobStatus, type MatchDataset } from './api';
import { Court3D, Shot3DView } from './court3d';
import {
  IconBall,
  IconCheck,
  IconCopy,
  IconDatabase,
  IconDownload,
  IconEye,
  IconFlame,
  IconList,
  IconMap,
  IconNext,
  IconPause,
  IconPercent,
  IconPlay,
  IconPrev,
  IconReset,
  IconTheme,
  IconUpload,
  IconVideo,
} from './icons';
import { ReviewModal } from './review';
import { DataTab, MapTab, PIPELINE, PlaysTab, StatsTab, StreaksTab } from './tabs';
import {
  Chip,
  EVENTS,
  MATCH,
  Modal,
  Segmented,
  TeamDot,
  downloadBytes,
  downloadText,
  playerName,
  setMatchData,
  teamName,
  teamShort,
  type ExportItem,
} from './ui';
import { UploadScreen } from './upload';

const TABS = [
  { id: 'partido', label: 'Partido', icon: <IconBall width={15} height={15} /> },
  { id: 'mapa', label: 'Mapa de tiro', icon: <IconMap width={15} height={15} /> },
  { id: 'porcentajes', label: 'Porcentajes', icon: <IconPercent width={15} height={15} /> },
  { id: 'rachas', label: 'Rachas', icon: <IconFlame width={15} height={15} /> },
  { id: 'jugadas', label: 'Jugadas', icon: <IconList width={15} height={15} /> },
  { id: 'datos', label: 'Datos', icon: <IconDatabase width={15} height={15} /> },
] as const;
type TabId = (typeof TABS)[number]['id'];

const STAGE_IDS = ['scan', 'flights', 'shots', 'metrics', 'write'];

interface AnimState {
  index: number;
  startWall: number;
  durationMs: number;
  pauseMs: number;
}

function shortEvent(ev: MatchEvent): string {
  if (ev.type === 'shot') {
    const p = playerName(ev.player);
    const made = ev.outcome === 'made';
    if (ev.shotType === 'FT') return `${p} ${made ? 'anota' : 'falla'} tiro libre`;
    const kind = ev.shotType === '3P' ? 'triple' : 'T2';
    return `${p} ${made ? `anota ${kind}` : `falla ${kind}`}`;
  }
  if (ev.type === 'rebound') return `Rebote ${ev.offDef === 'off' ? 'of.' : 'def.'} de ${playerName(ev.player)}`;
  if (ev.type === 'turnover') return `Pérdida de ${playerName(ev.player)}`;
  if (ev.type === 'foul') return `Falta de ${playerName(ev.player)}`;
  if (ev.type === 'timeout') return `Tiempo muerto ${teamShort(ev.team)}`;
  if (ev.type === 'sub') return `Cambio ${teamShort(ev.team)}`;
  if (ev.type === 'action') return ev.detail || ACTION_KIND_LABELS[ev.kind] || 'Acción';
  return ev.label;
}

function bannerText(ev: MatchEvent): string {
  if (ev.type === 'shot') {
    const kind = ev.shotType === 'FT' ? 'tiro libre' : ev.shotType === '3P' ? 'triple' : 'canasta de 2';
    return `${playerName(ev.player)}, ${kind} ${ev.outcome === 'made' ? `anotado (+${ev.points})` : 'fallado'}`;
  }
  return shortEvent(ev);
}

function Scoreboard({
  score,
  q,
  clock,
  playing,
  finished,
  cursor,
}: {
  score: { home: number; away: number };
  q: number;
  clock: number;
  playing: boolean;
  finished: boolean;
  cursor: number;
}) {
  const status = finished ? 'Final' : playing ? 'En juego' : cursor < 0 ? 'Listo' : 'Pausa';
  return (
    <div className="scorebar">
      <div className="team-block home">
        <div className="team-name"><TeamDot side="home" size={9} /> {teamName('home')}</div>
        <div className="team-sub">Local, {teamShort('home')}</div>
      </div>
      <div className="score-center">
        <div className="score-line">
          <span className="score-num home">{score.home}</span>
          <span className="score-sep">–</span>
          <span className="score-num away">{score.away}</span>
        </div>
        <div className="score-meta">
          <span className="score-clock">Q{q} {formatClock(clock)}</span>
          <span className={`score-status${finished ? '' : playing ? ' live' : ''}`}>{status}</span>
        </div>
      </div>
      <div className="team-block away">
        <div className="team-name">{teamName('away')} <TeamDot side="away" size={9} /></div>
        <div className="team-sub">Visitante, {teamShort('away')}</div>
      </div>
    </div>
  );
}

function Timeline({ t, totalT, onScrub, shots }: { t: number; totalT: number; onScrub: (t: number) => void; shots: ShotEvent[] }) {
  const ref = useRef<HTMLDivElement>(null);
  const dragRef = useRef(false);
  const posFromEvent = (clientX: number) => {
    const rect = ref.current!.getBoundingClientRect();
    const x = Math.min(rect.width, Math.max(0, clientX - rect.left));
    return (x / rect.width) * totalT;
  };
  return (
    <div
      ref={ref}
      className="timeline"
      role="slider"
      tabIndex={0}
      aria-label="Línea temporal del partido"
      aria-valuemin={0}
      aria-valuemax={totalT}
      aria-valuenow={Math.round(t)}
      aria-valuetext={formatMatchTime(t)}
      onPointerDown={(e) => {
        try {
          e.currentTarget.setPointerCapture(e.pointerId);
        } catch {
          /* synthetic pointer events have no active pointer to capture */
        }
        dragRef.current = true;
        onScrub(posFromEvent(e.clientX));
      }}
      onPointerMove={(e) => {
        if (dragRef.current) onScrub(posFromEvent(e.clientX));
      }}
      onPointerUp={(e) => {
        dragRef.current = false;
        try {
          e.currentTarget.releasePointerCapture(e.pointerId);
        } catch {
          /* noop */
        }
      }}
      onPointerCancel={() => {
        dragRef.current = false;
      }}
      onKeyDown={(e) => {
        if (e.key === 'ArrowLeft') {
          e.preventDefault();
          onScrub(Math.max(0, t - 15));
        } else if (e.key === 'ArrowRight') {
          e.preventDefault();
          onScrub(Math.min(totalT, t + 15));
        } else if (e.key === 'Home') {
          e.preventDefault();
          onScrub(0);
        } else if (e.key === 'End') {
          e.preventDefault();
          onScrub(totalT);
        }
      }}
    >
      <div className="timeline-track">
        <div className="timeline-fill" style={{ width: `${(t / totalT) * 100}%` }} />
        {[1, 2, 3].map((q) => (
          <span key={q} className="timeline-q" style={{ left: `${(q / 4) * 100}%` }} />
        ))}
        {shots.map((s) => (
          <span
            key={s.id}
            className={`timeline-tick ${s.outcome}`}
            style={{ left: `${(s.t / totalT) * 100}%` }}
          />
        ))}
        <span className="timeline-thumb" style={{ left: `${(t / totalT) * 100}%` }} />
      </div>
      <div className="timeline-marks">
        <span>Q1</span>
        <span>Q2</span>
        <span>Q3</span>
        <span>Q4</span>
      </div>
    </div>
  );
}

function ShotDetail({
  shot,
  animStart,
  animDuration,
  onEdit,
}: {
  shot: ShotEvent | null;
  animStart: number | null;
  animDuration: number | null;
  onEdit?: (id: string) => void;
}) {
  if (!shot) {
    return (
      <div className="card hint-card">
        <IconBall />
        <div>
          <b>Aún no hay ningún tiro seleccionado</b>
          <p className="muted small">Pulsa play para revivir el partido tiro a tiro o elige una jugada en «Jugadas».</p>
        </div>
      </div>
    );
  }
  const made = shot.outcome === 'made';
  return (
    <div className="card detail-card side-detail">
      <div className="detail-left">
        <div className="detail-head">
          <div>
            <div className="detail-title">
              {playerName(shot.player)} <span className="muted">({teamShort(shot.team)})</span>
            </div>
            <div className="detail-sub">
              Q{shot.q} {formatClock(shot.clock)},{' '}
              {shot.shotType === 'FT'
                ? 'tiro libre'
                : `${shot.shotType === '3P' ? 'triple' : 'canasta de 2'}, ${ZONE_LABELS[shot.zone]}`}
            </div>
          </div>
          <div className="detail-actions">
            <Chip tone={made ? 'made' : 'miss'}>{made ? `Anotado +${shot.points}` : 'Fallado'}</Chip>
            {onEdit && (
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onEdit(shot.id)}>
                Editar tiro
              </button>
            )}
          </div>
        </div>
        <Shot3DView shot={shot} animStart={animStart} animDuration={animDuration} />
      </div>
      <div className="detail-right">
        <div className="metric-grid">
          <div className="metric"><span>Distancia</span><b>{shot.distanceM.toFixed(1).replace('.', ',')} m</b></div>
          <div className="metric"><span>Ángulo de entrada</span><b>{shot.parabola.entryAngleDeg.toFixed(1).replace('.', ',')}°</b></div>
          <div className="metric"><span>Apex</span><b>{shot.parabola.apexHeightM.toFixed(2).replace('.', ',')} m</b></div>
          <div className="metric"><span>Salida</span><b>{shot.parabola.releaseHeightM.toFixed(2).replace('.', ',')} m</b></div>
          <div className="metric"><span>Tiempo de vuelo</span><b>{shot.parabola.flightTimeS.toFixed(2).replace('.', ',')} s</b></div>
          <div className="metric">
            <span>Tipo de arco</span>
            <b>{shot.parabola.arcType === 'high' ? 'Alto' : shot.parabola.arcType === 'normal' ? 'Normal' : 'Plano'}</b>
          </div>
          <div className="metric"><span>xFG del tiro</span><b>{Math.round(shot.parabola.xfg * 100)}%</b></div>
          <div className="metric"><span>Tipo de jugada</span><b>{shot.playType}</b></div>
        </div>
        <div className="detail-tags">
          {shot.assistedBy && <Chip tone="brand">Asist. {playerName(shot.assistedBy)}</Chip>}
          {shot.blockedBy && <Chip tone="miss">Tapón {playerName(shot.blockedBy)}</Chip>}
          {!made && shot.missType && <Chip tone="miss">{MISS_LABELS[shot.missType] ?? shot.missType}</Chip>}
          {shot.andOne && <Chip tone="gold">Y adicional</Chip>}
          {shot.flags.fastBreak && <Chip>Transición</Chip>}
          {shot.flags.secondChance && <Chip>2ª oportunidad</Chip>}
          {shot.flags.offTurnover && <Chip>Tras pérdida</Chip>}
          {shot.flags.clutch && <Chip tone="brand">Clutch</Chip>}
          <Chip>Reloj posesión {shot.shotClock.toFixed(0)} s</Chip>
        </div>
      </div>
    </div>
  );
}

function LiveStats({ stats }: { stats: ReturnType<typeof computeBothTeamStats> }) {
  const rows = [
    { label: 'Puntos', h: String(stats.home.points), a: String(stats.away.points) },
    { label: 'TC%', h: fmt(stats.home.fg.pct), a: fmt(stats.away.fg.pct) },
    { label: 'T2%', h: fmt(stats.home.two.pct), a: fmt(stats.away.two.pct) },
    { label: 'T3%', h: fmt(stats.home.three.pct), a: fmt(stats.away.three.pct) },
    { label: 'TL%', h: fmt(stats.home.ft.pct), a: fmt(stats.away.ft.pct) },
    { label: 'Rebotes', h: String(stats.home.rebounds.total), a: String(stats.away.rebounds.total) },
    { label: 'Asistencias', h: String(stats.home.assists), a: String(stats.away.assists) },
    { label: 'Pérdidas', h: String(stats.home.turnovers), a: String(stats.away.turnovers) },
  ];
  return (
    <div className="card pad side-card">
      <div className="card-head">
        <h3>Estadísticas en directo</h3>
        <span className="muted small">hasta la jugada actual</span>
      </div>
      <div className="live-head">
        <span className="home-val">{teamShort('home')}</span>
        <span />
        <span className="away-val">{teamShort('away')}</span>
      </div>
      {rows.map((r) => (
        <div key={r.label} className="live-row">
          <b className="home-val">{r.h}</b>
          <span>{r.label}</span>
          <b className="away-val">{r.a}</b>
        </div>
      ))}
    </div>
  );
}

function fmt(v: number | null): string {
  return v == null ? '–' : `${Math.round(v)}%`;
}

function StreakPanel({
  streaks,
  cursor,
  lastScoringIdx,
}: {
  streaks: ReturnType<typeof computeStreaks>;
  cursor: number;
  lastScoringIdx: number;
}) {
  const lastRun = streaks.runs[streaks.runs.length - 1];
  const active = lastRun && lastRun.points >= 2 && cursor - lastScoringIdx <= 2 ? lastRun : null;
  const bestHome = streaks.teamMakeStreaks.home;
  const bestAway = streaks.teamMakeStreaks.away;
  return (
    <div className="card pad side-card">
      <div className="card-head">
        <h3>Rachas</h3>
      </div>
      {active ? (
        <div className="active-run">
          <div
            className="active-run-score"
            style={{ color: active.team === 'home' ? 'var(--home)' : 'var(--away)' }}
          >
            {active.points}-0
          </div>
          <div>
            <b>{teamName(active.team)}</b>
            <div className="muted small">
              {active.scorers.map((s) => `${playerName(s.playerId)} ${s.points}`).join(', ')}
            </div>
          </div>
        </div>
      ) : (
        <p className="muted small">Sin racha activa en este punto del partido.</p>
      )}
      <div className="mini-list">
        {bestHome && (
          <div className="mini-row">
            <Chip tone="home">{teamShort('home')}</Chip>
            <span>Mejor racha de aciertos: <b>{bestHome.count} {bestHome.count === 1 ? 'seguida' : 'seguidas'}</b> (Q{bestHome.q})</span>
          </div>
        )}
        {bestAway && (
          <div className="mini-row">
            <Chip tone="away">{teamShort('away')}</Chip>
            <span>Mejor racha de aciertos: <b>{bestAway.count} {bestAway.count === 1 ? 'seguida' : 'seguidas'}</b> (Q{bestAway.q})</span>
          </div>
        )}
        <div className="mini-row">
          <Chip>Liderato</Chip>
          <span><b>{streaks.leadChanges.length}</b> cambios, <b>{streaks.ties}</b> empates</span>
        </div>
      </div>
    </div>
  );
}

function MiniFeed({ upTo, onPlayEvent }: { upTo: MatchEvent[]; onPlayEvent: (id: string) => void }) {
  const last = upTo.slice(-6).reverse();
  return (
    <div className="card pad side-card">
      <div className="card-head">
        <h3>Últimas jugadas</h3>
      </div>
      {last.length === 0 && <p className="muted small">Pulsa play para empezar el replay.</p>}
      <div className="feed-list">
        {last.map((ev) => (
          <button key={ev.id} type="button" className="feed-item" onClick={() => onPlayEvent(ev.id)}>
            <span className="feed-clock">{formatClock(ev.clock)}</span>
            {ev.type !== 'period' && <TeamDot side={ev.team} />}
            <span className="feed-text">{shortEvent(ev)}</span>
            <span className="feed-score">{ev.scoreAfter.home}–{ev.scoreAfter.away}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

function ExportModal({ item, onClose }: { item: ExportItem; onClose: () => void }) {
  const [copied, setCopied] = useState(false);
  const [dlError, setDlError] = useState(false);
  const preview =
    item.content.length > 14000
      ? `${item.content.slice(0, 14000)}\n… (vista previa recortada; descarga el archivo para verlo completo)`
      : item.content;
  const pdfUrl = useMemo(() => {
    if (!item.bytes) return null;
    const copy = new Uint8Array(item.bytes.byteLength);
    copy.set(item.bytes);
    return URL.createObjectURL(new Blob([copy], { type: item.mime }));
  }, [item]);
  useEffect(() => {
    return () => {
      if (pdfUrl) URL.revokeObjectURL(pdfUrl);
    };
  }, [pdfUrl]);
  const selectPreview = () => {
    const el = document.getElementById('export-pre');
    if (el) {
      const range = document.createRange();
      range.selectNodeContents(el);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    }
  };
  const copy = async () => {
    if (location.protocol === 'about:' || !navigator.clipboard) {
      selectPreview();
      return;
    }
    try {
      await navigator.clipboard.writeText(item.content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      selectPreview();
    }
  };
  const download = () => {
    const ok = item.bytes
      ? downloadBytes(item.filename, item.bytes, item.mime)
      : downloadText(item.filename, item.content, item.mime);
    setDlError(!ok);
  };
  return (
    <Modal title={`${item.title} (${item.format})`} onClose={onClose} wide>
      <p className="muted small">{item.desc}</p>
      <div className="export-modal-actions">
        {!item.bytes && (
          <button type="button" className="btn btn-secondary btn-sm" onClick={copy}>
            <IconCopy width={14} height={14} /> {copied ? 'Copiado' : 'Copiar'}
          </button>
        )}
        {pdfUrl && (
          <a className="btn btn-secondary btn-sm" href={pdfUrl} target="_blank" rel="noreferrer">
            <IconEye width={14} height={14} /> Abrir en pestaña
          </a>
        )}
        <button type="button" className="btn btn-primary btn-sm" onClick={download}>
          <IconDownload width={14} height={14} /> Descargar {item.filename}
        </button>
      </div>
      {dlError && (
        <p className="bad small" role="alert">
          No se pudo descargar el archivo. Prueba a copiar el contenido.
        </p>
      )}
      {pdfUrl ? (
        <>
          <div className="pdf-summary">
            <span><b>{item.filename}</b></span>
            <span>{item.format} · {Math.max(1, Math.round(item.bytes!.byteLength / 1024))} KB</span>
            <span>{item.id === 'pdf' ? 'Incluye portada, marcador por cuartos, comparativa, zonas, mejores jugadores, listado de tiros y notas.' : 'Incluye las acciones filtradas con cuarto, reloj, equipo, jugador, tipo, zona, resultado y anotación.'}</span>
          </div>
          <iframe className="pdf-preview" src={pdfUrl} title={`Vista previa de ${item.title}`} />
        </>
      ) : (
        <pre className="pre" id="export-pre" tabIndex={0}>{preview}</pre>
      )}
    </Modal>
  );
}

function OriginalVideoModal({
  videoUrl,
  fileName,
  meta,
  onClose,
}: {
  videoUrl: string;
  fileName: string;
  meta: MatchDataset['meta'];
  onClose: () => void;
}) {
  return (
    <Modal title="Vídeo original" onClose={onClose} wide>
      <video className="video-original" src={videoUrl} controls playsInline preload="metadata" />
      <div className="video-result" style={{ marginTop: 10 }}>
        <div className="video-result-grid">
          <div><span className="muted small">Resolución</span><b>{meta.video.width} × {meta.video.height}</b></div>
          <div><span className="muted small">Fotogramas por segundo</span><b>{meta.video.fps.toFixed(0)} fps</b></div>
          <div><span className="muted small">Duración</span><b>{Math.round(meta.video.durationS)} s</b></div>
          <div><span className="muted small">Detector</span><b>{meta.detector}</b></div>
        </div>
        <div className="calib-actions">
          <span className="muted small">{fileName}</span>
          <span className="spacer" />
          <a className="btn btn-secondary btn-sm" href={videoUrl} download={fileName}>
            <IconDownload width={14} height={14} /> Descargar vídeo
          </a>
        </div>
      </div>
    </Modal>
  );
}

function ProcessingScreen({
  job,
  status,
  error,
  notice,
  theme,
  onToggleTheme,
  onCancel,
}: {
  job: { id: string; fileName: string };
  status: JobStatus | null;
  error: string | null;
  notice?: string | null;
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  onCancel: () => void;
}) {
  const failed = Boolean(error) || status?.status === 'error';
  const stageIdx = status ? STAGE_IDS.indexOf(status.stage) : -1;
  const progress = failed ? 0 : Math.round(status?.progress ?? 0);
  const detail = failed ? error || status?.error || status?.detail || 'El análisis falló' : status?.detail || 'En cola';
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    if (failed) return;
    const start = Date.now();
    const id = setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(id);
  }, [failed]);
  const fmtElapsed = (sec: number) => `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, '0')}`;
  const eta = progress > 0 && progress < 100 ? Math.round((elapsed * (100 - progress)) / progress) : null;
  const shotsSeen = status?.shots ?? 0;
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
        <div className="card pad processing-card">
          <div className="card-head">
            <h3>Analizando el partido</h3>
            <span className="muted small">{failed ? 'Error' : status?.status === 'queued' ? 'En cola' : 'Procesando'}</span>
          </div>
          <div className="processing-file">
            <div className="video-file-icon"><IconVideo width={20} height={20} /></div>
            <div className="grow">
              <b>{job.fileName}</b>
              <span className="muted small">Detección del balón, vuelos, reconstrucción 3D y métricas</span>
            </div>
            {failed ? <Chip tone="miss">Error</Chip> : <span className="muted small">{detail}</span>}
          </div>
          <div className="processing-progress">
            <span className="pct">{progress}%</span>
            <span className="muted small">{detail}</span>
          </div>
          <div className="progress" aria-hidden="true"><i style={{ width: `${progress}%` }} /></div>
          <div className="processing-meta">
            <span className="muted small">Tiempo {fmtElapsed(elapsed)}</span>
            {eta != null && <span className="muted small">Restante aprox. {fmtElapsed(eta)}</span>}
            {shotsSeen > 0 && <span className="muted small">{shotsSeen} tiros detectados</span>}
          </div>
          {notice && !failed && (
            <p className="muted small processing-note" role="status">
              {notice}
            </p>
          )}
          {!failed && (
            <p className="muted small processing-note">
              Los resultados parciales se abrirán automáticamente en cuanto se detecten los primeros tiros; podrás
              trabajar con ellos mientras el análisis continúa. Los vídeos largos o de mucha calidad se reducen
              automáticamente para analizarlos antes (el vídeo original se conserva para los clips y la revisión).
            </p>
          )}
          <ol className="pipeline-run">
            {PIPELINE.map((s, i) => {
              const state = failed
                ? i < stageIdx
                  ? 'done'
                  : i === stageIdx
                    ? 'active'
                    : 'pending'
                : stageIdx < 0
                  ? 'pending'
                  : i < stageIdx
                    ? 'done'
                    : i === stageIdx
                      ? 'active'
                      : 'pending';
              return (
                <li key={s.title} className={`stage ${state}`}>
                  <span className="stage-dot">
                    {state === 'done' ? <IconCheck width={13} height={13} /> : state === 'active' ? <span className="spinner" /> : i + 1}
                  </span>
                  <span>
                    <b>{s.title}</b>
                    <span className="muted small block">{s.desc}</span>
                  </span>
                </li>
              );
            })}
          </ol>
          {failed && (
            <div className="error-box" role="alert" style={{ marginTop: 12 }}>
              {detail}
            </div>
          )}
          <div className="calib-actions" style={{ marginTop: 16 }}>
            <button type="button" className="btn btn-secondary" onClick={onCancel}>
              {failed ? 'Volver a subir el vídeo' : 'Cancelar y subir otro vídeo'}
            </button>
            {!failed && (
              <span className="muted small">El análisis se ejecuta en el servidor local; puedes dejarlo en segundo plano.</span>
            )}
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

function ResultsApp({
  dataset,
  videoUrl,
  jobId,
  processing,
  tab,
  onTabChange,
  theme,
  onToggleTheme,
  onNewMatch,
  onReview,
  onEditShot,
  onVideo,
}: {
  dataset: MatchDataset;
  videoUrl: string;
  jobId: string;
  processing?: { status: JobStatus | null; error?: string | null; notice?: string | null } | null;
  tab: TabId;
  onTabChange: (id: TabId) => void;
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  onNewMatch: () => void;
  onReview: () => void;
  onEditShot: (id: string) => void;
  onVideo: () => void;
}) {
  const replayEvents = useMemo(() => EVENTS.filter((e) => e.type !== 'sub' && e.type !== 'period' && e.type !== 'action'), [dataset]);
  const allShots = useMemo(() => EVENTS.filter(isShot), [dataset]);
  const totalT = MATCH.quarters * MATCH.quarterSeconds;
  const canEdit = !processing;

  const [focus, setFocus] = useState<'all' | Side>('all');
  const [cursor, setCursor] = useState(-1);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(2);
  const [anim, setAnim] = useState<AnimState | null>(null);
  const [pauseAfter, setPauseAfter] = useState<number | null>(null);
  const [dotAppear, setDotAppear] = useState<Map<string, number>>(() => new Map());
  const [exportItem, setExportItem] = useState<ExportItem | null>(null);

  const stateRef = useRef({ cursor, anim, speed, pauseAfter, playing });
  stateRef.current = { cursor, anim, speed, pauseAfter, playing };

  const fireEvent = useCallback(
    (index: number, now: number) => {
      if (index >= replayEvents.length) {
        setPlaying(false);
        setAnim(null);
        return;
      }
      const ev = replayEvents[index];
      const sp = stateRef.current.speed;
      let durationMs: number;
      let pauseMs: number;
      if (ev.type === 'shot') {
        durationMs = Math.max(420, Math.min(1050, ev.parabola.flightTimeS * 800)) / sp;
        pauseMs = 280 / sp;
        setDotAppear((prev) => {
          const m = new Map(prev);
          m.set(ev.id, now + durationMs);
          return m;
        });
      } else {
        durationMs = 80 / sp;
        pauseMs = 30 / sp;
      }
      setCursor(index);
      setAnim({ index, startWall: now, durationMs, pauseMs });
    },
    [replayEvents],
  );

  useEffect(() => {
    let raf = 0;
    const tick = (now: number) => {
      const st = stateRef.current;
      if (st.playing) {
        const a = st.anim;
        if (a) {
          if (now >= a.startWall + a.durationMs + a.pauseMs) {
            if (st.pauseAfter === a.index) {
              setPlaying(false);
              setPauseAfter(null);
            } else {
              fireEvent(a.index + 1, now);
            }
          }
        } else {
          fireEvent(st.cursor + 1, now);
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [fireEvent]);

  const togglePlay = () => {
    if (playing) {
      setPlaying(false);
      return;
    }
    if (cursor >= replayEvents.length - 1) {
      setCursor(-1);
      setAnim(null);
      setDotAppear(new Map());
      setPauseAfter(null);
      setPlaying(true);
      return;
    }
    if (anim && anim.index !== cursor) setAnim(null);
    setPauseAfter(null);
    setPlaying(true);
  };

  const resetReplay = () => {
    setPlaying(false);
    setPauseAfter(null);
    setCursor(-1);
    setAnim(null);
    setDotAppear(new Map());
  };

  const staticAnimFor = (shotIdx: number): AnimState | null => {
    const ev = replayEvents[shotIdx];
    if (!ev || ev.type !== 'shot') return null;
    const dur = Math.max(420, Math.min(1050, ev.parabola.flightTimeS * 800));
    return { index: shotIdx, startWall: performance.now() - dur - 5000, durationMs: dur, pauseMs: 0 };
  };

  const lastShotIndexAtOrBefore = (idx: number): number => {
    for (let i = idx; i >= 0; i--) {
      if (replayEvents[i].type === 'shot') return i;
    }
    return -1;
  };

  const scrubTo = (t: number) => {
    setPlaying(false);
    setPauseAfter(null);
    let idx = -1;
    for (let i = 0; i < replayEvents.length; i++) {
      if (replayEvents[i].t <= t) idx = i;
      else break;
    }
    setCursor(idx);
    const shotIdx = lastShotIndexAtOrBefore(idx);
    setAnim(shotIdx >= 0 ? staticAnimFor(shotIdx) : null);
  };

  const stepBy = (delta: number) => {
    setPlaying(false);
    setPauseAfter(null);
    const next = Math.max(-1, Math.min(replayEvents.length - 1, cursor + delta));
    setCursor(next);
    if (next < 0) {
      setAnim(null);
      return;
    }
    const ev = replayEvents[next];
    if (ev.type === 'shot') {
      setDotAppear((prev) => {
        const m = new Map(prev);
        m.set(ev.id, 0);
        return m;
      });
      setAnim(staticAnimFor(next));
    } else {
      const shotIdx = lastShotIndexAtOrBefore(next);
      setAnim(shotIdx >= 0 ? staticAnimFor(shotIdx) : null);
    }
  };

  const playSingle = (eventId: string) => {
    const idx = replayEvents.findIndex((e) => e.id === eventId);
    if (idx < 0) return;
    onTabChange('partido');
    setCursor(idx - 1);
    setAnim(null);
    setPauseAfter(idx);
    setPlaying(true);
  };

  const jumpToTime = (t: number, play: boolean) => {
    onTabChange('partido');
    let idx = replayEvents.findIndex((e) => e.t >= t);
    if (idx < 0) idx = replayEvents.length - 1;
    setCursor(idx - 1);
    setAnim(null);
    setPauseAfter(null);
    setPlaying(play);
  };

  const changeTab = (id: TabId) => {
    if (id !== 'partido') setPlaying(false);
    onTabChange(id);
  };

  const upTo = useMemo(() => replayEvents.slice(0, cursor + 1), [replayEvents, cursor]);
  const dotsUpTo = useMemo(() => upTo.filter(isShot), [upTo]);
  const visibleDots = useMemo(
    () => (focus === 'all' ? dotsUpTo : dotsUpTo.filter((s) => s.team === focus)),
    [dotsUpTo, focus],
  );
  const liveStats = useMemo(() => computeBothTeamStats(upTo), [upTo]);
  const liveStreaks = useMemo(() => computeStreaks(upTo, MATCH), [upTo]);
  const lastScoringIdx = useMemo(() => {
    for (let i = upTo.length - 1; i >= 0; i--) {
      const e = upTo[i];
      if (e.type === 'shot' && e.outcome === 'made') return i;
    }
    return -1;
  }, [upTo]);

  const currentEvent = cursor >= 0 ? replayEvents[cursor] : null;
  const score = currentEvent?.scoreAfter ?? { home: 0, away: 0 };
  const q = currentEvent?.q ?? 1;
  const clock = currentEvent?.clock ?? MATCH.quarterSeconds;
  const tNow = currentEvent?.t ?? 0;
  const finished = cursor >= replayEvents.length - 1;

  const animShot = useMemo<ShotEvent | null>(() => {
    if (!anim) return null;
    const ev = replayEvents[anim.index];
    return ev && ev.type === 'shot' ? ev : null;
  }, [anim, replayEvents]);

  const currentShot = useMemo<ShotEvent | null>(() => {
    if (animShot) return animShot;
    for (let i = cursor; i >= 0; i--) {
      const ev = replayEvents[i];
      if (ev.type === 'shot') return ev;
    }
    return null;
  }, [animShot, cursor, replayEvents]);

  const lastRun = liveStreaks.runs[liveStreaks.runs.length - 1];
  const showRunBadge = Boolean(lastRun && lastRun.points >= 6 && cursor - lastScoringIdx <= 2);
  const detailAnimStart = anim && animShot ? anim.startWall : null;
  const detailAnimDuration = anim && animShot ? anim.durationMs : null;

  const dateStr = useMemo(() => {
    try {
      return new Date(MATCH.date).toLocaleDateString('es-ES', { day: 'numeric', month: 'short', year: 'numeric' });
    } catch {
      return MATCH.date;
    }
  }, [dataset]);

  const metaLine = [MATCH.competition, dateStr, MATCH.venue].filter(Boolean).join('. ');
  const camMeta = dataset.meta.camera;
  const camLine =
    camMeta?.mode === 'tracking'
      ? `Cámara móvil (PTZ) · seguimiento ${Math.round((camMeta.coverage ?? 0) * 100)}%${camMeta.refTime != null ? ` · referencia ${Math.round(camMeta.refTime)} s` : ''}${dataset.meta.actions?.count ? ` · ${dataset.meta.actions.count} acciones` : ''}`
      : null;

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
            <button type="button" className="btn btn-secondary" onClick={onVideo}>
              <IconVideo width={15} height={15} /> <span>Vídeo original</span>
            </button>
            <button type="button" className="btn btn-secondary" onClick={onReview}>
              <IconEye width={15} height={15} /> <span>Revisar jugadas</span>
            </button>
            <button type="button" className="btn btn-secondary" onClick={onNewMatch}>
              <IconUpload width={15} height={15} /> <span>Subir otro partido</span>
            </button>
            <button type="button" className="btn btn-primary" onClick={() => changeTab('datos')}>
              <IconDownload width={15} height={15} /> <span>Exportar datos</span>
            </button>
          </div>
        </div>
      </header>

      <main className="main">
        {processing && (
          <div className={`live-banner${processing.error ? ' error' : ''}`} role="status">
            <div className="live-banner-main">
              <span className="live-dot" />
              <b>{processing.error ? 'Análisis con error' : 'Analizando el partido…'}</b>{' '}
              <span className="muted small">
                {processing.error ||
                  processing.notice ||
                  `${Math.round(processing.status?.progress ?? 0)}% · ${
                    processing.status?.shots ?? dataset.meta.shots ?? 0
                  } tiros detectados. Los datos se actualizan solos.`}
              </span>
              <span className="spacer" />
              <span className="live-pct">{Math.round(processing.status?.progress ?? 0)}%</span>
            </div>
            <div className="progress" aria-hidden="true">
              <i style={{ width: `${Math.round(processing.status?.progress ?? 0)}%` }} />
            </div>
            <p className="muted small">
              {processing.error
                ? 'Se muestran los datos parciales disponibles. Vuelve a subir el vídeo para reintentar.'
                : 'Datos parciales: los tiros y las estadísticas se actualizan solos conforme avanza el análisis.'}
            </p>
          </div>
        )}
        <nav className="tabs" role="tablist" aria-label="Secciones del análisis">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              className="tab"
              onClick={() => changeTab(t.id)}
            >
              {t.icon}
              {t.label}
            </button>
          ))}
        </nav>

        {tab === 'partido' && (
          <div className="stack">
            <div className="replay-grid">
              <div className="stack">
                <p className="match-meta">
                  {metaLine}
                  {camLine && <span className="cam-note"> · {camLine}</span>}
                </p>
                <div className="arena">
                  <Scoreboard score={score} q={q} clock={clock} playing={playing} finished={finished} cursor={cursor} />
                  <div className="arena-focus">
                    <span className="arena-focus-label">Pista</span>
                    <Segmented
                      label="Pista"
                      value={focus}
                      onChange={setFocus}
                      options={[
                        { value: 'all', label: 'Todos' },
                        { value: 'home', label: teamShort('home') },
                        { value: 'away', label: teamShort('away') },
                      ]}
                    />
                    <span className="spacer" />
                    <span className="arena-focus-note">
                      {focus === 'all' ? 'Pista completa, dos aros' : `Medio campo de ${teamShort(focus)}`}
                    </span>
                  </div>
                  <div className="court-wrap">
                    <Court3D
                      dots={visibleDots}
                      dotAppear={dotAppear}
                      activeShot={animShot}
                      animStart={anim?.startWall ?? null}
                      animDuration={anim?.durationMs ?? null}
                      focus={focus}
                      ariaLabel={
                        focus === 'all'
                          ? 'Replay 3D del partido: pista completa, dos aros y parábola de cada tiro'
                          : `Replay 3D del partido: medio campo de ${teamShort(focus)}, aro y parábola de cada tiro`
                      }
                    />
                    {currentEvent && (
                      <div
                        className="court-badge top-left"
                        style={{ borderLeftColor: currentEvent.team === 'home' ? 'var(--team-home-arena)' : 'var(--team-away-arena)' }}
                      >
                        <TeamDot side={currentEvent.team} />
                        <span>{bannerText(currentEvent)}</span>
                      </div>
                    )}
                    {showRunBadge && lastRun && (
                      <div className="court-badge streak top-right">
                        Racha {teamShort(lastRun.team)} {lastRun.points}-0
                      </div>
                    )}
                    <div className="court-legend">
                      <span><i className="lg-dot made" /> Anotado</span>
                      <span><i className="lg-dot miss" /> Fallado</span>
                      {focus !== 'away' && <span><TeamDot side="home" /> Aro {teamShort('home')}</span>}
                      {focus !== 'home' && <span><TeamDot side="away" /> Aro {teamShort('away')}</span>}
                    </div>
                  </div>
                  <div className="controls">
                    <div className="controls-row">
                      <button type="button" className="btn btn-icon" onClick={() => stepBy(-1)} aria-label="Jugada anterior" title="Anterior">
                        <IconPrev width={16} height={16} />
                      </button>
                      <button type="button" className="play-btn" onClick={togglePlay} aria-label={playing ? 'Pausar' : 'Reproducir'}>
                        {playing ? <IconPause width={18} height={18} /> : <IconPlay width={18} height={18} />}
                      </button>
                      <button type="button" className="btn btn-icon" onClick={() => stepBy(1)} aria-label="Jugada siguiente" title="Siguiente">
                        <IconNext width={16} height={16} />
                      </button>
                      <button type="button" className="btn btn-icon" onClick={resetReplay} aria-label="Reiniciar replay" title="Reiniciar">
                        <IconReset width={16} height={16} />
                      </button>
                      <span className="spacer" />
                      <span className="muted small hide-sm">Velocidad</span>
                      <Segmented
                        label="Velocidad de reproducción"
                        value={speed}
                        onChange={setSpeed}
                        options={[
                          { value: 0.5, label: '0,5×' },
                          { value: 1, label: '1×' },
                          { value: 2, label: '2×' },
                          { value: 4, label: '4×' },
                        ]}
                      />
                      <span className="muted small tabular">{cursor + 1}/{replayEvents.length}</span>
                    </div>
                    <Timeline t={tNow} totalT={totalT} onScrub={scrubTo} shots={allShots} />
                  </div>
                </div>
              </div>
              <aside className="side-sheet">
                <ShotDetail
                  shot={currentShot}
                  animStart={detailAnimStart}
                  animDuration={detailAnimDuration}
                  onEdit={canEdit ? onEditShot : undefined}
                />
                <LiveStats stats={liveStats} />
                <StreakPanel streaks={liveStreaks} cursor={cursor} lastScoringIdx={lastScoringIdx} />
                <MiniFeed upTo={upTo} onPlayEvent={playSingle} />
              </aside>
            </div>
          </div>
        )}

        {tab === 'mapa' && (
          <MapTab onPlayShot={playSingle} onEditShot={canEdit ? onEditShot : undefined} dataVersion={dataset} />
        )}
        {tab === 'porcentajes' && <StatsTab dataVersion={dataset} />}
        {tab === 'rachas' && <StreaksTab onJump={jumpToTime} dataVersion={dataset} />}
        {tab === 'jugadas' && (
          <PlaysTab
            onPlayEvent={playSingle}
            onPreview={setExportItem}
            videoUrl={videoUrl}
            jobId={jobId}
            meta={dataset.meta}
            dataVersion={dataset}
          />
        )}
        {tab === 'datos' && <DataTab onPreview={setExportItem} meta={dataset.meta} dataVersion={dataset} />}
      </main>

      <footer className="footer">
        <span>ShotCoach, análisis de partido</span>
        <span>
          {MATCH.competition}, {allShots.length} tiros, detector {dataset.meta.detector}
        </span>
      </footer>

      {exportItem && <ExportModal item={exportItem} onClose={() => setExportItem(null)} />}
    </div>
  );
}

interface JobInfo {
  id: string;
  videoUrl: string;
  fileName: string;
}

export function MatchApp() {
  const [theme, setTheme] = useState<'light' | 'dark'>(() =>
    document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light',
  );
  const toggleTheme = () => {
    const next = theme === 'dark' ? 'light' : 'dark';
    document.documentElement.dataset.theme = next;
    setTheme(next);
  };
  const [job, setJob] = useState<JobInfo | null>(null);
  const [status, setStatus] = useState<JobStatus | null>(null);
  const [dataset, setDataset] = useState<MatchDataset | null>(null);
  const [tab, setTab] = useState<TabId>('partido');
  const [version, setVersion] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [netNotice, setNetNotice] = useState<string | null>(null);
  const [reviewOpen, setReviewOpen] = useState(false);
  const [reviewShotId, setReviewShotId] = useState<string | null>(null);
  const [videoOpen, setVideoOpen] = useState(false);

  useEffect(() => {
    if (!job) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let lastPartialKey = '';
    let failures = 0;
    const tick = async () => {
      try {
        const st = await getJob(job.id);
        if (stopped) return;
        failures = 0;
        setNetNotice(null);
        setStatus(st);
        if (st.status === 'done') {
          const ds = await getMatch(job.id);
          if (stopped) return;
          setMatchData(ds.match, ds.events);
          setDataset(ds);
          setError(null);
          return;
        }
        if (st.status === 'error') {
          setError(st.error || st.detail || 'El análisis falló');
          return;
        }
        if (st.status === 'processing' && st.partial !== false && (st.shots ?? 0) > 0) {
          try {
            const ds = await getMatch(job.id);
            if (stopped) return;
            const key = `${ds.events.length}:${ds.meta?.progress ?? 0}`;
            if (ds.events.length > 0 && key !== lastPartialKey) {
              lastPartialKey = key;
              setMatchData(ds.match, ds.events);
              setDataset(ds);
            }
          } catch {
            /* partial match.json not written yet */
          }
        }
        timer = setTimeout(tick, 800);
      } catch {
        if (stopped) return;
        // A dropped request must never end the poll (that forced a re-upload):
        // keep retrying with a backoff and show a transient notice (#31).
        failures += 1;
        setNetNotice(`Sin conexión con el servidor (intento ${failures}). Reintentando…`);
        timer = setTimeout(tick, Math.min(800 * failures, 5000));
      }
    };
    timer = setTimeout(tick, 250);
    return () => {
      stopped = true;
      if (timer) clearTimeout(timer);
    };
  }, [job]);

  const handleUploaded = (j: JobInfo) => {
    setJob(j);
    setStatus(null);
    setDataset(null);
    setTab('partido');
    setError(null);
    setNetNotice(null);
    setReviewOpen(false);
    setVideoOpen(false);
  };

  const handleNewMatch = () => {
    setJob(null);
    setStatus(null);
    setDataset(null);
    setTab('partido');
    setError(null);
    setNetNotice(null);
    setReviewOpen(false);
    setVideoOpen(false);
  };

  const handleSaveReview = (events: MatchEvent[], match: MatchDataset['match']) => {
    if (!dataset) return;
    setMatchData(match, events);
    setDataset({ ...dataset, match, events });
    setVersion((v) => v + 1);
    setReviewOpen(false);
  };

  if (!job) {
    return <UploadScreen theme={theme} onToggleTheme={toggleTheme} onUploaded={handleUploaded} />;
  }
  if (!dataset) {
    return (
      <ProcessingScreen
        job={job}
        status={status}
        error={error}
        notice={netNotice}
        theme={theme}
        onToggleTheme={toggleTheme}
        onCancel={handleNewMatch}
      />
    );
  }
  const processing =
    status && status.status !== 'done' ? { status, error, notice: netNotice } : null;
  return (
    <>
      <ResultsApp
        key={version}
        dataset={dataset}
        videoUrl={job.videoUrl}
        jobId={job.id}
        processing={processing}
        tab={tab}
        onTabChange={setTab}
        theme={theme}
        onToggleTheme={toggleTheme}
        onNewMatch={handleNewMatch}
        onReview={() => {
          setReviewShotId(null);
          setReviewOpen(true);
        }}
        onEditShot={(id) => {
          setReviewShotId(id);
          setReviewOpen(true);
        }}
        onVideo={() => setVideoOpen(true)}
      />
      {reviewOpen && (
        <ReviewModal
          match={dataset.match}
          events={dataset.events}
          videoUrl={job.videoUrl}
          initialShotId={reviewShotId}
          readOnly={Boolean(processing)}
          onClose={() => setReviewOpen(false)}
          onSave={handleSaveReview}
        />
      )}
      {videoOpen && (
        <OriginalVideoModal
          videoUrl={job.videoUrl}
          fileName={job.fileName}
          meta={dataset.meta}
          onClose={() => setVideoOpen(false)}
        />
      )}
    </>
  );
}
