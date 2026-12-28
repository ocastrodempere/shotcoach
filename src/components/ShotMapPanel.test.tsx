import { renderToString } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { RimEllipse } from '../lib/cameraGuidance';
import type { ShotEvent } from '../lib/session';
import { ShotMapPanel } from './ShotMapPanel';

const RIM: RimEllipse = { cx: 0.5965, cy: 0.4183, rx: 0.015, ry: 0.0067 };

const EVENTS: ShotEvent[] = [
  { id: 'a', outcome: 'made', elapsedMs: 21_000, releaseX: 0.41, releaseY: 0.57 },
  { id: 'b', outcome: 'miss', elapsedMs: 30_000, releaseX: 0.42, releaseY: 0.56 },
  { id: 'c', outcome: 'made', elapsedMs: 45_000 },
];

function render(events: ShotEvent[], rim: RimEllipse | null) {
  return renderToString(
    <ShotMapPanel
      events={events}
      rim={rim}
      frameAspect={16 / 9}
      stamp="20261215120000"
      startedAt="2026-12-15T12:00:00.000Z"
    />,
  );
}

describe('ShotMapPanel', () => {
  it('renders the interactive shot map, calibration controls and PNG download', () => {
    const html = render(EVENTS, RIM).replace(/<!-- -->/g, '');
    expect(html).toContain('Mapa de tirs');
    expect(html).toContain('Descarregar PNG');
    expect(html).toContain('Tir de referència');
    expect(html).toContain('Tir lliure · 4,6 m');
    expect(html).toContain('Línia de 3 · 6,75 m');
    expect(html).toContain('Mig camp · 12,4 m');
    expect(html).toContain('<canvas');
    expect(html).toContain('1 tir marcat manualment no té posició');
    // The positioned reference option lists detected shots.
    expect(html).toContain('Tir 1 · encistellat');
    expect(html).toContain('Tir 2 · fallat');
  });

  it('explains how to get a map when the session has no rim calibration', () => {
    const html = render(EVENTS, null);
    expect(html).toContain('El mapa de tirs necessita la calibració del cèrcol');
    expect(html).not.toContain('Descarregar PNG');
  });

  it('explains that manual-only shots cannot be placed on the map', () => {
    const html = render([{ id: 'm', outcome: 'made', elapsedMs: 1000 }], RIM);
    expect(html).toContain('Encara no hi ha tirs amb posició');
    expect(html).not.toContain('Descarregar PNG');
  });
});
