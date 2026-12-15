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
    expect(html).toContain('setup-panel');
  });

  it('keeps the continue action gated until guidance is ready', () => {
    const html = render(STREAM);
    expect(html).toMatch(/<button[^>]*disabled[^>]*>(?:(?!<\/button>)[\s\S])*Tot a punt/);
  });

  it('shows the stability and hoop checks while the stream is live', () => {
    const html = render(STREAM);
    expect(html).toContain('Mantén el mòbil quiet');
    expect(html).toContain('Enfoca el cèrcol dins la zona «Arc i cèrcol»');
  });

  it('offers the manual escape when guidance is not ready', () => {
    const html = render(STREAM);
    expect(html).toContain('Continuar igual (sense comprovació)');
  });

  it('does not offer the escape before a camera stream exists', () => {
    const html = render(null);
    expect(html).not.toContain('Continuar igual');
  });
});
