import { Fragment, useEffect, useMemo, useRef, useState } from 'react';
import {
  ACTION_KIND_LABELS,
  ACTION_KIND_ORDER,
  FOUL_LABELS,
  MISS_LABELS,
  PLAY_TYPE_ORDER,
  TURNOVER_LABELS,
  ZONE_LABELS,
  ZONE_ORDER,
  boxScoreToCsv,
  buildFullExport,
  computeBothTeamStats,
  computeMomentum,
  computePlayTypeStats,
  computePlayerStats,
  computeQuarterStats,
  computeShotProfile,
  computeStreaks,
  computeZoneStats,
  eventsToCsv,
  formatClock,
  formatMinutes,
  fmtPct,
  isShot,
  shotsToCsv,
  type MatchEvent,
  type MomentumPoint,
  type PlayerStats,
  type Run,
  type Side,
} from './analytics';
import { exportZipUrl, postClips, type MatchMeta } from './api';
import { CourtMap, type ZoneStatLite } from './court';
import { Shot3DView } from './court3d';
import { IconDownload, IconEye, IconFile, IconInfo, IconPlay, IconTarget, IconVideo } from './icons';
import { buildActionsPdf, buildMatchReportPdf } from './pdf';
import {
  Chip,
  EVENTS,
  Kpi,
  MATCH,
  Modal,
  PLAYER_IDX,
  Segmented,
  TeamDot,
  downloadBlob,
  downloadBytes,
  downloadText,
  playerName,
  signed,
  teamName,
  teamShort,
  type ExportItem,
} from './ui';
import { zoneFillColor } from './zones';

// ── Mapa de tiro ────────────────────────────────────────────────────────────
export function MapTab({
  onPlayShot,
  onEditShot,
  dataVersion,
}: {
  onPlayShot: (id: string) => void;
  onEditShot?: (id: string) => void;
  dataVersion?: unknown;
}) {
  const allShots = useMemo(() => EVENTS.filter(isShot), [dataVersion]);
  const [focus, setFocus] = useState<'all' | Side>('all');
  const [quarter, setQuarter] = useState<'all' | number>('all');
  const [player, setPlayer] = useState<string>('all');
  const [outcome, setOutcome] = useState<'all' | 'made' | 'miss'>('all');
  const [showZones, setShowZones] = useState(true);
  const [showLabels, setShowLabels] = useState(true);
  const [showDots, setShowDots] = useState(true);
  const [selectedId, setSelectedId] = useState<string | null>(null);

  const baseShots = useMemo(
    () =>
      allShots.filter(
        (s) =>
          (focus === 'all' || s.team === focus) &&
          (quarter === 'all' || s.q === quarter) &&
          (player === 'all' || s.player === player),
      ),
    [allShots, focus, quarter, player],
  );
  const dotShots = useMemo(
    () => baseShots.filter((s) => outcome === 'all' || s.outcome === outcome),
    [baseShots, outcome],
  );
  const zoneRows = useMemo(() => computeZoneStats(baseShots), [baseShots]);
  const homeZoneStats = useMemo(() => {
    const m = new Map<string, ZoneStatLite>();
    for (const z of computeZoneStats(baseShots.filter((s) => s.team === 'home'))) {
      m.set(z.zone, { made: z.made, attempted: z.attempted, pct: z.pct });
    }
    return m;
  }, [baseShots]);
  const awayZoneStats = useMemo(() => {
    const m = new Map<string, ZoneStatLite>();
    for (const z of computeZoneStats(baseShots.filter((s) => s.team === 'away'))) {
      m.set(z.zone, { made: z.made, attempted: z.attempted, pct: z.pct });
    }
    return m;
  }, [baseShots]);
  const profile = useMemo(() => computeShotProfile(baseShots), [baseShots]);
  const selected = selectedId ? allShots.find((s) => s.id === selectedId) ?? null : null;
  const fga = dotShots.filter((s) => s.shotType !== 'FT');
  const fgm = fga.filter((s) => s.outcome === 'made').length;
  const fgPct = fga.length ? (fgm / fga.length) * 100 : null;
  const zoneTable = zoneRows.filter((z) => z.attempted > 0).sort((a, b) => b.attempted - a.attempted);

  const changeFocus = (v: 'all' | Side) => {
    setFocus(v);
    if (v !== 'all' && player !== 'all' && PLAYER_IDX.get(player)?.team !== v) setPlayer('all');
  };
  const rosterSides: Side[] = focus === 'all' ? ['home', 'away'] : [focus];

  return (
    <div className="map-grid">
      <div className="stack">
        <div className="card filters-card">
          <div className="filter-row">
            <Segmented
              label="Pista"
              value={focus}
              onChange={changeFocus}
              options={[
                { value: 'all', label: 'Todos' },
                { value: 'home', label: teamShort('home') },
                { value: 'away', label: teamShort('away') },
              ]}
            />
            <Segmented
              label="Cuarto"
              value={quarter}
              onChange={setQuarter}
              options={[
                { value: 'all', label: 'Todos' },
                { value: 1, label: '1C' },
                { value: 2, label: '2C' },
                { value: 3, label: '3C' },
                { value: 4, label: '4C' },
              ]}
            />
            <Segmented
              label="Resultado"
              value={outcome}
              onChange={setOutcome}
              options={[
                { value: 'all', label: 'Todos' },
                { value: 'made', label: 'Anotados' },
                { value: 'miss', label: 'Fallados' },
              ]}
            />
            <label className="select-wrap">
              <span className="sr-only">Jugador</span>
              <select value={player} onChange={(e) => setPlayer(e.target.value)} aria-label="Jugador">
                <option value="all">Todos los jugadores</option>
                {rosterSides.map((side) => (
                  <optgroup key={side} label={teamName(side)}>
                    {MATCH.teams[side].roster.map((p) => (
                      <option key={p.id} value={p.id}>
                        #{p.number} {p.name}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            </label>
          </div>
          <div className="filter-row toggles">
            <label className="check">
              <input type="checkbox" checked={showZones} onChange={(e) => setShowZones(e.target.checked)} /> Zonas de calor
            </label>
            <label className="check">
              <input type="checkbox" checked={showLabels} onChange={(e) => setShowLabels(e.target.checked)} /> Porcentajes por zona
            </label>
            <label className="check">
              <input type="checkbox" checked={showDots} onChange={(e) => setShowDots(e.target.checked)} /> Puntos de tiro
            </label>
            <span className="spacer" />
            <span className="muted small">
              {dotShots.length} tiros, TC {fmtPct(fgPct, 1)}
            </span>
          </div>
        </div>

        <div className={`card court-card${focus !== 'all' ? ' focused' : ''}`}>
          <div className="court-wrap">
            <CourtMap
              dots={dotShots}
              zoneStats={homeZoneStats}
              awayZoneStats={awayZoneStats}
              focus={focus}
              showZones={showZones}
              showLabels={showLabels}
              showDots={showDots}
              selectedShotId={selectedId}
              onSelectShot={(s) => setSelectedId(s.id)}
              ariaLabel={
                focus === 'all'
                  ? 'Mapa de tiro: pista completa con dos aros, zonas y puntos de tiro'
                  : `Mapa de tiro: medio campo de ${teamName(focus)} con zonas y puntos de tiro`
              }
            />
            <div className="court-legend">
              <span><i className="lg-dot made" /> Anotado</span>
              <span><i className="lg-dot miss" /> Fallado</span>
              {focus !== 'away' && <span><TeamDot side="home" /> Aro {teamShort('home')}</span>}
              {focus !== 'home' && <span><TeamDot side="away" /> Aro {teamShort('away')}</span>}
              <span className="muted hide-sm">Pulsa un punto para ver el tiro</span>
            </div>
          </div>
        </div>
      </div>

      <div className="stack">
        {selected ? (
          <div className="card detail-card single">
            <div className="detail-head">
              <div>
                <div className="detail-title">
                  {playerName(selected.player)} <span className="muted">({teamShort(selected.team)})</span>
                </div>
                <div className="detail-sub">
                  Q{selected.q} {formatClock(selected.clock)},{' '}
                  {selected.shotType === 'FT'
                    ? 'tiro libre'
                    : `${selected.shotType === '3P' ? 'triple' : 'canasta de 2'}, ${ZONE_LABELS[selected.zone]}`}
                </div>
              </div>
              <Chip tone={selected.outcome === 'made' ? 'made' : 'miss'}>
                {selected.outcome === 'made' ? `Anotado +${selected.points}` : 'Fallado'}
              </Chip>
            </div>
            <Shot3DView shot={selected} />
            <div className="metric-grid">
              <div className="metric"><span>Distancia</span><b>{selected.distanceM.toFixed(1).replace('.', ',')} m</b></div>
              <div className="metric"><span>Ángulo de entrada</span><b>{selected.parabola.entryAngleDeg.toFixed(1).replace('.', ',')}°</b></div>
              <div className="metric"><span>Apex</span><b>{selected.parabola.apexHeightM.toFixed(2).replace('.', ',')} m</b></div>
              <div className="metric"><span>Vuelo</span><b>{selected.parabola.flightTimeS.toFixed(2).replace('.', ',')} s</b></div>
              <div className="metric"><span>xFG del tiro</span><b>{Math.round(selected.parabola.xfg * 100)}%</b></div>
              <div className="metric"><span>Tipo de jugada</span><b>{selected.playType}</b></div>
            </div>
            {selected.outcome === 'miss' && selected.missType && (
              <p className="muted small">Fallo: {MISS_LABELS[selected.missType] ?? selected.missType}{selected.blockedBy ? `, tapón de ${playerName(selected.blockedBy)}` : ''}</p>
            )}
            {selected.assistedBy && <p className="muted small">Asistencia: {playerName(selected.assistedBy)}</p>}
            <div className="calib-actions">
              <button type="button" className="btn btn-primary" onClick={() => onPlayShot(selected.id)}>
                <IconPlay width={15} height={15} /> Ver animación en el replay
              </button>
              {onEditShot && (
                <button type="button" className="btn btn-secondary" onClick={() => onEditShot(selected.id)}>
                  Editar tiro
                </button>
              )}
            </div>
          </div>
        ) : (
          <div className="card hint-card">
            <IconTarget />
            <div>
              <b>Selecciona un tiro en la pista</b>
              <p className="muted small">Pulsa cualquier punto del mapa para ver su parábola en 3D, el ángulo de entrada y el resto de métricas.</p>
            </div>
          </div>
        )}

        <div className="card pad">
          <div className="card-head">
            <h3>Porcentaje por zona</h3>
            <span className="muted small">{baseShots.length} tiros</span>
          </div>
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Zona</th>
                  <th className="num">TCA</th>
                  <th className="num">TC%</th>
                  <th className="num">xFG%</th>
                  <th className="num">+/-</th>
                </tr>
              </thead>
              <tbody>
                {zoneTable.map((z) => (
                  <tr key={z.zone}>
                    <td className="lead">
                      <span className="zone-dot" style={{ background: zoneFillColor(z.pct) }} />
                      {z.label}
                    </td>
                    <td className="num">{z.made}/{z.attempted}</td>
                    <td className="num"><b>{fmtPct(z.pct, 0)}</b></td>
                    <td className="num muted">{fmtPct(z.xfg, 0)}</td>
                    <td className={`num ${z.aboveExpected >= 0 ? 'good' : 'bad'}`}>{signed(+z.aboveExpected.toFixed(1))}</td>
                  </tr>
                ))}
                {zoneTable.length === 0 && (
                  <tr><td colSpan={5} className="muted">Sin tiros con estos filtros.</td></tr>
                )}
              </tbody>
            </table>
          </div>
        </div>

        <div className="card pad">
          <div className="card-head">
            <h3>Perfil de tiro</h3>
            <span className="muted small">TC real vs esperado</span>
          </div>
          <div className="profile-list">
            {profile.map((row) => (
              <div key={row.id} className="profile-row">
                <div className="profile-top">
                  <span className="lead">{row.label}</span>
                  <span className="muted small">{row.made}/{row.attempts}, {fmtPct(row.pct, 0)}</span>
                </div>
                <div className="bar-track">
                  <i style={{ width: `${row.pct ?? 0}%`, background: row.pct != null && row.pct >= 50 ? 'var(--made)' : 'var(--miss)' }} />
                  {row.xfg != null && <em style={{ left: `${row.xfg}%` }} title={`xFG ${row.xfg.toFixed(0)}%`} />}
                </div>
              </div>
            ))}
          </div>
          <p className="muted small">La marca vertical indica el porcentaje esperado (xFG) según zona y tipo de tiro.</p>
        </div>
      </div>
    </div>
  );
}

// ── Porcentajes ─────────────────────────────────────────────────────────────
export function StatsTab({ dataVersion }: { dataVersion?: unknown }) {
  const teamStats = useMemo(() => computeBothTeamStats(EVENTS), [dataVersion]);
  const players = useMemo(() => computePlayerStats(EVENTS, MATCH), [dataVersion]);
  const quarters = useMemo(() => computeQuarterStats(EVENTS, MATCH.quarters), [dataVersion]);
  const shots = useMemo(() => EVENTS.filter(isShot), [dataVersion]);
  const playTypes = useMemo(() => computePlayTypeStats(shots), [shots]);
  const profile = useMemo(() => computeShotProfile(shots), [shots]);
  const [boxTeam, setBoxTeam] = useState<Side>('home');
  const [sortKey, setSortKey] = useState('points');
  const [sortDir, setSortDir] = useState<1 | -1>(-1);

  const h = teamStats.home;
  const a = teamStats.away;

  const kpis = [
    { label: 'TC%', h: h.fg.pct, a: a.fg.pct, sub: `${h.fg.m}/${h.fg.a} y ${a.fg.m}/${a.fg.a}` },
    { label: 'T2%', h: h.two.pct, a: a.two.pct, sub: `${h.two.m}/${h.two.a} y ${a.two.m}/${a.two.a}` },
    { label: 'T3%', h: h.three.pct, a: a.three.pct, sub: `${h.three.m}/${h.three.a} y ${a.three.m}/${a.three.a}` },
    { label: 'TL%', h: h.ft.pct, a: a.ft.pct, sub: `${h.ft.m}/${h.ft.a} y ${a.ft.m}/${a.ft.a}` },
    { label: 'eFG%', h: h.efgPct, a: a.efgPct, sub: 'Tiro de campo efectivo' },
    { label: 'TS%', h: h.tsPct, a: a.tsPct, sub: 'Tiro verdadero' },
  ];

  const cmpRows: Array<{ label: string; h: string; a: string; hn: number; an: number }> = [
    { label: 'Puntos', h: String(h.points), a: String(a.points), hn: h.points, an: a.points },
    { label: 'Tiros de campo', h: `${h.fg.m}/${h.fg.a} (${fmtPct(h.fg.pct, 1)})`, a: `${a.fg.m}/${a.fg.a} (${fmtPct(a.fg.pct, 1)})`, hn: h.fg.pct ?? 0, an: a.fg.pct ?? 0 },
    { label: 'Triples', h: `${h.three.m}/${h.three.a} (${fmtPct(h.three.pct, 1)})`, a: `${a.three.m}/${a.three.a} (${fmtPct(a.three.pct, 1)})`, hn: h.three.pct ?? 0, an: a.three.pct ?? 0 },
    { label: 'Tiros libres', h: `${h.ft.m}/${h.ft.a} (${fmtPct(h.ft.pct, 1)})`, a: `${a.ft.m}/${a.ft.a} (${fmtPct(a.ft.pct, 1)})`, hn: h.ft.pct ?? 0, an: a.ft.pct ?? 0 },
    { label: 'eFG%', h: fmtPct(h.efgPct, 1), a: fmtPct(a.efgPct, 1), hn: h.efgPct ?? 0, an: a.efgPct ?? 0 },
    { label: 'TS%', h: fmtPct(h.tsPct, 1), a: fmtPct(a.tsPct, 1), hn: h.tsPct ?? 0, an: a.tsPct ?? 0 },
    { label: 'Posesiones', h: h.possessions.toFixed(1), a: a.possessions.toFixed(1), hn: h.possessions, an: a.possessions },
    { label: 'Rating ofensivo', h: h.ortg?.toFixed(1) ?? '–', a: a.ortg?.toFixed(1) ?? '–', hn: h.ortg ?? 0, an: a.ortg ?? 0 },
    { label: 'Rating defensivo', h: h.drtg?.toFixed(1) ?? '–', a: a.drtg?.toFixed(1) ?? '–', hn: h.drtg ?? 0, an: a.drtg ?? 0 },
    { label: 'Puntos por posesión', h: h.ppp?.toFixed(2) ?? '–', a: a.ppp?.toFixed(2) ?? '–', hn: h.ppp ?? 0, an: a.ppp ?? 0 },
    { label: 'Rebotes (O+D)', h: `${h.rebounds.total} (${h.rebounds.off}+${h.rebounds.def})`, a: `${a.rebounds.total} (${a.rebounds.off}+${a.rebounds.def})`, hn: h.rebounds.total, an: a.rebounds.total },
    { label: 'Asistencias', h: String(h.assists), a: String(a.assists), hn: h.assists, an: a.assists },
    { label: 'Robos', h: String(h.steals), a: String(a.steals), hn: h.steals, an: a.steals },
    { label: 'Tapones', h: String(h.blocks), a: String(a.blocks), hn: h.blocks, an: a.blocks },
    { label: 'Pérdidas', h: String(h.turnovers), a: String(a.turnovers), hn: h.turnovers, an: a.turnovers },
    { label: 'Faltas', h: String(h.fouls), a: String(a.fouls), hn: h.fouls, an: a.fouls },
    { label: 'Puntos en la pintura', h: String(h.pointsPaint), a: String(a.pointsPaint), hn: h.pointsPaint, an: a.pointsPaint },
    { label: 'Puntos en transición', h: String(h.pointsFastBreak), a: String(a.pointsFastBreak), hn: h.pointsFastBreak, an: a.pointsFastBreak },
    { label: 'Puntos de 2ª oportunidad', h: String(h.pointsSecondChance), a: String(a.pointsSecondChance), hn: h.pointsSecondChance, an: a.pointsSecondChance },
    { label: 'Puntos tras pérdida', h: String(h.pointsOffTurnover), a: String(a.pointsOffTurnover), hn: h.pointsOffTurnover, an: a.pointsOffTurnover },
    { label: 'Puntos desde el tiro libre', h: String(h.pointsFromFt), a: String(a.pointsFromFt), hn: h.pointsFromFt, an: a.pointsFromFt },
    { label: 'xFG% (calidad de tiro)', h: fmtPct(h.xfg, 1), a: fmtPct(a.xfg, 1), hn: h.xfg ?? 0, an: a.xfg ?? 0 },
    { label: 'Puntos sobre lo esperado', h: signed(+h.pointsAboveExpected.toFixed(1)), a: signed(+a.pointsAboveExpected.toFixed(1)), hn: Math.abs(h.pointsAboveExpected), an: Math.abs(a.pointsAboveExpected) },
  ];

  const cols: Array<{ key: string; label: string; get: (p: PlayerStats) => number | string; fmt: (p: PlayerStats) => string }> = [
    { key: 'name', label: 'Jugador', get: (p) => p.name, fmt: (p) => p.name },
    { key: 'seconds', label: 'MIN', get: (p) => p.seconds, fmt: (p) => formatMinutes(p.seconds) },
    { key: 'points', label: 'PTS', get: (p) => p.points, fmt: (p) => String(p.points) },
    { key: 'fg', label: 'TC', get: (p) => p.fg.m, fmt: (p) => `${p.fg.m}/${p.fg.a}` },
    { key: 'three', label: 'T3', get: (p) => p.three.m, fmt: (p) => `${p.three.m}/${p.three.a}` },
    { key: 'ft', label: 'TL', get: (p) => p.ft.m, fmt: (p) => `${p.ft.m}/${p.ft.a}` },
    { key: 'fgPct', label: 'TC%', get: (p) => p.fg.pct ?? -1, fmt: (p) => fmtPct(p.fg.pct, 0) },
    { key: 'reb', label: 'REB', get: (p) => p.rebounds.total, fmt: (p) => String(p.rebounds.total) },
    { key: 'ast', label: 'AST', get: (p) => p.assists, fmt: (p) => String(p.assists) },
    { key: 'stl', label: 'ROB', get: (p) => p.steals, fmt: (p) => String(p.steals) },
    { key: 'blk', label: 'TAP', get: (p) => p.blocks, fmt: (p) => String(p.blocks) },
    { key: 'tov', label: 'PER', get: (p) => p.turnovers, fmt: (p) => String(p.turnovers) },
    { key: 'pf', label: 'FP', get: (p) => p.fouls, fmt: (p) => String(p.fouls) },
    { key: 'pm', label: '±', get: (p) => p.plusMinus, fmt: (p) => signed(p.plusMinus) },
    { key: 'streak', label: 'Racha', get: (p) => p.bestStreak, fmt: (p) => String(p.bestStreak) },
  ];
  const sortCol = cols.find((c) => c.key === sortKey) ?? cols[2];
  const boxRows = players
    .filter((p) => p.team === boxTeam)
    .sort((x, y) => {
      const vx = sortCol.get(x);
      const vy = sortCol.get(y);
      if (typeof vx === 'string' || typeof vy === 'string') return String(vx).localeCompare(String(vy)) * sortDir;
      return (vx - vy) * sortDir;
    });
  const clickSort = (key: string) => {
    if (key === sortKey) setSortDir((d) => (d === 1 ? -1 : 1));
    else {
      setSortKey(key);
      setSortDir(key === 'name' ? 1 : -1);
    }
  };

  const totals = useMemo(() => {
    const sum = (side: Side) => {
      const rows = quarters.map((q) => q[side]);
      const fgM = rows.reduce((x, r) => x + r.fg.m, 0);
      const fgA = rows.reduce((x, r) => x + r.fg.a, 0);
      const t3M = rows.reduce((x, r) => x + r.three.m, 0);
      const t3A = rows.reduce((x, r) => x + r.three.a, 0);
      const ftM = rows.reduce((x, r) => x + r.ft.m, 0);
      const ftA = rows.reduce((x, r) => x + r.ft.a, 0);
      return {
        points: rows.reduce((x, r) => x + r.points, 0),
        fg: `${fgM}/${fgA}`,
        three: `${t3M}/${t3A}`,
        ft: `${ftM}/${ftA}`,
        rebounds: rows.reduce((x, r) => x + r.rebounds, 0),
        assists: rows.reduce((x, r) => x + r.assists, 0),
        turnovers: rows.reduce((x, r) => x + r.turnovers, 0),
        fouls: rows.reduce((x, r) => x + r.fouls, 0),
      };
    };
    return { home: sum('home'), away: sum('away') };
  }, [quarters]);

  return (
    <div className="stack">
      <div className="kpi-grid six">
        {kpis.map((k) => (
          <div key={k.label} className="kpi card">
            <div className="kpi-label">{k.label}</div>
            <div className="kpi-dual">
              <span className="home-val">{fmtPct(k.h, 1)}</span>
              <span className="away-val">{fmtPct(k.a, 1)}</span>
            </div>
            <div className="dual-bars">
              <i style={{ width: `${Math.min(100, k.h ?? 0)}%`, background: 'var(--home)' }} />
              <i style={{ width: `${Math.min(100, k.a ?? 0)}%`, background: 'var(--away)' }} />
            </div>
            <div className="kpi-sub">{k.sub}</div>
          </div>
        ))}
      </div>

      <div className="card pad">
        <div className="card-head">
          <h3>Comparativa de equipos</h3>
          <div className="legend-inline">
            <span><TeamDot side="home" /> {teamName('home')}</span>
            <span><TeamDot side="away" /> {teamName('away')}</span>
          </div>
        </div>
        <div className="table-wrap">
          <table className="table cmp-table">
            <thead>
              <tr>
                <th className="num">{teamShort('home')}</th>
                <th className="center">Métrica</th>
                <th>{teamShort('away')}</th>
              </tr>
            </thead>
            <tbody>
              {cmpRows.map((row) => {
                const max = Math.max(row.hn, row.an, 1e-6);
                return (
                  <tr key={row.label}>
                    <td className="num home-cell">
                      <span className="cmp-val">{row.h}</span>
                      <span className="cmp-bar left"><i style={{ width: `${(row.hn / max) * 100}%`, background: 'var(--home)' }} /></span>
                    </td>
                    <td className="center cmp-label">{row.label}</td>
                    <td className="away-cell">
                      <span className="cmp-val">{row.a}</span>
                      <span className="cmp-bar right"><i style={{ width: `${(row.an / max) * 100}%`, background: 'var(--away)' }} /></span>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card pad">
        <div className="card-head">
          <h3>Por cuarto</h3>
          <span className="muted small">Parciales y estadísticas por periodo</span>
        </div>
        <div className="table-wrap">
          <table className="table">
            <thead>
              <tr>
                <th>Cuarto</th>
                <th>Equipo</th>
                <th className="num">PTS</th>
                <th className="num">TC</th>
                <th className="num">T3</th>
                <th className="num">TL</th>
                <th className="num">REB</th>
                <th className="num">AST</th>
                <th className="num">PER</th>
                <th className="num">FP</th>
              </tr>
            </thead>
            <tbody>
              {quarters.map((q) => (
                <Fragment key={q.q}>
                  {(['home', 'away'] as Side[]).map((side, i) => {
                    const row = q[side];
                    return (
                      <tr key={side} className={i === 0 ? 'group-start' : ''}>
                        {i === 0 && <td rowSpan={2} className="lead q-cell">Q{q.q}</td>}
                        <td><span className="team-cell"><TeamDot side={side} /> {teamShort(side)}</span></td>
                        <td className="num"><b>{row.points}</b></td>
                        <td className="num">{row.fg.m}/{row.fg.a}</td>
                        <td className="num">{row.three.m}/{row.three.a}</td>
                        <td className="num">{row.ft.m}/{row.ft.a}</td>
                        <td className="num">{row.rebounds}</td>
                        <td className="num">{row.assists}</td>
                        <td className="num">{row.turnovers}</td>
                        <td className="num">{row.fouls}</td>
                      </tr>
                    );
                  })}
                </Fragment>
              ))}
              {(['home', 'away'] as Side[]).map((side, i) => {
                const t = totals[side];
                return (
                  <tr key={`total-${side}`} className={`total-row ${i === 0 ? 'group-start' : ''}`}>
                    {i === 0 && <td rowSpan={2} className="lead q-cell">Total</td>}
                    <td><span className="team-cell"><TeamDot side={side} /> {teamShort(side)}</span></td>
                    <td className="num"><b>{t.points}</b></td>
                    <td className="num">{t.fg}</td>
                    <td className="num">{t.three}</td>
                    <td className="num">{t.ft}</td>
                    <td className="num">{t.rebounds}</td>
                    <td className="num">{t.assists}</td>
                    <td className="num">{t.turnovers}</td>
                    <td className="num">{t.fouls}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card pad">
        <div className="card-head">
          <h3>Box score por jugador</h3>
          <Segmented
            label="Equipo"
            value={boxTeam}
            onChange={setBoxTeam}
            options={[
              { value: 'home', label: teamShort('home') },
              { value: 'away', label: teamShort('away') },
            ]}
          />
        </div>
        <div className="table-wrap">
          <table className="table box-table">
            <thead>
              <tr>
                {cols.map((c) => (
                  <th key={c.key} className={c.key === 'name' ? '' : 'num'}>
                    <button
                      type="button"
                      className={`sort-btn${sortKey === c.key ? ' active' : ''}`}
                      onClick={() => clickSort(c.key)}
                      aria-label={`Ordenar por ${c.label}`}
                    >
                      {c.label}
                      {sortKey === c.key ? (sortDir === -1 ? ' ↓' : ' ↑') : ''}
                    </button>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {boxRows.map((p) => (
                <tr key={p.playerId}>
                  <td className="lead">
                    <span className="player-cell">
                      <span className="jersey">{p.number}</span>
                      <span>
                        {p.name}
                        <span className="sub">{p.position}{p.starter ? ', titular' : ''}</span>
                      </span>
                    </span>
                  </td>
                  {cols.slice(1).map((c) => (
                    <td key={c.key} className={`num${c.key === 'pm' ? (p.plusMinus >= 0 ? ' good' : ' bad') : ''}`}>
                      {c.fmt(p)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <p className="muted small">Pulsa una cabecera para ordenar. ± es el diferencial de puntos mientras el jugador está en pista; Racha es su mejor serie de aciertos consecutivos.</p>
      </div>

      <div className="two-col">
        <div className="card pad">
          <div className="card-head">
            <h3>Tipo de jugada</h3>
            <span className="muted small">Tiros de campo</span>
          </div>
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Jugada</th>
                  <th className="num">Frec.</th>
                  <th className="num">TCA</th>
                  <th className="num">TC%</th>
                  <th className="num">PPP</th>
                </tr>
              </thead>
              <tbody>
                {playTypes.map((pt) => (
                  <tr key={pt.playType}>
                    <td className="lead">{pt.playType}</td>
                    <td className="num">{pt.frequency.toFixed(0)}%</td>
                    <td className="num">{pt.made}/{pt.attempts}</td>
                    <td className="num"><b>{fmtPct(pt.pct, 0)}</b></td>
                    <td className="num">{pt.ppp?.toFixed(2)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
        <div className="card pad">
          <div className="card-head">
            <h3>Perfil de tiro</h3>
            <span className="muted small">Real vs esperado</span>
          </div>
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Tipo</th>
                  <th className="num">TCA</th>
                  <th className="num">TC%</th>
                  <th className="num">xFG%</th>
                  <th className="num">+/-</th>
                </tr>
              </thead>
              <tbody>
                {profile.map((row) => (
                  <tr key={row.id}>
                    <td className="lead">{row.label}</td>
                    <td className="num">{row.made}/{row.attempts}</td>
                    <td className="num"><b>{fmtPct(row.pct, 0)}</b></td>
                    <td className="num muted">{fmtPct(row.xfg, 0)}</td>
                    <td className={`num ${row.aboveExpected >= 0 ? 'good' : 'bad'}`}>{signed(+row.aboveExpected.toFixed(1))}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
}

// ── Rachas ──────────────────────────────────────────────────────────────────
function MomentumChart({
  momentum,
  runs,
  onJump,
}: {
  momentum: MomentumPoint[];
  runs: Run[];
  onJump: (t: number) => void;
}) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(760);
  const [hover, setHover] = useState<number | null>(null);
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const update = () => setWidth(Math.max(300, Math.round(el.clientWidth)));
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const H = 270;
  const padL = 36;
  const padR = 14;
  const padT = 22;
  const padB = 28;
  const plotW = Math.max(100, width - padL - padR);
  const plotH = H - padT - padB;
  const totalT = MATCH.quarters * MATCH.quarterSeconds;
  const maxAbs = Math.max(10, ...momentum.map((p) => Math.abs(p.diff)));
  const yMax = Math.ceil(maxAbs / 5) * 5;
  const X = (t: number) => padL + (t / totalT) * plotW;
  const Y = (d: number) => padT + (1 - (d + yMax) / (2 * yMax)) * plotH;
  const zeroY = Y(0);
  let line = '';
  momentum.forEach((p, i) => {
    const x = X(p.t).toFixed(1);
    const y = Y(p.diff).toFixed(1);
    line += i === 0 ? `M ${x} ${y}` : ` H ${x} V ${y}`;
  });
  line += ` H ${X(totalT).toFixed(1)}`;
  const area = `${line} L ${X(totalT).toFixed(1)} ${zeroY.toFixed(1)} L ${X(0).toFixed(1)} ${zeroY.toFixed(1)} Z`;
  const yTicks = [-yMax, -yMax / 2, 0, yMax / 2, yMax];
  const bigRuns = runs.filter((r) => r.points >= 8);
  const hoverPoint = hover != null ? momentum[hover] : null;
  const handleMove = (e: React.PointerEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const t = ((x - padL) / plotW) * totalT;
    let best = 0;
    let bestD = Infinity;
    momentum.forEach((p, i) => {
      const d = Math.abs(p.t - t);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    setHover(best);
  };
  return (
    <div className="momentum-wrap" ref={wrapRef}>
      <svg
        width={width}
        height={H}
        role="img"
        aria-label="Gráfico de momentum: diferencia de marcador a lo largo del partido"
        onPointerMove={handleMove}
        onPointerLeave={() => setHover(null)}
        onClick={() => hoverPoint && onJump(hoverPoint.t)}
        style={{ cursor: hoverPoint ? 'pointer' : 'default', display: 'block' }}
      >
        <defs>
          <clipPath id="mom-pos">
            <rect x={padL} y={padT} width={plotW} height={Math.max(0, zeroY - padT)} />
          </clipPath>
          <clipPath id="mom-neg">
            <rect x={padL} y={zeroY} width={plotW} height={Math.max(0, H - padB - zeroY)} />
          </clipPath>
        </defs>
        {yTicks.map((v) => (
          <g key={v}>
            <line
              x1={padL}
              x2={width - padR}
              y1={Y(v)}
              y2={Y(v)}
              stroke="var(--line)"
              strokeWidth={v === 0 ? 1.5 : 1}
              strokeDasharray={v === 0 ? undefined : '3 4'}
            />
            <text x={padL - 6} y={Y(v)} textAnchor="end" dominantBaseline="middle" fontSize="10" fill="var(--ink-muted)" fontWeight={600}>
              {v > 0 ? `+${v}` : v}
            </text>
          </g>
        ))}
        {[0, 1, 2, 3].map((q) => (
          <g key={q}>
            {q > 0 && <line x1={X(q * 600)} x2={X(q * 600)} y1={padT} y2={H - padB} stroke="var(--line)" strokeWidth="1" />}
            <text x={X(q * 600 + 300)} y={H - 8} textAnchor="middle" fontSize="10" fill="var(--ink-muted)" fontWeight={700}>
              Q{q + 1}
            </text>
          </g>
        ))}
        {bigRuns.map((r) => {
          const x0 = X(r.startT);
          const x1 = X(r.endT);
          const w = Math.max(3, x1 - x0);
          const color = r.team === 'home' ? 'var(--home)' : 'var(--away)';
          return (
            <g key={r.id}>
              <rect x={x0} y={padT} width={w} height={plotH} fill={color} opacity="0.1" />
              {w > 30 && (
                <text x={x0 + w / 2} y={padT + 11} textAnchor="middle" fontSize="10" fontWeight="800" fill={color}>
                  {r.points}-0
                </text>
              )}
            </g>
          );
        })}
        <g clipPath="url(#mom-pos)">
          <path d={area} fill="var(--home)" opacity="0.28" />
          <path d={line} fill="none" stroke="var(--home)" strokeWidth="2.2" strokeLinejoin="round" />
        </g>
        <g clipPath="url(#mom-neg)">
          <path d={area} fill="var(--away)" opacity="0.28" />
          <path d={line} fill="none" stroke="var(--away)" strokeWidth="2.2" strokeLinejoin="round" />
        </g>
        {runs
          .filter((r) => r.points >= 6)
          .map((r) => (
            <circle
              key={`d-${r.id}`}
              cx={X(r.endT)}
              cy={Y(r.endScore.home - r.endScore.away)}
              r="3.2"
              fill="var(--surface)"
              stroke={r.team === 'home' ? 'var(--home)' : 'var(--away)'}
              strokeWidth="2"
            />
          ))}
        {hoverPoint && (
          <g pointerEvents="none">
            <line x1={X(hoverPoint.t)} x2={X(hoverPoint.t)} y1={padT} y2={H - padB} stroke="var(--ink-muted)" strokeWidth="1" strokeDasharray="3 3" />
            <circle cx={X(hoverPoint.t)} cy={Y(hoverPoint.diff)} r="4.5" fill="var(--ink)" stroke="var(--surface)" strokeWidth="2" />
          </g>
        )}
      </svg>
      {hoverPoint && (
        <div
          className="mom-tooltip"
          style={{
            left: Math.min(width - 86, Math.max(86, X(hoverPoint.t))),
            top: Math.max(4, Y(hoverPoint.diff) - 48),
          }}
        >
          <b>Q{hoverPoint.q} {formatClock(hoverPoint.clock)}</b>
          <span>{hoverPoint.home}–{hoverPoint.away} ({signed(hoverPoint.diff)})</span>
        </div>
      )}
    </div>
  );
}

export function StreaksTab({
  onJump,
  dataVersion,
}: {
  onJump: (t: number, play: boolean) => void;
  dataVersion?: unknown;
}) {
  const streaks = useMemo(() => computeStreaks(EVENTS, MATCH), [dataVersion]);
  const momentum = useMemo(() => computeMomentum(EVENTS), [dataVersion]);
  const maxRun = streaks.maxRun;
  const bestTeamStreak = (['home', 'away'] as Side[])
    .map((side) => ({ side, streak: streaks.teamMakeStreaks[side] }))
    .filter((x) => x.streak)
    .sort((a, b) => (b.streak?.count ?? 0) - (a.streak?.count ?? 0))[0];
  const longestDrought = streaks.droughts[0];
  const homeBig = streaks.biggestLead.home;
  const awayBig = streaks.biggestLead.away;
  const clutch = streaks.clutch;

  return (
    <div className="stack">
      <div className="card pad">
        <div className="card-head">
          <h3>Momentum del partido</h3>
          <div className="legend-inline">
            <span><TeamDot side="home" /> {teamName('home')}</span>
            <span><TeamDot side="away" /> {teamName('away')}</span>
            <span className="muted small">Diferencia Prat − Hospitalet. Pulsa para ir al replay.</span>
          </div>
        </div>
        <MomentumChart momentum={momentum} runs={streaks.runs} onJump={(t) => onJump(t, true)} />
      </div>

      <div className="kpi-grid">
        <Kpi
          label="Mayor racha (parcial)"
          value={maxRun ? `${maxRun.points}-0` : '–'}
          sub={maxRun ? `${teamName(maxRun.team)}, Q${maxRun.q}, ${formatClock(maxRun.startClock)}–${formatClock(maxRun.endClock)}` : ''}
          accent
        />
        <Kpi
          label="Mayor ventaja"
          value={homeBig.lead >= awayBig.lead ? `+${homeBig.lead}` : `+${awayBig.lead}`}
          sub={homeBig.lead >= awayBig.lead ? `${teamShort('home')}, Q${homeBig.q} (${homeBig.score.home}–${homeBig.score.away})` : `${teamShort('away')}, Q${awayBig.q} (${awayBig.score.home}–${awayBig.score.away})`}
        />
        <Kpi label="Cambios de liderato" value={String(streaks.leadChanges.length)} sub={`${streaks.ties} empates durante el partido`} />
        <Kpi
          label="Mejor racha de aciertos"
          value={bestTeamStreak?.streak ? `${bestTeamStreak.streak.count} seguidos` : '–'}
          sub={bestTeamStreak?.streak ? `${teamShort(bestTeamStreak.side)}, Q${bestTeamStreak.streak.q}` : ''}
        />
        <Kpi
          label="Sequía más larga"
          value={longestDrought ? formatMinutes(longestDrought.durationS) : '–'}
          sub={longestDrought ? `${teamShort(longestDrought.team)} sin anotar, Q${longestDrought.q}` : ''}
        />
        <Kpi
          label="Clutch (últimos 5')"
          value={`${clutch.home.fgm}/${clutch.home.fga} y ${clutch.away.fgm}/${clutch.away.fga}`}
          sub={`${teamShort('home')} ${fmtPct(clutch.home.pct, 0)}, ${teamShort('away')} ${fmtPct(clutch.away.pct, 0)}`}
        />
      </div>

      <div className="card pad">
        <div className="card-head">
          <h3>Parciales (rachas de anotación)</h3>
          <span className="muted small">Rachas de 6 o más puntos sin respuesta</span>
        </div>
        <div className="runs-list">
          {streaks.bigRuns.map((r) => (
            <div key={r.id} className={`run-row ${r.team}`}>
              <div className="run-score" style={{ color: r.team === 'home' ? 'var(--home)' : 'var(--away)' }}>
                {r.points}-0
              </div>
              <div className="run-body">
                <div className="run-title">
                  <TeamDot side={r.team} /> <b>{teamName(r.team)}</b>
                  <span className="muted">Q{r.q}, {formatClock(r.startClock)}–{formatClock(r.endClock)}</span>
                </div>
                <div className="run-sub">
                  {r.startScore.home}–{r.startScore.away} → {r.endScore.home}–{r.endScore.away}.{' '}
                  {r.scorers.map((s) => `${playerName(s.playerId)} ${s.points}`).join(', ')}
                </div>
              </div>
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onJump(r.startT, true)}>
                Ver
              </button>
            </div>
          ))}
        </div>
      </div>

      <div className="two-col">
        <div className="card pad">
          <div className="card-head">
            <h3>Rachas de aciertos por jugador</h3>
            <span className="muted small">Mejor serie consecutiva sin fallar</span>
          </div>
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Jugador</th>
                  <th className="num">Aciertos</th>
                  <th>Cuándo</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {streaks.playerMakeStreaks.slice(0, 10).map((s) => (
                  <tr key={s.playerId}>
                    <td className="lead">
                      <span className="team-cell"><TeamDot side={s.team} /> {playerName(s.playerId)}</span>
                    </td>
                    <td className="num"><b>{s.count}</b></td>
                    <td className="muted">Q{s.q}, {formatClock(MATCH.quarterSeconds - (s.startT - (s.q - 1) * MATCH.quarterSeconds))}</td>
                    <td className="num">
                      <button type="button" className="btn btn-ghost btn-sm" onClick={() => onJump(s.startT, true)}>
                        Ver
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        <div className="card pad">
          <div className="card-head">
            <h3>Sequías y cambios de liderato</h3>
          </div>
          <div className="mini-list">
            {streaks.droughts.map((d, i) => (
              <div key={`dr-${i}`} className="mini-row">
                <Chip tone={d.team === 'home' ? 'home' : 'away'}>{teamShort(d.team)}</Chip>
                <span>
                  <b>{formatMinutes(d.durationS)}</b> sin anotar, Q{d.q}
                </span>
              </div>
            ))}
            {streaks.leadChanges.map((lc, i) => (
              <div key={`lc-${i}`} className="mini-row">
                <Chip tone={lc.to === 'home' ? 'home' : 'away'}>{teamShort(lc.to)}</Chip>
                <span>
                  Cambio de liderato, Q{lc.q} {formatClock(lc.clock)}, <b>{lc.score.home}–{lc.score.away}</b>
                </span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

// ── Jugadas ─────────────────────────────────────────────────────────────────
function eventDescription(ev: (typeof EVENTS)[number]): { title: string; sub: string; tone: 'made' | 'miss' | 'neutral' } {
  if (ev.type === 'shot') {
    const p = playerName(ev.player);
    const made = ev.outcome === 'made';
    if (ev.shotType === 'FT') {
      return {
        title: `${p} ${made ? 'anota' : 'falla'} el tiro libre${ev.ft ? ` (${ev.ft.index}/${ev.ft.total})` : ''}`,
        sub: ev.ft?.fouledBy ? `Falta de ${playerName(ev.ft.fouledBy)}` : '',
        tone: made ? 'made' : 'miss',
      };
    }
    const kind = ev.shotType === '3P' ? 'triple' : 'canasta de 2';
    const extras: string[] = [ZONE_LABELS[ev.zone] ?? ev.zone, ev.playType];
    if (ev.assistedBy) extras.push(`asist. ${playerName(ev.assistedBy)}`);
    if (ev.blockedBy) extras.push(`tapón de ${playerName(ev.blockedBy)}`);
    if (!made && ev.missType) extras.push(MISS_LABELS[ev.missType] ?? ev.missType);
    if (ev.andOne) extras.push('y adicional');
    return {
      title: `${p} ${made ? `anota ${kind}` : `falla ${kind}`}`,
      sub: extras.join(', '),
      tone: made ? 'made' : 'miss',
    };
  }
  if (ev.type === 'rebound') {
    return {
      title: `${playerName(ev.player)} captura rebote ${ev.offDef === 'off' ? 'ofensivo' : 'defensivo'}`,
      sub: '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'turnover') {
    return {
      title: `${playerName(ev.player)}, ${TURNOVER_LABELS[ev.kind] ?? ev.kind}`,
      sub: ev.stolenBy ? `Robo de ${playerName(ev.stolenBy)}` : '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'foul') {
    return {
      title: `${playerName(ev.player)}, ${FOUL_LABELS[ev.kind] ?? ev.kind}`,
      sub: ev.onPlayer ? `Sobre ${playerName(ev.onPlayer)}` : '',
      tone: 'neutral',
    };
  }
  if (ev.type === 'timeout') {
    return { title: `Tiempo muerto ${teamName(ev.team)}`, sub: '', tone: 'neutral' };
  }
  if (ev.type === 'sub') {
    return {
      title: `Cambio ${teamShort(ev.team)}: entra ${playerName(ev.playerIn)}`,
      sub: `Sale ${playerName(ev.playerOut)}`,
      tone: 'neutral',
    };
  }
  if (ev.type === 'action') {
    const label = ACTION_KIND_LABELS[ev.kind] ?? ev.kind;
    const team = teamName(ev.team);
    const dur = ev.tEnd && ev.tEnd > ev.t ? ` · ${(ev.tEnd - ev.t).toFixed(1).replace('.', ',')} s` : '';
    const conf = ev.confidence != null ? ` · confianza ${Math.round(ev.confidence * 100)}%` : '';
    if (ev.kind === 'ataque') {
      return { title: `${team}: ${ev.detail || label}`, sub: `Posesión${dur}${conf}`, tone: 'neutral' };
    }
    if (ev.kind === 'defensa') {
      return { title: `${team}: ${ev.detail || label}`, sub: `Acción defensiva${dur}${conf}`, tone: 'neutral' };
    }
    if (ev.kind === 'rebote') {
      return { title: `${team}: ${ev.detail || label}`, sub: `${label}${conf}`, tone: 'neutral' };
    }
    return { title: ev.detail || label, sub: `${label} · ${team}${dur}${conf}`, tone: 'neutral' };
  }
  return { title: ev.label, sub: '', tone: 'neutral' };
}

const PLAYS_PAGE = 15;
const CLIP_PRE = 2.5;
const CLIP_POST = 2.0;
type PlayEvent = Exclude<MatchEvent, { type: 'period' }>;

function ClipModal({
  event,
  videoUrl,
  jobId,
  onClose,
  onPlayEvent,
}: {
  event: PlayEvent;
  videoUrl: string;
  jobId: string;
  onClose: () => void;
  onPlayEvent: (id: string) => void;
}) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const [ended, setEnded] = useState(false);
  const [clipBusy, setClipBusy] = useState(false);
  const [clipError, setClipError] = useState<string | null>(null);
  const start = Math.max(0, event.t - CLIP_PRE);
  const end = event.t + CLIP_POST;
  const d = eventDescription(event);
  const tone = d.tone === 'made' ? 'made' : d.tone === 'miss' ? 'miss' : 'neutral';

  const playFromStart = () => {
    const v = videoRef.current;
    if (!v) return;
    try {
      v.currentTime = start;
    } catch {
      /* noop */
    }
    setEnded(false);
    void v.play().catch(() => {});
  };

  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    const onMeta = () => playFromStart();
    if (v.readyState >= 1) playFromStart();
    else v.addEventListener('loadedmetadata', onMeta, { once: true });
    return () => v.removeEventListener('loadedmetadata', onMeta);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [event.id]);

  const downloadClip = async () => {
    setClipBusy(true);
    setClipError(null);
    try {
      const clips = await postClips(jobId, [event.id]);
      const found = clips.find((c) => c.id === event.id) ?? clips[0];
      if (!found) throw new Error('El servidor no devolvió el clip');
      const a = document.createElement('a');
      a.href = found.url;
      a.download = `${event.id}.webm`;
      document.body.appendChild(a);
      a.click();
      a.remove();
    } catch (e) {
      setClipError(e instanceof Error ? e.message : 'No se pudo preparar el clip');
    } finally {
      setClipBusy(false);
    }
  };

  return (
    <Modal title="Clip de la jugada" onClose={onClose} wide>
      <div className="clip-head">
        <div>
          <div className="detail-title">{d.title}</div>
          <div className="detail-sub">
            Q{event.q} {formatClock(event.clock)} · {teamName(event.team)} · Marcador {event.scoreAfter.home}–
            {event.scoreAfter.away}
          </div>
        </div>
        <Chip tone={tone}>
          {event.type === 'shot'
            ? event.outcome === 'made'
              ? `+${event.points}`
              : 'Fallo'
            : event.type === 'timeout'
              ? 'Tiempo muerto'
              : event.type === 'sub'
                ? 'Cambio'
                : event.type === 'rebound'
                  ? 'Rebote'
                  : event.type === 'turnover'
                    ? 'Pérdida'
                    : event.type === 'action'
                      ? ACTION_KIND_LABELS[event.kind] ?? 'Acción'
                      : 'Falta'}
        </Chip>
      </div>
      <div className="clip-video-wrap">
        <video
          ref={videoRef}
          key={event.id}
          className="clip-video"
          src={videoUrl}
          controls
          playsInline
          preload="metadata"
          onTimeUpdate={(e) => {
            const v = e.currentTarget;
            if (v.currentTime >= end) {
              v.pause();
              setEnded(true);
            }
          }}
          onPlay={() => setEnded(false)}
          onEnded={() => setEnded(true)}
        />
      </div>
      <div className="clip-meta">
        <span className="muted small">
          Clip: {CLIP_PRE} s antes → {CLIP_POST} s después (Q{event.q} {formatClock(event.clock)})
        </span>
        <button type="button" className="btn btn-secondary btn-sm" onClick={playFromStart}>
          <IconPlay width={13} height={13} /> Reproducir de nuevo
        </button>
      </div>
      {ended && <p className="muted small">Fin del clip. Pulsa «Reproducir de nuevo» para volver a verlo.</p>}
      {d.sub && <p className="muted small">{d.sub}</p>}
      <div className="clip-actions">
        <button
          type="button"
          className="btn btn-primary btn-sm"
          onClick={() => {
            onClose();
            onPlayEvent(event.id);
          }}
        >
          <IconPlay width={14} height={14} /> Ver en replay 3D
        </button>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          onClick={downloadClip}
          disabled={clipBusy || MATCH.status !== 'final'}
          title={MATCH.status !== 'final' ? 'Disponible al terminar el análisis' : undefined}
        >
          <IconDownload width={14} height={14} /> {clipBusy ? 'Preparando clip…' : 'Descargar clip'}
        </button>
      </div>
      {clipError && (
        <div className="error-box" role="alert">
          {clipError}
        </div>
      )}
    </Modal>
  );
}

export function PlaysTab({
  onPlayEvent,
  onPreview,
  videoUrl,
  jobId,
  meta,
  dataVersion,
}: {
  onPlayEvent: (id: string) => void;
  onPreview: (item: ExportItem) => void;
  videoUrl: string;
  jobId: string;
  meta?: MatchMeta;
  dataVersion?: unknown;
}) {
  const [team, setTeam] = useState<'all' | Side>('all');
  const [quarter, setQuarter] = useState<'all' | number>('all');
  const [action, setAction] = useState<string>('all');
  const [outcome, setOutcome] = useState<'all' | 'made' | 'miss'>('all');
  const [player, setPlayer] = useState<string>('all');
  const [zone, setZone] = useState<string>('all');
  const [playType, setPlayType] = useState<string>('all');
  const [expanded, setExpanded] = useState<Record<number, boolean>>({});
  const [exportFormat, setExportFormat] = useState<'csv' | 'json' | 'pdf'>('pdf');
  const [clipEvent, setClipEvent] = useState<PlayEvent | null>(null);
  const [zipBusy, setZipBusy] = useState(false);
  const [zipError, setZipError] = useState<string | null>(null);
  const streaks = useMemo(() => computeStreaks(EVENTS, MATCH), [dataVersion]);
  const runByShot = useMemo(() => {
    const m = new Map<string, Run>();
    for (const r of streaks.runs) if (r.points >= 6) for (const s of r.shots) m.set(s.id, r);
    return m;
  }, [streaks]);

  const changeTeam = (v: 'all' | Side) => {
    setTeam(v);
    if (v !== 'all' && player !== 'all' && PLAYER_IDX.get(player)?.team !== v) setPlayer('all');
  };

  const totalActions = useMemo(() => EVENTS.filter((ev) => ev.type !== 'period').length, [dataVersion]);
  const actionCounts = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const ev of EVENTS) {
      if (ev.type === 'action') counts[ev.kind] = (counts[ev.kind] ?? 0) + 1;
    }
    return counts;
  }, [dataVersion]);
  const detectedActions = useMemo(
    () => ACTION_KIND_ORDER.filter((k) => (actionCounts[k] ?? 0) > 0),
    [actionCounts],
  );

  const filtered = useMemo<PlayEvent[]>(
    () =>
      EVENTS.filter((ev): ev is PlayEvent => {
        if (ev.type === 'period') return false;
        if (team !== 'all' && ev.team !== team) return false;
        if (quarter !== 'all' && ev.q !== quarter) return false;
        if (action !== 'all') {
          if (action.startsWith('action')) {
            if (ev.type !== 'action') return false;
            if (action !== 'action' && ev.kind !== action.slice(7)) return false;
          } else if (action === '2P' || action === '3P' || action === 'FT') {
            if (ev.type !== 'shot' || ev.shotType !== action) return false;
          } else if (ev.type !== action) {
            return false;
          }
        }
        if (outcome !== 'all' && (ev.type !== 'shot' || ev.outcome !== outcome)) return false;
        if (zone !== 'all' && (ev.type !== 'shot' || ev.zone !== zone)) return false;
        if (playType !== 'all' && (ev.type !== 'shot' || ev.playType !== playType)) return false;
        if (player !== 'all') {
          if (ev.type === 'shot' || ev.type === 'rebound' || ev.type === 'turnover' || ev.type === 'foul') {
            if (ev.player !== player) return false;
          } else if (ev.type === 'sub') {
            if (ev.playerIn !== player && ev.playerOut !== player) return false;
          } else {
            return false;
          }
        }
        return true;
      }),
    [team, quarter, action, outcome, zone, playType, player, dataVersion],
  );

  const byQuarter = useMemo(() => {
    const map = new Map<number, PlayEvent[]>();
    for (const ev of filtered) {
      const list = map.get(ev.q) ?? [];
      list.push(ev);
      map.set(ev.q, list);
    }
    return map;
  }, [filtered]);

  const rosterSides: Side[] = team === 'all' ? ['home', 'away'] : [team];
  const slug = (MATCH.id || 'partido').replace(/[^a-z0-9]+/gi, '-').toLowerCase();
  const filterSummary = [
    team === 'all' ? 'Equipo: ambos' : `Equipo: ${teamName(team)}`,
    quarter === 'all' ? 'Cuarto: todos' : `Cuarto: Q${quarter}`,
    action === 'all'
      ? 'Acción: todas'
      : action.startsWith('action')
        ? `Acción: ${action === 'action' ? 'acciones detectadas' : ACTION_KIND_LABELS[action.slice(7)] ?? action}`
        : `Acción: ${action}`,
    outcome === 'all' ? 'Resultado: todos' : `Resultado: ${outcome === 'made' ? 'anotados' : 'fallados'}`,
    player === 'all' ? 'Jugador: todos' : `Jugador: ${playerName(player)}`,
    zone === 'all' ? 'Zona: todas' : `Zona: ${ZONE_LABELS[zone] ?? zone}`,
    playType === 'all' ? 'Tipo de jugada: todos' : `Tipo de jugada: ${playType}`,
  ].join(' · ');

  const exportSelection = () => {
    if (filtered.length === 0) return;
    if (exportFormat === 'pdf') {
      const report = buildActionsPdf(MATCH, filtered, 'Acciones filtradas', meta);
      onPreview({
        id: 'plays-pdf',
        title: 'Acciones filtradas',
        format: 'PDF',
        filename: report.filename,
        mime: 'application/pdf',
        content: '',
        bytes: report.content,
        desc: `Listado de ${filtered.length} acciones filtradas (${filterSummary}).`,
        meta: `${(report.content.length / 1024).toFixed(0)} KB, A4`,
      });
    } else if (exportFormat === 'csv') {
      const csv = eventsToCsv(filtered, MATCH);
      onPreview({
        id: 'plays-csv',
        title: 'Acciones filtradas',
        format: 'CSV',
        filename: `${slug}-acciones-filtradas.csv`,
        mime: 'text/csv',
        content: csv,
        desc: `Una fila por acción filtrada (${filterSummary}).`,
        meta: `${csv.split('\n').length - 1} filas, 10 columnas`,
      });
    } else {
      const payload = {
        schema: 'shotcoach.match.v1',
        generatedAt: new Date().toISOString(),
        match: MATCH,
        filters: { team, quarter, action, outcome, player, zone, playType },
        count: filtered.length,
        events: filtered,
      };
      const json = JSON.stringify(payload, null, 2);
      onPreview({
        id: 'plays-json',
        title: 'Acciones filtradas',
        format: 'JSON',
        filename: `${slug}-acciones-filtradas.json`,
        mime: 'application/json',
        content: json,
        desc: `Acciones filtradas con el partido y los filtros aplicados (${filterSummary}).`,
        meta: `${(json.length / 1024).toFixed(0)} KB, esquema shotcoach.match.v1`,
      });
    }
  };

  const exportClipsZip = async () => {
    if (filtered.length === 0) return;
    setZipBusy(true);
    setZipError(null);
    try {
      const ids = filtered.map((ev) => ev.id);
      for (let i = 0; i < ids.length; i += 60) {
        await postClips(jobId, ids.slice(i, i + 60));
      }
      const res = await fetch(exportZipUrl(jobId, ids), { cache: 'no-store' });
      if (!res.ok) {
        let message = `Error ${res.status}`;
        try {
          const data = await res.json();
          if (data && typeof data.error === 'string') message = data.error;
        } catch {
          /* not JSON */
        }
        throw new Error(message);
      }
      const blob = await res.blob();
      if (!downloadBlob(`${slug}-acciones.zip`, blob)) throw new Error('No se pudo descargar el archivo');
    } catch (e) {
      setZipError(e instanceof Error ? e.message : 'No se pudieron preparar los clips');
    } finally {
      setZipBusy(false);
    }
  };

  const zipReady = MATCH.status === 'final';

  return (
    <div className="stack">
      <div className="card filters-card">
        {detectedActions.length > 0 && (
          <div className="filter-row action-summary">
            <span className="muted small">Acciones detectadas</span>
            <div className="chip-row" role="group" aria-label="Resumen de acciones detectadas">
              {detectedActions.map((k) => {
                const value = `action:${k}`;
                const active = action === value;
                return (
                  <button
                    key={k}
                    type="button"
                    className={`chip chip-btn${active ? ' chip-on' : ''}`}
                    aria-pressed={active}
                    title={`Filtrar por ${ACTION_KIND_LABELS[k] ?? k}`}
                    onClick={() => setAction(active ? 'all' : value)}
                  >
                    {ACTION_KIND_LABELS[k] ?? k} <b>{actionCounts[k]}</b>
                  </button>
                );
              })}
            </div>
            <span className="spacer" />
            <span className="muted small">Pulsa una acción para filtrar las jugadas</span>
          </div>
        )}
        <div className="filter-row">
          <Segmented
            label="Equipo"
            value={team}
            onChange={changeTeam}
            options={[
              { value: 'all', label: 'Ambos' },
              { value: 'home', label: teamShort('home') },
              { value: 'away', label: teamShort('away') },
            ]}
          />
          <Segmented
            label="Cuarto"
            value={quarter}
            onChange={setQuarter}
            options={[
              { value: 'all', label: 'Todos' },
              { value: 1, label: '1C' },
              { value: 2, label: '2C' },
              { value: 3, label: '3C' },
              { value: 4, label: '4C' },
            ]}
          />
          <label className="select-wrap">
            <span className="sr-only">Tipo de acción</span>
            <select value={action} onChange={(e) => setAction(e.target.value)} aria-label="Tipo de acción">
              <option value="all">Todas las acciones</option>
              <option value="2P">T2</option>
              <option value="3P">T3</option>
              <option value="FT">TL</option>
              <option value="rebound">Rebotes</option>
              <option value="turnover">Pérdidas</option>
              <option value="foul">Faltas</option>
              <option value="timeout">Tiempos muertos</option>
              <option value="sub">Cambios</option>
              <option value="action">Acciones detectadas (todas)</option>
              {ACTION_KIND_ORDER.map((k) => (
                <option key={k} value={`action:${k}`}>
                  {ACTION_KIND_LABELS[k] ?? k}
                </option>
              ))}
            </select>
          </label>
          <label className="select-wrap">
            <span className="sr-only">Resultado</span>
            <select value={outcome} onChange={(e) => setOutcome(e.target.value as typeof outcome)} aria-label="Resultado">
              <option value="all">Todos los resultados</option>
              <option value="made">Anotados</option>
              <option value="miss">Fallados</option>
            </select>
          </label>
          <label className="select-wrap">
            <span className="sr-only">Jugador</span>
            <select value={player} onChange={(e) => setPlayer(e.target.value)} aria-label="Jugador">
              <option value="all">Todos los jugadores</option>
              {rosterSides.map((side) => (
                <optgroup key={side} label={teamName(side)}>
                  {MATCH.teams[side].roster.map((p) => (
                    <option key={p.id} value={p.id}>
                      #{p.number} {p.name}
                    </option>
                  ))}
                </optgroup>
              ))}
            </select>
          </label>
          <label className="select-wrap">
            <span className="sr-only">Zona</span>
            <select value={zone} onChange={(e) => setZone(e.target.value)} aria-label="Zona">
              <option value="all">Todas las zonas</option>
              {ZONE_ORDER.map((z) => (
                <option key={z} value={z}>
                  {ZONE_LABELS[z] ?? z}
                </option>
              ))}
            </select>
          </label>
          <label className="select-wrap">
            <span className="sr-only">Tipo de jugada</span>
            <select value={playType} onChange={(e) => setPlayType(e.target.value)} aria-label="Tipo de jugada">
              <option value="all">Todos los tipos de jugada</option>
              {['Sin clasificar', ...PLAY_TYPE_ORDER].map((pt) => (
                <option key={pt} value={pt}>
                  {pt}
                </option>
              ))}
            </select>
          </label>
          <span className="spacer" />
          <span className="muted small tabular">
            {filtered.length} de {totalActions} acciones
          </span>
        </div>
        <div className="filter-row plays-export">
          <span className="muted small">Exportar selección</span>
          <Segmented
            label="Formato"
            value={exportFormat}
            onChange={setExportFormat}
            options={[
              { value: 'pdf', label: 'PDF' },
              { value: 'csv', label: 'CSV' },
              { value: 'json', label: 'JSON' },
            ]}
          />
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={exportSelection}
            disabled={filtered.length === 0}
          >
            <IconEye width={14} height={14} /> Exportar selección ({exportFormat.toUpperCase()})
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={exportClipsZip}
            disabled={zipBusy || filtered.length === 0 || !zipReady}
            title={!zipReady ? 'Disponible al terminar el análisis' : undefined}
          >
            <IconFile width={14} height={14} /> {zipBusy ? 'Preparando clips…' : 'Exportar clips (.zip)'}
          </button>
          {!zipReady && <span className="muted small">Los clips estarán disponibles al terminar el análisis.</span>}
          <span className="spacer" />
          <span className="muted small hide-sm">El .zip incluye acciones.csv, acciones.json, partido.json y un clip por acción.</span>
        </div>
        {zipError && (
          <div className="error-box" role="alert">
            {zipError}
          </div>
        )}
      </div>

      {[1, 2, 3, 4].map((q) => {
        const list = byQuarter.get(q);
        if (!list || list.length === 0) return null;
        const isOpen = Boolean(expanded[q]);
        const visible = isOpen ? list : list.slice(0, PLAYS_PAGE);
        const hidden = list.length - visible.length;
        return (
          <div key={q} className="card pad">
            <div className="card-head">
              <h3>{q}º cuarto</h3>
              <span className="muted small">{list.length} acciones</span>
            </div>
            <div className="plays-list">
              {visible.map((ev) => {
                const d = eventDescription(ev);
                const run = ev.type === 'shot' ? runByShot.get(ev.id) : undefined;
                return (
                  <div key={ev.id} className="play-row">
                    <span className="play-clock">{formatClock(ev.clock)}</span>
                    <span className={`play-mark ${d.tone}`} aria-hidden="true" />
                    <span className="play-main">
                      <span className="play-title">
                        <TeamDot side={ev.team} /> {d.title}
                      </span>
                      {d.sub && <span className="play-sub">{d.sub}</span>}
                    </span>
                    <span className="play-tags">
                      {ev.type === 'shot' && (
                        <Chip tone={ev.outcome === 'made' ? 'made' : 'miss'}>
                          {ev.outcome === 'made' ? `+${ev.points}` : 'Fallo'}
                        </Chip>
                      )}
                      {run && <Chip tone="gold">{run.points}-0</Chip>}
                      {ev.type === 'shot' && ev.flags.clutch && <Chip tone="brand">Clutch</Chip>}
                      {ev.type === 'shot' && ev.flags.fastBreak && <Chip>Transición</Chip>}
                      {ev.type === 'shot' && ev.flags.secondChance && <Chip>2ª op.</Chip>}
                      {ev.type === 'action' && (
                        <Chip tone={ev.kind === 'bloqueo_directo' ? 'gold' : ev.kind === 'ataque' ? 'brand' : undefined}>
                          {ACTION_KIND_LABELS[ev.kind] ?? ev.kind}
                        </Chip>
                      )}
                    </span>
                    <span className="play-score">
                      {ev.scoreAfter.home}–{ev.scoreAfter.away}
                    </span>
                    <span className="play-actions">
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm play-clip-btn"
                        onClick={() => setClipEvent(ev)}
                      >
                        <IconVideo width={13} height={13} /> Ver clip
                      </button>
                      <button
                        type="button"
                        className="btn btn-ghost btn-sm play-3d"
                        onClick={() => onPlayEvent(ev.id)}
                        title="Ver en replay 3D"
                        aria-label="Ver en replay 3D"
                      >
                        <IconPlay width={13} height={13} />
                      </button>
                    </span>
                  </div>
                );
              })}
            </div>
            {list.length > PLAYS_PAGE && (
              <div className="plays-more">
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => setExpanded((prev) => ({ ...prev, [q]: !isOpen }))}
                >
                  {isOpen ? 'Mostrar menos' : `Mostrar ${hidden} acciones más`}
                </button>
              </div>
            )}
          </div>
        );
      })}
      {filtered.length === 0 && (
        <div className="card hint-card">
          <IconInfo />
          <div>
            <b>Sin acciones con estos filtros</b>
            <p className="muted small">Prueba a ampliar el equipo, el cuarto, el jugador o el tipo de acción.</p>
          </div>
        </div>
      )}
      {clipEvent && (
        <ClipModal
          event={clipEvent}
          videoUrl={videoUrl}
          jobId={jobId}
          onClose={() => setClipEvent(null)}
          onPlayEvent={onPlayEvent}
        />
      )}
    </div>
  );
}

// ── Datos / export ──────────────────────────────────────────────────────────
export const PIPELINE = [
  { title: 'Escaneo del vídeo', desc: 'Detección del balón (modelo PTZ entrenado con esta cámara, D-FINE de baloncesto, YOLOv8n o color HSV) y, con cámara móvil PTZ, seguimiento del encuadre por homografía sobre el parqué (SIFT + RANSAC) para llevar cada fotograma al de referencia.' },
  { title: 'Segmentación de vuelos', desc: 'Los puntos del balón se agrupan en vuelos y se ajusta la parábola de cada uno; pases y botes se descartan.' },
  { title: 'Clasificación de tiros', desc: 'Reconstrucción 3D del vuelo con la cámara calibrada: anotado o fallado por geometría balón-aro y tipo de fallo.' },
  { title: 'Posición y métricas', desc: 'Homografía de la pintura, altura de salida, distancia, zona, ángulo de entrada, tiempo de vuelo y xFG.' },
  { title: 'Acciones', desc: 'Con el detector de personas (D-FINE) se siguen los jugadores, con cámara fija o móvil, y se detectan ataques, defensa al balón, bloqueos directos e indirectos, saques de banda y de fondo, cortes, pases, rebotes y pérdidas.' },
  { title: 'Generación del dataset', desc: 'Eventos de tiro y de acción, marcador, cuartos y match.json listo para la interfaz, la revisión y la exportación.' },
];

const SHOT_SCHEMA: Array<{ group: string; fields: string }> = [
  { group: 'Identificación', fields: 'id, cuarto, reloj del cuarto, tiempo del partido (s)' },
  { group: 'Contexto', fields: 'equipo, jugador, resultado (anotado/fallado), puntos (1/2/3), tipo (T2/T3/TL), zona (11 zonas + TL), tipo de jugada, asistencia, tapón, tipo de fallo, reloj de posesión, transición, 2ª oportunidad, tras pérdida, clutch' },
  { group: 'Posición', fields: 'coordenadas de pista en metros (courtX, courtZ), coordenadas normalizadas (u, v), distancia al aro (m), objetivo del tiro, marcador tras el tiro' },
  { group: 'Parábola', fields: 'altura de salida (m), apex (m), distancia del apex (m), ángulo de entrada (°), ángulo de salida (°), tiempo de vuelo (s), tipo de arco, curva muestreada (x, y) en metros' },
  { group: 'Calidad de tiro', fields: 'xFG del tiro (%), puntos sobre lo esperado, confianza del ajuste' },
  { group: 'Acciones', fields: 'tipo (ataque, defensa, bloqueo directo/indirecto, banda, fondo, corte, pase, rebote, pérdida), detalle, equipo, inicio y fin (s), confianza, posición en pista' },
];

export function DataTab({
  onPreview,
  meta,
  dataVersion,
}: {
  onPreview: (item: ExportItem) => void;
  meta?: MatchMeta;
  dataVersion?: unknown;
}) {
  const exports = useMemo<ExportItem[]>(() => {
    const full = buildFullExport(MATCH, EVENTS);
    const json = JSON.stringify(full, null, 2);
    const shotsCsv = shotsToCsv(EVENTS, MATCH);
    const eventsCsv = eventsToCsv(EVENTS, MATCH);
    const boxCsv = boxScoreToCsv(EVENTS, MATCH);
    const report = buildMatchReportPdf(MATCH, EVENTS, meta);
    const shots = EVENTS.filter(isShot);
    const slug = (MATCH.id || 'partido').replace(/[^a-z0-9]+/gi, '-').toLowerCase();
    return [
      {
        id: 'pdf',
        title: 'Informe del partido',
        format: 'PDF',
        filename: report.filename,
        mime: 'application/pdf',
        content: '',
        bytes: report.content,
        desc: 'Informe listo para imprimir o compartir: marcador, parciales, comparativa de equipos, mejores jugadores, mapa de tiro a pista completa, zonas, perfil, box score, listado de tiros y notas.',
        meta: `${(report.content.length / 1024).toFixed(0)} KB, A4`,
      },
      {
        id: 'json',
        title: 'Partido completo',
        format: 'JSON',
        filename: `${slug}.json`,
        mime: 'application/json',
        content: json,
        desc: `Partido, ${EVENTS.length} eventos, ${shots.length} tiros con parábola muestreada, estadísticas de equipo y jugador, zonas, cuartos, rachas, momentum y resumen.`,
        meta: `${(json.length / 1024).toFixed(0)} KB, esquema shotcoach.match.v1`,
      },
      {
        id: 'shots',
        title: 'Tiros con parábola',
        format: 'CSV',
        filename: `${slug}-tiros.csv`,
        mime: 'text/csv',
        content: shotsCsv,
        desc: 'Una fila por tiro: contexto, resultado, zona, coordenadas, distancia, tipo de jugada, asistencia, tapón, xFG y métricas de la parábola.',
        meta: `${shotsCsv.split('\n').length - 1} filas, 31 columnas`,
      },
      {
        id: 'events',
        title: 'Jugadas (play-by-play)',
        format: 'CSV',
        filename: `${slug}-jugadas.csv`,
        mime: 'text/csv',
        content: eventsCsv,
        desc: 'Una fila por evento: tiros (y las jugadas que se añadan en la revisión), con el marcador resultante.',
        meta: `${eventsCsv.split('\n').length - 1} filas, 10 columnas`,
      },
      {
        id: 'box',
        title: 'Box score por jugador',
        format: 'CSV',
        filename: `${slug}-boxscore.csv`,
        mime: 'text/csv',
        content: boxCsv,
        desc: 'Una fila por jugador: minutos, puntos, TC, T2, T3, TL, rebotes, asistencias, robos, tapones, pérdidas, faltas, ±, racha y xFG.',
        meta: `${boxCsv.split('\n').length - 1} filas, 25 columnas`,
      },
    ];
  }, [meta, dataVersion]);

  const shots = EVENTS.filter(isShot);
  const players = MATCH.teams.home.roster.length + MATCH.teams.away.roster.length;

  return (
    <div className="stack">
      <div className="card hero-card">
        <div>
          <h3>Extrae todos los datos del partido</h3>
          <p className="muted">
            Todo lo que se ve en el análisis sale de un único dataset: descárgalo en PDF para compartirlo, o en JSON y
            CSV para llevarlo a tu hoja de cálculo, a tu base de datos o a otra herramienta.
          </p>
          <div className="chip-row">
            <Chip tone="brand">{shots.length} tiros</Chip>
            <Chip tone="brand">{EVENTS.length} eventos</Chip>
            <Chip tone="brand">{players} jugadores</Chip>
            <Chip tone="brand">12 zonas</Chip>
            <Chip tone="brand">Parábolas muestreadas</Chip>
            <Chip tone="brand">Rachas y momentum</Chip>
          </div>
        </div>
      </div>

      <div className="export-grid">
        {exports.map((item) => (
          <div key={item.id} className="card pad export-card">
            <div className="export-top">
              <span className="format-badge">{item.format}</span>
              <span className="muted small">{item.meta}</span>
            </div>
            <h3>{item.title}</h3>
            <p className="muted small">{item.desc}</p>
            <div className="export-actions">
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => onPreview(item)}>
                <IconEye width={14} height={14} /> {item.bytes ? 'Vista previa' : 'Ver datos'}
              </button>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() =>
                  item.bytes
                    ? downloadBytes(item.filename, item.bytes, item.mime)
                    : downloadText(item.filename, item.content, item.mime)
                }
              >
                <IconDownload width={14} height={14} /> Descargar
              </button>
            </div>
          </div>
        ))}
      </div>

      <div className="two-col">
        <div className="card pad">
          <div className="card-head">
            <h3>Qué se extrae de cada tiro</h3>
            <span className="muted small">Esquema de datos</span>
          </div>
          <div className="schema-list">
            {SHOT_SCHEMA.map((row) => (
              <div key={row.group} className="schema-row">
                <b>{row.group}</b>
                <span className="muted small">{row.fields}</span>
              </div>
            ))}
          </div>
        </div>
        <div className="card pad">
          <div className="card-head">
            <h3>Del vídeo a los datos</h3>
            <span className="muted small">Pipeline de extracción</span>
          </div>
          <ol className="pipeline-list">
            {PIPELINE.map((s, i) => (
              <li key={s.title}>
                <span className="stage-num">{i + 1}</span>
                <span>
                  <b>{s.title}</b>
                  <span className="muted small block">{s.desc}</span>
                </span>
              </li>
            ))}
          </ol>
        </div>
      </div>

      <div className="note-card">
        <IconInfo width={16} height={16} />
        <p className="small">
          <b>Datos extraídos del vídeo subido.</b> Solo se infieren tiros a partir del vuelo del balón y su geometría
          respecto al aro calibrado. El equipo, el jugador, el tipo de jugada y los tiros libres se asignan en la
          revisión; no se inventan rebotes, faltas ni pérdidas. La altura de salida se estima con la cámara
          reconstruida a partir de las 4 esquinas de la pintura.
        </p>
      </div>
    </div>
  );
}
