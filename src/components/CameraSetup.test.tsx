import { renderToString } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { CameraSetup } from './CameraSetup';

const STREAM = {} as MediaStream;
const noop = () => undefined;

function render(stream: MediaStream | null) {
  return renderToString(
    <CameraSetup
      stream={stream}
      status={stream ? 'ready' : 'idle'}
      error={null}
      onStartCamera={noop}
      onReady={noop}
      onBack={noop}
    />,
  );
}

describe('CameraSetup', () => {
  it('renders the camera as a dedicated full-viewport setup screen', () => {
    const html = render(STREAM);
    expect(html).toContain('setup-screen');
    expect(html).toContain('setup-camera__video');
  });

  it('offers the audio configuration entry point', () => {
    const html = render(STREAM);
    expect(html).toContain('Configuració d');
  });

  it('offers camera zoom presets when the stream is live', () => {
    const html = render(STREAM);
    expect(html).toContain('0.5×');
    expect(html).toContain('1×');
    expect(html).toContain('2×');
  });

  it('keeps the continue action gated until guidance is ready', () => {
    const html = render(STREAM);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>(?:(?!<\/button>)[\s\S])*Començar/);
  });

  it('shows only the compact stability and hoop checks while the stream is live', () => {
    const html = render(STREAM);
    expect(html).toContain('Mantén quiet');
    expect(html).toContain('Enfoca el cèrcol');
    expect(html).not.toContain('Abans de començar');
    expect(html).not.toContain('Col·loca el mòbil en horitzontal');
  });

  it('offers the manual escape when guidance is not ready', () => {
    const html = render(STREAM);
    expect(html).toContain('Continuar igual');
  });

  it('does not offer the escape before a camera stream exists', () => {
    const html = render(null);
    expect(html).not.toContain('Continuar igual');
  });
});
