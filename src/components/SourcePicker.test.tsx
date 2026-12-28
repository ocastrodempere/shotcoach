import { renderToString } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { SourcePicker } from './SourcePicker';

describe('SourcePicker', () => {
  it('shows the pavilion camera as coming soon and disabled', () => {
    const html = renderToString(<SourcePicker onSelectDevice={() => undefined} />);

    expect(html).toContain('Càmera del pavelló');
    expect(html).toContain('Pròximament');
    expect(html).toContain('Només per a la pista central');
    expect(html).toMatch(/disabled/);
  });

  it('offers this device camera as the available option', () => {
    const html = renderToString(<SourcePicker onSelectDevice={() => undefined} />);

    expect(html).toContain('Càmera del mòbil');
    expect(html).toContain('Grava amb aquest dispositiu');
  });
});
