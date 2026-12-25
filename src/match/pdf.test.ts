import { describe, expect, it } from 'vitest';
import type { Match, ShotEvent } from './analytics';
import { buildActionsPdf, buildMatchReportPdf } from './pdf';

function makeMatch(): Match {
  return {
    id: 'test-match',
    date: '2026-12-14',
    competition: 'Liga EBA',
    venue: 'Pabellón de prueba',
    quarterSeconds: 600,
    quarters: 4,
    status: 'final',
    teams: {
      home: {
        id: 'home',
        name: 'CB Prat',
        short: 'PRA',
        color: '#0054a6',
        coach: '',
        roster: [
          { id: 'home-1', number: 7, name: 'Juan Pérez', position: 'Base', starter: true, heightM: 1.85 },
          { id: 'home-2', number: 10, name: 'Marc Soler', position: 'Alero', starter: true, heightM: 1.95 },
        ],
      },
      away: {
        id: 'away',
        name: "CB L'Hospitalet",
        short: 'HOS',
        color: '#3f4a56',
        coach: '',
        roster: [{ id: 'away-1', number: 4, name: 'Pau Vidal', position: 'Pívot', starter: true, heightM: 2.02 }],
      },
    },
    starters: { home: ['home-1', 'home-2'], away: ['away-1'] },
    finalScore: { home: 3, away: 0 },
    quarterScores: [{ q: 1, home: 3, away: 0 }],
  };
}

function makeShot(overrides: Partial<ShotEvent>): ShotEvent {
  return {
    id: 's-001',
    type: 'shot',
    t: 10,
    tEnd: 11.2,
    q: 1,
    clock: 590,
    team: 'home',
    player: 'home-1',
    outcome: 'made',
    points: 3,
    shotType: '3P',
    zone: 'three_c',
    u: 0.5,
    v: 0.6,
    distanceM: 7.1,
    playType: 'Transición',
    parabola: {
      releaseHeightM: 2.1,
      apexHeightM: 4.6,
      apexDistanceM: 3.9,
      entryAngleDeg: 45,
      releaseAngleDeg: 52,
      flightTimeS: 1.2,
      arcType: 'normal',
      targetDistanceM: 7.1,
      xfg: 0.35,
    },
    flags: { fastBreak: false, secondChance: false, offTurnover: false, clutch: false },
    shotClock: 10,
    scoreAfter: { home: 3, away: 0 },
    courtX: 0,
    courtZ: 8.6,
    targetCourtX: 0,
    targetCourtZ: 1.57,
    ...overrides,
  };
}

function checkPdf(bytes: Uint8Array) {
  const text = new TextDecoder('latin1').decode(bytes);
  expect(text.startsWith('%PDF-1.4')).toBe(true);
  expect(text.trimEnd().endsWith('%%EOF')).toBe(true);
  expect(text).toContain('/Type /Catalog');
  expect(text).toContain('/Type /Pages');
  const startxref = Number(text.slice(text.lastIndexOf('startxref') + 9).trim().split(/\s/)[0]);
  expect(text.slice(startxref, startxref + 4)).toBe('xref');
  const xref = text.slice(startxref);
  const entries = [...xref.matchAll(/^(\d{10}) 00000 n $/gm)].map((m) => Number(m[1]));
  expect(entries.length).toBeGreaterThan(5);
  entries.forEach((offset, i) => {
    expect(text.slice(offset, offset + 12)).toMatch(new RegExp(`^${i + 1} 0 obj`));
  });
  const streamRe = /<< \/Length (\d+) >>\nstream\n/g;
  let m: RegExpExecArray | null;
  let streams = 0;
  while ((m = streamRe.exec(text))) {
    const len = Number(m[1]);
    const start = m.index + m[0].length;
    expect(text.slice(start + len, start + len + 10)).toBe('\nendstream');
    streams += 1;
  }
  expect(streams).toBeGreaterThan(0);
  expect(text).toContain('/Subtype /TrueType');
  expect(text).toContain('/BaseFont /Barlow-Regular');
  expect(text).toContain('/BaseFont /BarlowCondensed-ExtraBold');
  expect(text).toContain('/FontFile2');
  expect(text).toContain('/Subtype /Image');
  expect(text).toContain('/SMask');
}

function pageCount(bytes: Uint8Array): number {
  const text = new TextDecoder('latin1').decode(bytes);
  const match = text.match(/\/Type \/Pages \/Kids \[[^\]]*\] \/Count (\d+)/);
  return match ? Number(match[1]) : 0;
}

describe('PDF report', () => {
  it('builds a valid match report with both hoops and both teams', () => {
    const match = makeMatch();
    const events = [
      makeShot({ id: 's-001', team: 'home', player: 'home-1' }),
      makeShot({
        id: 's-002',
        t: 30,
        q: 1,
        clock: 570,
        team: 'away',
        player: 'away-1',
        outcome: 'miss',
        points: 2,
        shotType: '2P',
        zone: 'paint_center',
        courtX: 1.2,
        courtZ: 3.1,
        scoreAfter: { home: 3, away: 0 },
      }),
    ];
    const report = buildMatchReportPdf(match, events);
    expect(report.filename).toBe('test-match-informe.pdf');
    checkPdf(report.content);
    const text = new TextDecoder('latin1').decode(report.content);
    expect(text).toContain('CB Prat');
    expect(text).toContain('Mapa de tiro');
    expect(text).toContain('Box score');
    expect(text).toContain('Listado completo de tiros');
    expect(text).toContain('Mejores jugadores');
    expect(text).toContain('Parciales por cuarto');
    expect(text).toContain('Claves del partido');
    expect(text).toContain('Comparativa de equipos');
    expect(text).toContain('Por cuarto');
    expect(text).toContain('Perfil de tiro');
    expect(text).toContain('Tipo de jugada');
    expect(text).toContain('Notas');
    expect(text).toContain('Ángulo');
    expect(text).toContain('Página 1 /');
    expect(text).toContain('0.945 0.933 0.898 rg');
  });

  it('builds a filtered actions PDF', () => {
    const match = makeMatch();
    const events = [makeShot({ id: 's-001', team: 'home', player: 'home-1' })];
    const report = buildActionsPdf(match, events, 'Acciones filtradas');
    expect(report.filename).toBe('test-match-acciones.pdf');
    checkPdf(report.content);
    const text = new TextDecoder('latin1').decode(report.content);
    expect(text).toContain('Play by play');
    expect(text).toContain('Acciones filtradas');
    expect(text).toContain('1º cuarto');
    expect(text).toContain('Página 1 /');
  });

  it('paginates long play-by-play lists and keeps the quarter heading', () => {
    const match = makeMatch();
    const events = Array.from({ length: 90 }, (_, i) =>
      makeShot({
        id: `s-${i}`,
        t: i * 5,
        q: Math.min(4, Math.floor(i / 23) + 1),
        clock: 600 - (i % 23) * 20,
        outcome: i % 2 === 0 ? 'made' : 'miss',
        scoreAfter: { home: Math.floor(i / 2), away: 0 },
      }),
    );
    const report = buildActionsPdf(match, events, 'Acciones filtradas');
    checkPdf(report.content);
    const text = new TextDecoder('latin1').decode(report.content);
    expect(pageCount(report.content)).toBeGreaterThan(1);
    expect(text).toContain('cont.');
    expect(text).toContain('Página 2 /');
  });
});
