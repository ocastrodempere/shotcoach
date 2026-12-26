use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{MediaStream, MediaStreamConstraints, MediaStreamTrack, MediaTrackConstraints};

use super::dom;
use super::DeviceCameraStatus;

fn stop_tracks(stream: &MediaStream) {
    let tracks = stream.get_tracks();
    for i in 0..tracks.length() {
        if let Ok(track) = tracks.get(i).dyn_into::<MediaStreamTrack>() {
            track.stop();
        }
    }
}

fn error_name(error: &JsValue) -> Option<String> {
    js_sys::Reflect::get(error, &JsValue::from_str("name"))
        .ok()
        .and_then(|v| v.as_string())
}

fn camera_error_message(error: &JsValue) -> String {
    match error_name(error).as_deref() {
        Some("NotAllowedError") => {
            "Permís de càmera denegat. Activa'l per a aquest lloc i torna-ho a provar.".to_string()
        }
        Some("NotFoundError") | Some("OverconstrainedError") => {
            "No s'ha trobat cap càmera en aquest dispositiu.".to_string()
        }
        Some("NotReadableError") => {
            "La càmera està en ús en una altra aplicació. Tanca-la i torna-ho a provar.".to_string()
        }
        _ => "No s'ha pogut obrir la càmera d'aquest dispositiu.".to_string(),
    }
}

pub fn stop_camera(
    stream: RwSignal<Option<MediaStream>>,
    status: RwSignal<DeviceCameraStatus>,
    error: RwSignal<Option<String>>,
) {
    if let Some(s) = stream.get_untracked() {
        stop_tracks(&s);
    }
    stream.set(None);
    status.set(DeviceCameraStatus::Idle);
    error.set(None);
}

pub fn start_camera(
    stream: RwSignal<Option<MediaStream>>,
    status: RwSignal<DeviceCameraStatus>,
    error: RwSignal<Option<String>>,
) {
    if let Some(s) = stream.get_untracked() {
        stop_tracks(&s);
    }
    stream.set(None);
    status.set(DeviceCameraStatus::Requesting);
    error.set(None);

    wasm_bindgen_futures::spawn_local(async move {
        let nav = dom::window().navigator();
        let Ok(devices) = nav.media_devices() else {
            status.set(DeviceCameraStatus::Error);
            error.set(Some(
                "Aquest navegador no permet accedir a la càmera. Prova amb Chrome, Edge o Safari actualitzats."
                    .to_string(),
            ));
            return;
        };
        let constraints = MediaStreamConstraints::new();
        constraints.set_audio_bool(false);
        let video = js_sys::JSON::parse(
            r#"{"facingMode":{"ideal":"environment"},"width":{"ideal":1920},"height":{"ideal":1080}}"#,
        )
        .unwrap_or(JsValue::NULL);
        constraints.set_video(&video);
        let promise = match devices.get_user_media_with_constraints(&constraints) {
            Ok(p) => p,
            Err(e) => {
                status.set(DeviceCameraStatus::Error);
                error.set(Some(camera_error_message(&e)));
                return;
            }
        };
        match JsFuture::from(promise).await {
            Ok(value) => {
                let media_stream: MediaStream = value.unchecked_into();
                stream.set(Some(media_stream));
                status.set(DeviceCameraStatus::Ready);
            }
            Err(e) => {
                status.set(DeviceCameraStatus::Error);
                error.set(Some(camera_error_message(&e)));
            }
        }
    });
}

pub fn video_track(stream: &MediaStream) -> Option<MediaStreamTrack> {
    stream
        .get_video_tracks()
        .get(0)
        .dyn_into::<MediaStreamTrack>()
        .ok()
}

fn capabilities(track: &MediaStreamTrack) -> Option<JsValue> {
    let func = js_sys::Reflect::get(track, &JsValue::from_str("getCapabilities")).ok()?;
    let func: js_sys::Function = func.dyn_into().ok()?;
    let caps = func.call0(track.as_ref()).ok()?;
    if caps.is_null() || caps.is_undefined() {
        None
    } else {
        Some(caps)
    }
}

pub fn zoom_caps(stream: &MediaStream) -> Option<(f64, f64)> {
    let track = video_track(stream)?;
    let caps = capabilities(&track)?;
    let zoom = dom::reflect_get(&caps, "zoom")?;
    let min = dom::reflect_f64(&zoom, "min")?;
    let max = dom::reflect_f64(&zoom, "max")?;
    Some((min, max))
}

pub fn lock_exposure_focus(stream: &MediaStream) {
    let Some(track) = video_track(stream) else {
        return;
    };
    let Some(caps) = capabilities(&track) else {
        return;
    };
    let advanced = js_sys::Object::new();
    let mut any = false;
    if let Some(modes) = dom::reflect_get(&caps, "exposureMode") {
        let arr = js_sys::Array::from(&modes);
        if arr.includes(&JsValue::from_str("manual"), 0) {
            let _ = js_sys::Reflect::set(
                &advanced,
                &JsValue::from_str("exposureMode"),
                &JsValue::from_str("manual"),
            );
            any = true;
        }
    }
    if let Some(modes) = dom::reflect_get(&caps, "focusMode") {
        let arr = js_sys::Array::from(&modes);
        if arr.includes(&JsValue::from_str("manual"), 0) {
            let _ = js_sys::Reflect::set(
                &advanced,
                &JsValue::from_str("focusMode"),
                &JsValue::from_str("manual"),
            );
            any = true;
        }
    }
    if !any {
        return;
    }
    let advanced_arr = js_sys::Array::new();
    advanced_arr.push(&advanced);
    let constraints = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &constraints,
        &JsValue::from_str("advanced"),
        &advanced_arr,
    );
    let _ = track.apply_constraints_with_constraints(&constraints.unchecked_into::<MediaTrackConstraints>());
}

pub fn apply_zoom(stream: &MediaStream, value: f64) {
    let Some(track) = video_track(stream) else {
        return;
    };
    let advanced = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &advanced,
        &JsValue::from_str("zoom"),
        &JsValue::from_f64(value),
    );
    let advanced_arr = js_sys::Array::new();
    advanced_arr.push(&advanced);
    let constraints = js_sys::Object::new();
    let _ = js_sys::Reflect::set(
        &constraints,
        &JsValue::from_str("advanced"),
        &advanced_arr,
    );
    let _ = track.apply_constraints_with_constraints(&constraints.unchecked_into::<MediaTrackConstraints>());
}
