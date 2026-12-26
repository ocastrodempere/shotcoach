use std::cell::{Cell, RefCell};
use std::rc::Rc;

use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::*;

use super::*;

pub(crate) fn win() -> web_sys::Window {
    web_sys::window().expect("window")
}
pub(crate) fn doc() -> web_sys::Document {
    win().document().expect("document")
}
pub(crate) fn iso_now() -> String {
    js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default()
}
pub(crate) fn now_ms() -> f64 {
    win().performance().map(|p| p.now()).unwrap_or(0.0)
}

thread_local! {
    static UPLOAD_VIDEO: RefCell<Option<HtmlVideoElement>> = RefCell::new(None);
}

pub(crate) fn set_upload_video(video: &HtmlVideoElement) {
    UPLOAD_VIDEO.with(|v| {
        *v.borrow_mut() = Some(video.clone());
    });
}

pub(crate) fn seek_upload_video(t: f64) {
    UPLOAD_VIDEO.with(|v| {
        if let Some(video) = v.borrow().as_ref() {
            let dur = video.duration();
            let clamped = if dur.is_finite() && dur > 0.0 { t.clamp(0.0, (dur - 0.05).max(0.0)) } else { t.max(0.0) };
            let _ = video.set_current_time(clamped);
        }
    });
}

pub(crate) fn jget(v: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(v, &JsValue::from_str(key))
        .ok()
        .filter(|x| !x.is_null() && !x.is_undefined())
}
pub(crate) fn jstr(v: &JsValue, key: &str) -> Option<String> {
    jget(v, key).and_then(|x| x.as_string())
}
pub(crate) fn jf64(v: &JsValue, key: &str) -> Option<f64> {
    jget(v, key).and_then(|x| x.as_f64())
}
pub(crate) fn ji64(v: &JsValue, key: &str) -> Option<i64> {
    jget(v, key).and_then(|x| x.as_f64()).map(|f| f as i64)
}
pub(crate) fn jbool(v: &JsValue, key: &str) -> Option<bool> {
    jget(v, key).and_then(|x| x.as_bool())
}

pub(crate) fn download_blob(filename: &str, blob: &Blob) -> bool {
    let Ok(url) = Url::create_object_url_with_blob(blob) else {
        return false;
    };
    let doc = doc();
    let Ok(el) = doc.create_element("a") else {
        return false;
    };
    if let Ok(a) = el.dyn_into::<web_sys::HtmlAnchorElement>() {
        a.set_href(&url);
        a.set_download(filename);
        if let Some(body) = doc.body() {
            let _ = body.append_child(&a);
        }
        a.click();
        a.remove();
    }
    let url2 = url.clone();
    let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(
        Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&url2);
        })
        .unchecked_ref(),
        1500,
    );
    true
}

pub(crate) fn download_text(filename: &str, text: &str, mime: &str) -> bool {
    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(text));
    let opts = BlobPropertyBag::new();
    opts.set_type(mime);
    match Blob::new_with_str_sequence_and_options(&parts, &opts) {
        Ok(blob) => download_blob(filename, &blob),
        Err(_) => false,
    }
}

fn bytes_blob(bytes: &[u8], mime: &str) -> Option<Blob> {
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let opts = BlobPropertyBag::new();
    opts.set_type(mime);
    Blob::new_with_u8_array_sequence_and_options(&parts, &opts).ok()
}

pub(crate) fn download_bytes(filename: &str, bytes: &[u8], mime: &str) -> bool {
    match bytes_blob(bytes, mime) {
        Some(blob) => download_blob(filename, &blob),
        None => false,
    }
}

pub(crate) fn object_url(bytes: &[u8], mime: &str) -> Option<String> {
    let blob = bytes_blob(bytes, mime)?;
    Url::create_object_url_with_blob(&blob).ok()
}

pub(crate) fn revoke_object_url(url: &str) {
    let _ = Url::revoke_object_url(url);
}

pub(crate) fn today_es() -> String {
    let d = js_sys::Date::new_0();
    format!("{:02}/{:02}/{}", d.get_date(), d.get_month() + 1, d.get_full_year())
}

pub(crate) fn after_ms(ms: i32, f: impl FnOnce() + 'static) {
    let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(
        Closure::once_into_js(f).unchecked_ref(),
        ms,
    );
}

pub(crate) struct Timer {
    id: i32,
    _closure: Closure<dyn FnMut()>,
}

impl Timer {
    pub(crate) fn spawn(ms: i32, mut f: impl FnMut() + 'static) -> Self {
        let closure = Closure::<dyn FnMut()>::new(move || f());
        let id = win()
            .set_interval_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                ms,
            )
            .unwrap_or(0);
        Timer {
            id,
            _closure: closure,
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if self.id != 0 {
            win().clear_interval_with_handle(self.id);
        }
    }
}

pub(crate) async fn error_from(resp: &Response) -> String {
    let status = resp.status();
    if let Ok(p) = resp.json() {
        if let Ok(v) = JsFuture::from(p).await {
            if let Some(s) = jstr(&v, "error").or_else(|| jstr(&v, "detail")) {
                return s;
            }
        }
    }
    format!("Error {}", status)
}

pub(crate) async fn fetch_json(url: &str) -> Result<JsValue, String> {
    let resp_val = JsFuture::from(win().fetch_with_str(url))
        .await
        .map_err(|e| format!("{:?}", e))?;
    let resp: Response = resp_val.unchecked_into();
    if !resp.ok() {
        return Err(error_from(&resp).await);
    }
    let p = resp.json().map_err(|e| format!("{:?}", e))?;
    JsFuture::from(p).await.map_err(|e| format!("{:?}", e))
}

pub(crate) async fn fetch_json_post(
    url: &str,
    body: &JsValue,
    content_type: Option<&str>,
) -> Result<JsValue, String> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(body);
    if let Some(ct) = content_type {
        let headers = web_sys::Headers::new().map_err(|e| format!("{:?}", e))?;
        headers.set("Content-Type", ct).map_err(|e| format!("{:?}", e))?;
        init.set_headers(&headers);
    }
    let resp_val = JsFuture::from(win().fetch_with_str_and_init(url, &init))
        .await
        .map_err(|e| format!("{:?}", e))?;
    let resp: Response = resp_val.unchecked_into();
    if !resp.ok() {
        return Err(error_from(&resp).await);
    }
    let p = resp.json().map_err(|e| format!("{:?}", e))?;
    JsFuture::from(p).await.map_err(|e| format!("{:?}", e))
}

pub(crate) async fn upload_match(file: File, config: &str) -> Result<JsValue, String> {
    let fd = FormData::new().map_err(|e| format!("{:?}", e))?;
    fd.append_with_blob_and_filename("file", &file, &file.name())
        .map_err(|e| format!("{:?}", e))?;
    fd.append_with_str("config", config)
        .map_err(|e| format!("{:?}", e))?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(&fd);
    let resp_val = JsFuture::from(win().fetch_with_str_and_init("/api/match/upload", &init))
        .await
        .map_err(|e| format!("{:?}", e))?;
    let resp: Response = resp_val.unchecked_into();
    if !resp.ok() {
        return Err(error_from(&resp).await);
    }
    let p = resp.json().map_err(|e| format!("{:?}", e))?;
    JsFuture::from(p).await.map_err(|e| format!("{:?}", e))
}

pub(crate) async fn extract_frame(file: File) -> Result<Blob, String> {
    let fd = FormData::new().map_err(|e| format!("{:?}", e))?;
    fd.append_with_blob_and_filename("file", &file, &file.name())
        .map_err(|e| format!("{:?}", e))?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(&fd);
    let resp_val = JsFuture::from(win().fetch_with_str_and_init("/api/match/frame", &init))
        .await
        .map_err(|e| format!("{:?}", e))?;
    let resp: Response = resp_val.unchecked_into();
    if !resp.ok() {
        return Err(error_from(&resp).await);
    }
    let p = resp.blob().map_err(|e| format!("{:?}", e))?;
    let blob = JsFuture::from(p).await.map_err(|e| format!("{:?}", e))?;
    Ok(blob.unchecked_into())
}

pub(crate) fn copy_to_clipboard(text: &str) -> bool {
    let nav = win().navigator();
    let Ok(clip) = js_sys::Reflect::get(&nav, &JsValue::from_str("clipboard")) else {
        return false;
    };
    if clip.is_undefined() || clip.is_null() {
        return false;
    }
    let Ok(f) = js_sys::Reflect::get(&clip, &JsValue::from_str("writeText")) else {
        return false;
    };
    let Ok(func) = f.dyn_into::<js_sys::Function>() else {
        return false;
    };
    func.call1(&clip, &JsValue::from_str(text)).is_ok()
}

pub(crate) async fn post_clips(job_id: &str, ids: &[String]) -> Result<Vec<ClipInfo>, String> {
    let body = serde_json::json!({ "ids": ids });
    let body_val = js_sys::JSON::parse(&body.to_string()).map_err(|e| format!("{:?}", e))?;
    let v = fetch_json_post(
        &format!("/api/match/jobs/{}/clips", job_id),
        &body_val,
        Some("application/json"),
    )
    .await?;
    let mut out = Vec::new();
    if let Some(arr) = jget(&v, "clips").and_then(|c| c.dyn_into::<js_sys::Array>().ok()) {
        for item in arr.iter() {
            out.push(ClipInfo {
                id: jstr(&item, "id").unwrap_or_default(),
                url: jstr(&item, "url").unwrap_or_default(),
                start: jf64(&item, "start").unwrap_or(0.0),
                end: jf64(&item, "end").unwrap_or(0.0),
                duration_s: jf64(&item, "durationS").unwrap_or(0.0),
            });
        }
    }
    Ok(out)
}


struct RafShared {
    closure: RefCell<Option<Closure<dyn FnMut(f64)>>>,
    id: Cell<i32>,
    cancelled: Cell<bool>,
}

pub(crate) struct RafHandle {
    shared: Rc<RafShared>,
}

impl RafHandle {
    pub(crate) fn spawn(mut f: impl FnMut(f64) + 'static) -> Self {
        let shared = Rc::new(RafShared {
            closure: RefCell::new(None),
            id: Cell::new(0),
            cancelled: Cell::new(false),
        });
        let weak = Rc::downgrade(&shared);
        let closure = Closure::<dyn FnMut(f64)>::new(move |ts: f64| {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            if shared.cancelled.get() {
                return;
            }
            f(ts);
            if shared.cancelled.get() {
                return;
            }
            let cb = shared.closure.borrow();
            if let Some(c) = cb.as_ref() {
                let func: &js_sys::Function = c.as_ref().unchecked_ref();
                if let Ok(id) = win().request_animation_frame(func) {
                    shared.id.set(id);
                }
            }
        });
        *shared.closure.borrow_mut() = Some(closure);
        {
            let cb = shared.closure.borrow();
            if let Some(c) = cb.as_ref() {
                let func: &js_sys::Function = c.as_ref().unchecked_ref();
                if let Ok(id) = win().request_animation_frame(func) {
                    shared.id.set(id);
                }
            }
        }
        RafHandle { shared }
    }
}

impl Drop for RafHandle {
    fn drop(&mut self) {
        self.shared.cancelled.set(true);
        let id = self.shared.id.get();
        if id != 0 {
            let _ = win().cancel_animation_frame(id);
        }
    }
}
