use std::cell::RefCell;

use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::{
    AudioBuffer, AudioContext, AudioContextState, BiquadFilterType, OscillatorType,
    SpeechSynthesis, SpeechSynthesisUtterance, SpeechSynthesisVoice,
};

use crate::logic::audio::ShotSoundPreset;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::default());
}

#[derive(Default)]
struct Engine {
    ctx: Option<AudioContext>,
    noise: Option<AudioBuffer>,
}

fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    ENGINE.with(|e| f(&mut e.borrow_mut()))
}

fn ensure_context(engine: &mut Engine) -> Option<AudioContext> {
    if engine.ctx.is_none() {
        engine.ctx = AudioContext::new().ok();
    }
    engine.ctx.clone()
}

pub fn unlock() -> bool {
    with_engine(|engine| {
        let Some(ctx) = ensure_context(engine) else {
            return false;
        };
        if ctx.state() == AudioContextState::Suspended {
            let _ = ctx.resume();
        }
        true
    })
}

pub fn play_preset(preset: ShotSoundPreset) -> bool {
    if preset == ShotSoundPreset::None {
        return false;
    }
    with_engine(|engine| {
        let Some(ctx) = ensure_context(engine) else {
            return false;
        };
        if ctx.state() == AudioContextState::Suspended {
            let _ = ctx.resume();
        }
        match preset {
            ShotSoundPreset::Beep => {
                tone(&ctx, 880.0, 880.0, 0.12, OscillatorType::Sine, 0.0, 0.22);
                true
            }
            ShotSoundPreset::Chime => {
                tone(&ctx, 880.0, 880.0, 0.14, OscillatorType::Sine, 0.0, 0.2);
                tone(&ctx, 1318.0, 1318.0, 0.22, OscillatorType::Sine, 0.09, 0.2);
                true
            }
            ShotSoundPreset::Thud => {
                tone(&ctx, 180.0, 55.0, 0.2, OscillatorType::Sine, 0.0, 0.5);
                true
            }
            ShotSoundPreset::Swish => {
                noise_burst(engine, &ctx, 0.28, 700.0, 2600.0, 0.35);
                true
            }
            ShotSoundPreset::None => false,
        }
    })
}

fn tone(
    ctx: &AudioContext,
    from_hz: f32,
    to_hz: f32,
    duration_s: f64,
    osc_type: OscillatorType,
    delay_s: f64,
    volume: f32,
) {
    let Ok(osc) = ctx.create_oscillator() else {
        return;
    };
    let Ok(gain) = ctx.create_gain() else {
        return;
    };
    let t0 = ctx.current_time() + delay_s;
    osc.set_type(osc_type);
    let _ = osc.frequency().set_value_at_time(from_hz, t0);
    if (to_hz - from_hz).abs() > f32::EPSILON {
        let _ = osc
            .frequency()
            .exponential_ramp_to_value_at_time(to_hz.max(1.0), t0 + duration_s);
    }
    let _ = gain.gain().set_value_at_time(volume, t0);
    let _ = gain
        .gain()
        .exponential_ramp_to_value_at_time(0.001, t0 + duration_s);
    let _ = osc.connect_with_audio_node(&gain);
    let _ = gain.connect_with_audio_node(&ctx.destination());
    let _ = osc.start_with_when(t0);
    let _ = osc.stop_with_when(t0 + duration_s + 0.02);
}

fn noise_buffer(engine: &mut Engine, ctx: &AudioContext) -> Option<AudioBuffer> {
    if engine.noise.is_none() {
        let sample_rate = ctx.sample_rate();
        let len = (sample_rate * 0.5).floor() as u32;
        let buffer = ctx.create_buffer(1, len, sample_rate).ok()?;
        let mut data = vec![0.0f32; len as usize];
        for v in data.iter_mut() {
            *v = (js_sys::Math::random() * 2.0 - 1.0) as f32;
        }
        buffer.copy_to_channel(&data, 0).ok()?;
        engine.noise = Some(buffer);
    }
    engine.noise.clone()
}

fn noise_burst(
    engine: &mut Engine,
    ctx: &AudioContext,
    duration_s: f64,
    from_hz: f32,
    to_hz: f32,
    volume: f32,
) {
    let Some(buffer) = noise_buffer(engine, ctx) else {
        return;
    };
    let Ok(src) = ctx.create_buffer_source() else {
        return;
    };
    let Ok(filter) = ctx.create_biquad_filter() else {
        return;
    };
    let Ok(gain) = ctx.create_gain() else {
        return;
    };
    let t0 = ctx.current_time();
    src.set_buffer(Some(&buffer));
    filter.set_type(BiquadFilterType::Bandpass);
    filter.q().set_value(1.2);
    let _ = filter.frequency().set_value_at_time(from_hz, t0);
    let _ = filter
        .frequency()
        .exponential_ramp_to_value_at_time(to_hz, t0 + duration_s);
    let _ = gain.gain().set_value_at_time(volume, t0);
    let _ = gain
        .gain()
        .exponential_ramp_to_value_at_time(0.001, t0 + duration_s);
    let _ = src.connect_with_audio_node(&filter);
    let _ = filter.connect_with_audio_node(&gain);
    let _ = gain.connect_with_audio_node(&ctx.destination());
    let _ = src.start();
    #[allow(deprecated)]
    let _ = src.stop_with_when(t0 + duration_s + 0.02);
}

fn speech() -> Option<SpeechSynthesis> {
    let nav = super::dom::window().navigator();
    let value = js_sys::Reflect::get(&nav, &JsValue::from_str("speechSynthesis")).ok()?;
    if value.is_null() || value.is_undefined() {
        return None;
    }
    Some(value.unchecked_into::<SpeechSynthesis>())
}

pub fn speak(text: &str) -> bool {
    let Some(synth) = speech() else {
        return false;
    };
    let Ok(utterance) = SpeechSynthesisUtterance::new_with_text(text) else {
        return false;
    };
    synth.cancel();
    let voices = synth.get_voices();
    let mut chosen: Option<SpeechSynthesisVoice> = None;
    let mut fallback: Option<SpeechSynthesisVoice> = None;
    for i in 0..voices.length() {
        let Some(v) = voices.get(i).dyn_into::<SpeechSynthesisVoice>().ok() else {
            continue;
        };
        let lang = v.lang().to_lowercase();
        if lang.starts_with("ca") {
            chosen = Some(v);
            break;
        }
        if fallback.is_none() && lang.starts_with("es") {
            fallback = Some(v);
        }
    }
    let voice = chosen.or(fallback);
    if let Some(voice) = voice {
        utterance.set_lang(&voice.lang());
        utterance.set_voice(Some(&voice));
    } else {
        utterance.set_lang("ca-ES");
    }
    utterance.set_rate(1.0);
    synth.speak(&utterance);
    true
}

pub fn stop_speaking() {
    if let Some(synth) = speech() {
        synth.cancel();
    }
}
