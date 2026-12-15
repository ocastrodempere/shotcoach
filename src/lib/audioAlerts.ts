/**
 * Audio alerts for a recording session: synthesised per-shot sounds (WebAudio,
 * no audio files) and a periodic spoken report (system voices via Web Speech).
 * Both are free generated audio — no assets, no services, no licences.
 */

export type ShotSoundPreset = 'swish' | 'chime' | 'beep' | 'thud' | 'none';

export interface AudioAlertSettings {
  /** Play a sound on every classified/marked shot. */
  perShotSound: boolean;
  madeSound: ShotSoundPreset;
  missSound: ShotSoundPreset;
  /** Speak a tally report every `reportEvery` shots (0 = off via spokenReport). */
  spokenReport: boolean;
  reportEvery: number;
}

export const DEFAULT_AUDIO_ALERT_SETTINGS: AudioAlertSettings = {
  perShotSound: true,
  madeSound: 'swish',
  missSound: 'thud',
  spokenReport: true,
  reportEvery: 50,
};

export const SOUND_PRESET_LABELS: Record<ShotSoundPreset, string> = {
  swish: 'Swish',
  chime: 'Campaneta',
  beep: 'Bip',
  thud: 'Cop sec',
  none: 'Sense so',
};

/** Spoken periodic report text, e.g. "27 de 50 encistellats". */
export function reportText(makes: number, total: number): string {
  return `${makes} de ${total} encistellats`;
}

/** True when the shot count lands exactly on the report interval. */
export function shouldReport(totalShots: number, reportEvery: number): boolean {
  return reportEvery > 0 && totalShots > 0 && totalShots % reportEvery === 0;
}

interface AudioEngineDeps {
  createContext?: () => AudioContext;
  speech?: () => SpeechSynthesis | null;
}

function defaultContext(): AudioContext | null {
  if (typeof window === 'undefined') return null;
  const Ctor =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  return Ctor ? new Ctor() : null;
}

function defaultSpeech(): SpeechSynthesis | null {
  if (typeof window === 'undefined') return null;
  return window.speechSynthesis ?? null;
}

/**
 * Lazily-created WebAudio/speech engine. `unlock()` must be called from a
 * user gesture (e.g. the "Començar" tap) or browsers keep the context suspended.
 */
export class ShotAudioEngine {
  private ctx: AudioContext | null = null;
  private noiseBuffer: AudioBuffer | null = null;
  private readonly createContext: () => AudioContext | null;
  private readonly getSpeech: () => SpeechSynthesis | null;

  constructor(deps: AudioEngineDeps = {}) {
    this.createContext = deps.createContext ?? defaultContext;
    this.getSpeech = deps.speech ?? defaultSpeech;
  }

  unlock(): boolean {
    const ctx = this.ensureContext();
    if (!ctx) return false;
    if (ctx.state === 'suspended') void ctx.resume();
    return true;
  }

  playPreset(preset: ShotSoundPreset): boolean {
    if (preset === 'none') return false;
    const ctx = this.ensureContext();
    if (!ctx) return false;
    if (ctx.state === 'suspended') void ctx.resume();
    switch (preset) {
      case 'beep':
        this.tone(880, 880, 0.12, 'sine', 0, 0.22);
        return true;
      case 'chime':
        this.tone(880, 880, 0.14, 'sine', 0, 0.2);
        this.tone(1318, 1318, 0.22, 'sine', 0.09, 0.2);
        return true;
      case 'thud':
        this.tone(180, 55, 0.2, 'sine', 0, 0.5);
        return true;
      case 'swish':
        this.noiseBurst(0.28, 700, 2600, 0.35);
        return true;
      default:
        return false;
    }
  }

  speak(text: string): boolean {
    const synth = this.getSpeech();
    if (!synth || typeof SpeechSynthesisUtterance === 'undefined') return false;
    try {
      synth.cancel();
      const utterance = new SpeechSynthesisUtterance(text);
      const voices = synth.getVoices?.() ?? [];
      const voice =
        voices.find((v) => v.lang?.toLowerCase().startsWith('ca')) ??
        voices.find((v) => v.lang?.toLowerCase().startsWith('es'));
      if (voice) {
        utterance.voice = voice;
        utterance.lang = voice.lang;
      } else {
        utterance.lang = 'ca-ES';
      }
      utterance.rate = 1;
      synth.speak(utterance);
      return true;
    } catch {
      return false;
    }
  }

  /** Cancel any spoken report currently playing (the session "stop"). */
  stopSpeaking(): void {
    try {
      this.getSpeech()?.cancel();
    } catch {
      // Speech may be unavailable; stopping is best-effort.
    }
  }

  private ensureContext(): AudioContext | null {
    if (!this.ctx) {
      try {
        this.ctx = this.createContext();
      } catch {
        this.ctx = null;
      }
    }
    return this.ctx;
  }

  private tone(
    fromHz: number,
    toHz: number,
    durationS: number,
    type: OscillatorType,
    delayS: number,
    volume: number,
  ): void {
    const ctx = this.ctx;
    if (!ctx) return;
    const t0 = ctx.currentTime + delayS;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(fromHz, t0);
    if (toHz !== fromHz) osc.frequency.exponentialRampToValueAtTime(Math.max(1, toHz), t0 + durationS);
    gain.gain.setValueAtTime(volume, t0);
    gain.gain.exponentialRampToValueAtTime(0.001, t0 + durationS);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(t0);
    osc.stop(t0 + durationS + 0.02);
  }

  private noiseBufferData(ctx: AudioContext): AudioBuffer {
    if (!this.noiseBuffer) {
      const len = Math.floor(ctx.sampleRate * 0.5);
      this.noiseBuffer = ctx.createBuffer(1, len, ctx.sampleRate);
      const data = this.noiseBuffer.getChannelData(0);
      for (let i = 0; i < len; i++) data[i] = Math.random() * 2 - 1;
    }
    return this.noiseBuffer;
  }

  private noiseBurst(durationS: number, fromHz: number, toHz: number, volume: number): void {
    const ctx = this.ctx;
    if (!ctx) return;
    const t0 = ctx.currentTime;
    const src = ctx.createBufferSource();
    src.buffer = this.noiseBufferData(ctx);
    const filter = ctx.createBiquadFilter();
    filter.type = 'bandpass';
    filter.Q.value = 1.2;
    filter.frequency.setValueAtTime(fromHz, t0);
    filter.frequency.exponentialRampToValueAtTime(toHz, t0 + durationS);
    const gain = ctx.createGain();
    gain.gain.setValueAtTime(volume, t0);
    gain.gain.exponentialRampToValueAtTime(0.001, t0 + durationS);
    src.connect(filter);
    filter.connect(gain);
    gain.connect(ctx.destination);
    src.start(t0);
    src.stop(t0 + durationS + 0.02);
  }
}

/** Shared engine for the app (one AudioContext for the whole session). */
export const shotAudio = new ShotAudioEngine();
