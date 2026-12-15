import { describe, expect, it, vi } from 'vitest';
import {
  ShotAudioEngine,
  reportText,
  shouldReport,
  type ShotSoundPreset,
} from './audioAlerts';

describe('reportText / shouldReport', () => {
  it('builds the periodic report phrase in Catalan', () => {
    expect(reportText(27, 50)).toBe('27 de 50 encistellats');
    expect(reportText(0, 50)).toBe('0 de 50 encistellats');
  });

  it('reports only on exact multiples of the interval', () => {
    expect(shouldReport(50, 50)).toBe(true);
    expect(shouldReport(100, 50)).toBe(true);
    expect(shouldReport(49, 50)).toBe(false);
    expect(shouldReport(0, 50)).toBe(false);
    expect(shouldReport(50, 0)).toBe(false);
  });
});

interface FakeNodes {
  oscillators: Array<{
    type: string;
    frequency: {
      value: number;
      setValueAtTime: ReturnType<typeof vi.fn>;
      exponentialRampToValueAtTime: ReturnType<typeof vi.fn>;
    };
    connect: ReturnType<typeof vi.fn>;
    start: ReturnType<typeof vi.fn>;
    stop: ReturnType<typeof vi.fn>;
  }>;
  sources: Array<{ buffer: unknown; connect: ReturnType<typeof vi.fn>; start: ReturnType<typeof vi.fn> }>;
  filters: Array<{ type: string; frequency: { value: number }; connect: ReturnType<typeof vi.fn> }>;
}

function fakeContext() {
  const nodes: FakeNodes = { oscillators: [], sources: [], filters: [] };
  const ctx = {
    currentTime: 10,
    state: 'running',
    destination: {},
    resume: vi.fn(() => Promise.resolve()),
    createGain: () => ({
      gain: { value: 0, setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() },
      connect: vi.fn(),
    }),
    createOscillator: () => {
      const osc = {
        type: '',
        frequency: {
          value: 0,
          setValueAtTime: vi.fn(),
          exponentialRampToValueAtTime: vi.fn(),
        },
        connect: vi.fn(),
        start: vi.fn(),
        stop: vi.fn(),
      };
      nodes.oscillators.push(osc);
      return osc;
    },
    createBiquadFilter: () => {
      const f = {
        type: '',
        frequency: { value: 0, setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() },
        Q: { value: 0 },
        connect: vi.fn(),
      };
      nodes.filters.push(f);
      return f;
    },
    createBufferSource: () => {
      const src = { buffer: null as unknown, connect: vi.fn(), start: vi.fn(), stop: vi.fn() };
      nodes.sources.push(src);
      return src;
    },
    createBuffer: (_ch: number, len: number) => ({ getChannelData: () => new Float32Array(len) }),
  };
  return { ctx: ctx as unknown as AudioContext, nodes };
}

describe('ShotAudioEngine presets', () => {
  it('plays a beep as a started 880 Hz oscillator', () => {
    const { ctx, nodes } = fakeContext();
    const engine = new ShotAudioEngine({ createContext: () => ctx });
    expect(engine.playPreset('beep')).toBe(true);
    expect(nodes.oscillators).toHaveLength(1);
    expect(nodes.oscillators[0].frequency.setValueAtTime).toHaveBeenCalledWith(880, expect.any(Number));
    expect(nodes.oscillators[0].start).toHaveBeenCalled();
    expect(nodes.oscillators[0].stop).toHaveBeenCalled();
  });

  it('plays a thud as a pitch-dropping oscillator', () => {
    const { ctx, nodes } = fakeContext();
    const engine = new ShotAudioEngine({ createContext: () => ctx });
    engine.playPreset('thud');
    expect(nodes.oscillators[0].frequency.setValueAtTime).toHaveBeenCalledWith(180, expect.any(Number));
    expect(nodes.oscillators[0].frequency.exponentialRampToValueAtTime).toHaveBeenCalledWith(
      55,
      expect.any(Number),
    );
  });

  it('plays a swish as filtered noise, and none creates no nodes', () => {
    const { ctx, nodes } = fakeContext();
    const engine = new ShotAudioEngine({ createContext: () => ctx });
    expect(engine.playPreset('swish')).toBe(true);
    expect(nodes.sources).toHaveLength(1);
    expect(nodes.filters[0].type).toBe('bandpass');
    const oscsBefore = nodes.oscillators.length;
    expect(engine.playPreset('none')).toBe(false);
    expect(nodes.oscillators).toHaveLength(oscsBefore);
  });

  it('chime plays two tones', () => {
    const { ctx, nodes } = fakeContext();
    const engine = new ShotAudioEngine({ createContext: () => ctx });
    const preset: ShotSoundPreset = 'chime';
    engine.playPreset(preset);
    expect(nodes.oscillators.length).toBeGreaterThanOrEqual(2);
  });
});

describe('ShotAudioEngine speech', () => {
  function fakeSpeech() {
    const spoken: Array<{ text: string; lang: string; voice?: { lang: string } }> = [];
    const synth = {
      getVoices: () => [{ lang: 'es-ES' }, { lang: 'ca-ES' }],
      speak: vi.fn((u: { text: string; lang: string; voice?: { lang: string } }) => spoken.push(u)),
      cancel: vi.fn(),
    };
    class FakeUtterance {
      text: string;
      lang = '';
      voice?: { lang: string };
      rate = 1;
      constructor(text: string) {
        this.text = text;
      }
    }
    return { synth: synth as unknown as SpeechSynthesis, spoken, FakeUtterance };
  }

  it('speaks with a Catalan voice when available and stop cancels', () => {
    const { synth, spoken, FakeUtterance } = fakeSpeech();
    vi.stubGlobal('SpeechSynthesisUtterance', FakeUtterance);
    try {
      const { ctx } = fakeContext();
      const engine = new ShotAudioEngine({ createContext: () => ctx, speech: () => synth });
      expect(engine.speak('27 de 50 encistellats')).toBe(true);
      expect(spoken).toHaveLength(1);
      expect(spoken[0].text).toBe('27 de 50 encistellats');
      expect(spoken[0].voice?.lang).toBe('ca-ES');
      engine.stopSpeaking();
      expect(synth.cancel).toHaveBeenCalled();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
