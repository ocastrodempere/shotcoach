use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, OrientationLockType};

thread_local! {
    static HANDLES: RefCell<Vec<Box<dyn std::any::Any>>> = RefCell::new(Vec::new());
}

/// Copyable handle to a single-threaded closure or Rc stored in a thread-local
/// registry. Being `Copy + Send + Sync` lets it cross the bounds Leptos puts on
/// event handlers and callbacks; the wasm runtime is single-threaded, so the
/// values never leave this thread.
#[derive(Clone, Copy)]
pub struct Handle(u32);

impl Handle {
    pub fn new_fn0(f: impl Fn() + 'static) -> Self {
        Self::store(Rc::new(f) as Rc<dyn Fn()>)
    }
    pub fn new_fn2<A: 'static, B: 'static>(f: impl Fn(A, B) + 'static) -> Self {
        Self::store(Rc::new(f) as Rc<dyn Fn(A, B)>)
    }
    pub fn new_fn0r<T: 'static>(f: impl Fn() -> T + 'static) -> Self {
        Self::store(Rc::new(f) as Rc<dyn Fn() -> T>)
    }
    pub fn new_rc<T: 'static>(value: Rc<T>) -> Self {
        Self::store(value)
    }
    fn store<T: 'static>(value: T) -> Self {
        HANDLES.with(|h| {
            let mut v = h.borrow_mut();
            v.push(Box::new(value));
            Handle((v.len() - 1) as u32)
        })
    }
    fn with<T: 'static, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        HANDLES.with(|h| {
            let v = h.borrow();
            v.get(self.0 as usize)
                .and_then(|b| b.downcast_ref::<T>())
                .map(f)
        })
    }
    pub fn call(&self) {
        let _ = self.with::<Rc<dyn Fn()>, _>(|f| f());
    }
    pub fn call2<A: 'static, B: 'static>(&self, a: A, b: B) {
        let _ = self.with::<Rc<dyn Fn(A, B)>, _>(|f| f(a, b));
    }
    pub fn call_r<T: Default + 'static>(&self) -> T {
        self.with::<Rc<dyn Fn() -> T>, _>(|f| f()).unwrap_or_default()
    }
    pub fn with_rc<T: 'static, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.with::<Rc<T>, _>(|rc| f(rc))
    }
    pub fn rc_clone<T: Clone + 'static>(&self) -> Option<T> {
        self.with::<Rc<T>, _>(|rc| (**rc).clone())
    }
}

pub fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

pub fn document() -> web_sys::Document {
    window().document().expect("document")
}

pub fn now_ms() -> f64 {
    window().performance().map(|p| p.now()).unwrap_or(0.0)
}

pub fn iso_now() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}

pub fn set_plays_inline(video: &web_sys::HtmlVideoElement) {
    let _ = js_sys::Reflect::set(video, &JsValue::from_str("playsInline"), &JsValue::TRUE);
}

pub fn enter_camera_display_mode() {
    if let Some(doc) = window().document() {
        if doc.fullscreen_element().is_none() {
            if let Some(el) = doc.document_element() {
                let _ = el.request_fullscreen();
            }
        }
    }
    if let Ok(screen) = window().screen() {
        let _ = screen.orientation().lock(OrientationLockType::Landscape);
    }
}

pub fn exit_camera_display_mode() {
    if let Ok(screen) = window().screen() {
        let _ = screen.orientation().unlock();
    }
    if let Some(doc) = window().document() {
        if doc.fullscreen_element().is_some() {
            doc.exit_fullscreen();
        }
    }
}

pub fn download_blob(blob: &Blob, filename: &str) {
    let Ok(url) = web_sys::Url::create_object_url_with_blob(blob) else {
        return;
    };
    let doc = document();
    let Ok(el) = doc.create_element("a") else {
        return;
    };
    if let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>() {
        anchor.set_href(&url);
        anchor.set_download(filename);
        if let Some(body) = doc.body() {
            let _ = body.append_child(&anchor);
        }
        anchor.click();
        anchor.remove();
    }
    let url_clone = url.clone();
    let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(
        Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&url_clone);
        })
        .unchecked_ref(),
        1000,
    );
}

pub fn download_text(text: &str, filename: &str, mime: &str) {
    let parts = js_sys::Array::new();
    parts.push(&JsValue::from_str(text));
    let options = BlobPropertyBag::new();
    options.set_type(mime);
    if let Ok(blob) = Blob::new_with_str_sequence_and_options(&parts, &options) {
        download_blob(&blob, filename);
    }
}

pub struct IntervalHandle {
    id: i32,
    _closure: Closure<dyn FnMut()>,
}

impl IntervalHandle {
    pub fn spawn(ms: i32, mut f: impl FnMut() + 'static) -> Self {
        let closure = Closure::<dyn FnMut()>::new(move || f());
        let id = window()
            .set_interval_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                ms,
            )
            .unwrap_or(0);
        IntervalHandle {
            id,
            _closure: closure,
        }
    }
}

impl Drop for IntervalHandle {
    fn drop(&mut self) {
        if self.id != 0 {
            window().clear_interval_with_handle(self.id);
        }
    }
}

struct RafShared {
    closure: RefCell<Option<Closure<dyn FnMut(f64)>>>,
    id: Cell<i32>,
    cancelled: Cell<bool>,
}

pub struct RafHandle {
    shared: Rc<RafShared>,
}

impl RafHandle {
    pub fn spawn(mut f: impl FnMut(f64) + 'static) -> Self {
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
                if let Ok(id) = window().request_animation_frame(func) {
                    shared.id.set(id);
                }
            }
        });
        *shared.closure.borrow_mut() = Some(closure);
        {
            let cb = shared.closure.borrow();
            if let Some(c) = cb.as_ref() {
                let func: &js_sys::Function = c.as_ref().unchecked_ref();
                if let Ok(id) = window().request_animation_frame(func) {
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
            let _ = window().cancel_animation_frame(id);
        }
    }
}

pub fn reflect_get(obj: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key)).ok()
}

pub fn reflect_f64(obj: &JsValue, key: &str) -> Option<f64> {
    reflect_get(obj, key).and_then(|v| v.as_f64())
}
