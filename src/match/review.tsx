import { useEffect, useMemo, useRef, useState } from 'react';
import {
  PLAY_TYPE_ORDER,
  ZONE_LABELS,
  formatClock,
  isShot,
  type Match,
  type MatchEvent,
  type ShotEvent,
  type Side,
} from './analytics';
import { CORNER_X, HOOP_Z, PAINT_HALF, PAINT_LEN, xfgFor, zoneIdAtCourt } from './courtZones';
import { IconPlay } from './icons';
import { Chip, Modal, Segmented, TeamDot, playerName } from './ui';

function isThreeZone(zone: string): boolean {
  return zone === 'corner_l' || zone === 'corner_r' || zone === 'three_l' || zone === 'three_c' || zone === 'three_r';
}

export function zoneForType(shotType: '2P' | '3P' | 'FT', x: number, z: number): string {
  if (shotType === 'FT') return 'ft';
  const natural = zoneIdAtCourt(x, z);
  if (shotType === '3P') {
    if (isThreeZone(natural)) return natural;
    if (Math.abs(x) >= CORNER_X) return x < 0 ? 'corner_l' : 'corner_r';
    if (Math.abs(x) <= PAINT_HALF) return 'three_c';
    return x < 0 ? 'three_l' : 'three_r';
  }
  if (!isThreeZone(natural)) return natural;
  if (Math.abs(x) <= PAINT_HALF) return z <= PAINT_LEN ? 'paint_center' : 'mid_center';
  if (z - HOOP_Z <= Math.abs(x)) return x < 0 ? 'wing_l_top' : 'wing_r_top';
  return x < 0 ? 'wing_l_mid' : 'wing_r_mid';
}

export function pointsForType(shotType: '2P' | '3P' | 'FT'): number {
  return shotType === 'FT' ? 1 : shotType === '3P' ? 3 : 2;
}

export function recomputeMatch(events: MatchEvent[], match: Match): { match: Match; events: MatchEvent[] } {
  const sorted = [...events].sort((a, b) => a.t - b.t);
  const score = { home: 0, away: 0 };
  const quarterScores = Array.from({ length: match.quarters }, (_, i) => ({ q: i + 1, home: 0, away: 0 }));
  let shotNo = 0;
  const out: MatchEvent[] = sorted.map((ev) => {
    if (ev.type !== 'shot') return { ...ev, scoreAfter: { ...score } };
    shotNo += 1;
    const before = { ...score };
    const x = typeof ev.courtX === 'number' ? ev.courtX : 0;
    const z = typeof ev.courtZ === 'number' ? ev.courtZ : 0;
    const zone = zoneForType(ev.shotType, x, z);
    const points = pointsForType(ev.shotType);
    const next: ShotEvent = {
      ...ev,
      id: `s-${String(shotNo).padStart(3, '0')}`,
      points,
      zone,
      parabola: { ...ev.parabola, xfg: xfgFor(ev.shotType, zone, ev.distanceM) },
      flags: { ...ev.flags },
    };
    if (next.outcome === 'made') {
      score[next.team] += points;
      const qs = quarterScores[next.q - 1];
      if (qs) qs[next.team] += points;
      delete next.missType;
    }
    next.scoreAfter = { ...score };
    next.flags.clutch = Boolean(
      match.quarterSeconds >= 300 &&
        next.q === match.quarters &&
        next.clock <= 300 &&
        Math.abs(before.home - before.away) <= 5,
    );
    return next;
  });
  return {
    events: out,
    match: { ...match, finalScore: { ...score }, quarterScores },
  };
}

export function ReviewModal({
  match,
  events,
  videoUrl,
  initialShotId,
  readOnly,
  onClose,
  onSave,
}: {
  match: Match;
  events: MatchEvent[];
  videoUrl: string;
  initialShotId?: string | null;
  readOnly?: boolean;
  onClose: () => void;
  onSave: (events: MatchEvent[], match: Match) => void;
}) {
  const shots0 = useMemo(() => events.filter(isShot), [events]);
  const [shots, setShots] = useState<ShotEvent[]>(() =>
    shots0.map((s) => ({ ...s, flags: { ...s.flags }, parabola: { ...s.parabola } })),
  );
  const [selectedId, setSelectedId] = useState<string>(() => {
    if (initialShotId && shots0.some((s) => s.id === initialShotId)) return initialShotId;
    return shots0[0]?.id ?? '';
  });
  const [dirty, setDirty] = useState(false);
  const videoRef = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    if (dirty) return;
    setShots(shots0.map((s) => ({ ...s, flags: { ...s.flags }, parabola: { ...s.parabola } })));
    setSelectedId((prev) => (shots0.some((s) => s.id === prev) ? prev : shots0[0]?.id ?? ''));
  }, [shots0, dirty]);

  const ordered = useMemo(() => [...shots].sort((a, b) => a.t - b.t), [shots]);
  const selected = shots.find((s) => s.id === selectedId) ?? null;

  const liveScores = useMemo(() => {
    const m = new Map<string, { home: number; away: number }>();
    let h = 0;
    let a = 0;
    for (const s of ordered) {
      if (s.outcome === 'made') {
        if (s.team === 'home') h += s.points;
        else a += s.points;
      }
      m.set(s.id, { home: h, away: a });
    }
    return m;
  }, [ordered]);
  const liveFinal = liveScores.get(ordered[ordered.length - 1]?.id ?? '') ?? { home: 0, away: 0 };

  useEffect(() => {
    const v = videoRef.current;
    if (!v || !selected) return;
    v.pause();
    const t = Math.max(0, selected.t - 0.6);
    const go = () => {
      try {
        v.currentTime = t;
      } catch {
        /* ignore */
      }
    };
    if (v.readyState >= 1) go();
    else v.addEventListener('loadedmetadata', go, { once: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedId]);

  const patch = (id: string, fn: (s: ShotEvent) => ShotEvent) => {
    if (readOnly) return;
    setShots((prev) => prev.map((s) => (s.id === id ? fn(s) : s)));
    setDirty(true);
  };

  const playShot = () => {
    const v = videoRef.current;
    if (!v || !selected) return;
    try {
      v.currentTime = Math.max(0, selected.t - 0.6);
    } catch {
      /* ignore */
    }
    void v.play().catch(() => undefined);
  };

  const save = () => {
    const next = recomputeMatch(shots, match);
    onSave(next.events, next.match);
  };

  const roster = selected ? match.teams[selected.team].roster : [];
  const playTypes = ['Sin clasificar', ...PLAY_TYPE_ORDER];

  return (
    <Modal title="Revisar jugadas" onClose={onClose} wide>
      <p className="review-note">
        El pipeline solo detecta el vuelo del balón: equipo, jugador, tipo de tiro y tipo de jugada se asignan aquí. Los
        cambios recalculan marcador, cuartos, porcentajes, xFG y exportaciones.
      </p>
      {readOnly && (
        <div className="error-box" role="status" style={{ marginTop: 8 }}>
          Análisis en curso: los datos son parciales. Puedes revisar los tiros, pero guardar cambios se habilita al
          terminar el análisis.
        </div>
      )}
      <div className="review-layout" style={{ marginTop: 12 }}>
        <div className="stack" style={{ gap: 10 }}>
          <video ref={videoRef} className="review-video" src={videoUrl} controls playsInline preload="metadata" muted />
          <div className="review-list" role="listbox" aria-label="Tiros detectados">
            {ordered.map((s) => {
              const sc = liveScores.get(s.id) ?? { home: 0, away: 0 };
              const made = s.outcome === 'made';
              return (
                <button
                  key={s.id}
                  type="button"
                  role="option"
                  aria-selected={s.id === selectedId}
                  className={`review-row${s.id === selectedId ? ' selected' : ''}`}
                  onClick={() => setSelectedId(s.id)}
                >
                  <span className="r-clock tabular">{formatClock(s.clock)}</span>
                  <TeamDot side={s.team} />
                  <span className="r-main">
                    <span className="r-title">
                      {playerName(s.player)} · {s.shotType === 'FT' ? 'TL' : s.shotType === '3P' ? 'Triple' : 'T2'}{' '}
                      {made ? 'anotado' : 'fallado'}
                    </span>
                    <span className="r-sub">
                      Q{s.q} · {ZONE_LABELS[s.zone] ?? s.zone}
                      {s.playType && s.playType !== 'Sin clasificar' ? ` · ${s.playType}` : ''}
                    </span>
                  </span>
                  <span className="r-score">
                    {sc.home}–{sc.away}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="review-editor">
          {!selected && <p className="muted small">No hay tiros detectados en este vídeo.</p>}
          {selected && (
            <>
              <div className="detail-head">
                <div>
                  <div className="detail-title">
                    Tiro {ordered.findIndex((s) => s.id === selected.id) + 1} de {ordered.length}
                  </div>
                  <div className="detail-sub">
                    Q{selected.q} {formatClock(selected.clock)} · {selected.distanceM.toFixed(1).replace('.', ',')} m ·{' '}
                    {ZONE_LABELS[selected.zone] ?? selected.zone}
                  </div>
                </div>
                <Chip tone={selected.outcome === 'made' ? 'made' : 'miss'}>
                  {selected.outcome === 'made' ? `Anotado +${selected.points}` : 'Fallado'}
                </Chip>
              </div>

              <div className="form-grid">
                <div className="field">
                  Resultado
                  <Segmented
                    label="Resultado del tiro"
                    disabled={readOnly}
                    value={selected.outcome}
                    options={[
                      { value: 'made', label: 'Anotado' },
                      { value: 'miss', label: 'Fallado' },
                    ]}
                    onChange={(v) => patch(selected.id, (s) => ({ ...s, outcome: v }))}
                  />
                </div>
                <div className="field">
                  Tipo de tiro
                  <Segmented
                    label="Tipo de tiro"
                    disabled={readOnly}
                    value={selected.shotType}
                    options={[
                      { value: '2P', label: 'T2' },
                      { value: '3P', label: 'T3' },
                      { value: 'FT', label: 'TL' },
                    ]}
                    onChange={(v) =>
                      patch(selected.id, (s) => {
                        const zone = zoneForType(v, s.courtX ?? 0, s.courtZ ?? 0);
                        return {
                          ...s,
                          shotType: v,
                          zone,
                          points: pointsForType(v),
                          parabola: { ...s.parabola, xfg: xfgFor(v, zone, s.distanceM) },
                        };
                      })
                    }
                  />
                </div>
                <div className="field">
                  Equipo
                  <Segmented
                    label="Equipo"
                    disabled={readOnly}
                    value={selected.team}
                    options={[
                      { value: 'home' as Side, label: match.teams.home.short },
                      { value: 'away' as Side, label: match.teams.away.short },
                    ]}
                    onChange={(v) =>
                      patch(selected.id, (s) => ({ ...s, team: v, player: `${v}-unassigned` }))
                    }
                  />
                </div>
                <label className="field">
                  Jugador
                  <select
                    value={selected.player}
                    disabled={readOnly}
                    onChange={(e) => patch(selected.id, (s) => ({ ...s, player: e.target.value }))}
                  >
                    {roster.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.number ? `#${p.number} ${p.name}` : p.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field">
                  Tipo de jugada
                  <select
                    value={selected.playType}
                    disabled={readOnly}
                    onChange={(e) => patch(selected.id, (s) => ({ ...s, playType: e.target.value }))}
                  >
                    {playTypes.map((pt) => (
                      <option key={pt} value={pt}>
                        {pt}
                      </option>
                    ))}
                  </select>
                </label>
                <div className="field">
                  Zona y calidad
                  <span className="review-note" style={{ paddingTop: 4 }}>
                    {ZONE_LABELS[selected.zone] ?? selected.zone} · xFG {Math.round(selected.parabola.xfg * 100)}% ·{' '}
                    {selected.parabola.arcType === 'high' ? 'arco alto' : selected.parabola.arcType === 'normal' ? 'arco normal' : 'arco plano'}
                  </span>
                </div>
              </div>

              <div className="review-actions">
                <button type="button" className="btn btn-secondary btn-sm" onClick={playShot}>
                  <IconPlay width={13} height={13} /> Ver el tiro en el vídeo
                </button>
                <span className="spacer" />
                <span className="muted small tabular">
                  Marcador: {liveFinal.home}–{liveFinal.away}
                </span>
              </div>
            </>
          )}
          <div className="review-actions" style={{ marginTop: 'auto', paddingTop: 12, borderTop: '1px solid var(--rule)' }}>
            <button type="button" className="btn btn-ghost" onClick={onClose}>
              {dirty ? 'Descartar' : 'Cerrar'}
            </button>
            <span className="spacer" />
            <button type="button" className="btn btn-primary" onClick={save} disabled={!dirty || readOnly}>
              Guardar cambios
            </button>
          </div>
          {dirty && <p className="review-note">Los cambios sin guardar se descartan al cerrar.</p>}
        </div>
      </div>
    </Modal>
  );
}
