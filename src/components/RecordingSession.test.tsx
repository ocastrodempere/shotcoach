import { renderToString } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { RecordingSession } from './RecordingSession';

const STREAM = {} as MediaStream;
const noop = () => undefined;

function render() {
  return renderToString(
    <RecordingSession stream={STREAM} calibration={null} onFinish={noop} />,
  );
}

describe('RecordingSession fullscreen layout', () => {
  it('renders as a full-viewport screen with controls inside it', () => {
    const html = render();
    expect(html).toContain('recording-screen');
    expect(html).toContain('recording-controls');
    expect(html).toContain('Encistellat');
    expect(html).toContain('Fallat');
    // Audio stop lives inside the recording screen header.
    expect(html).toContain('Aturar àudio');
  });
});
