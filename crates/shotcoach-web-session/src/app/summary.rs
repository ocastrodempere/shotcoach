use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, BlobEvent, BlobPropertyBag, HtmlCanvasElement, HtmlImageElement, HtmlVideoElement,
    MediaRecorder, MediaRecorderOptions, MediaStreamTrack, RecordingState, ResizeObserver,
};

use super::canvas::{context_2d, ensure_size, Ctx2d};
use super::dom::{self, RafHandle};
use super::shotmap_render::{draw_shot_map, ShotMapRenderInput};
use super::{FinishedRecording, RecordOutcome};

use crate::logic::guidance::RimEllipse;
use crate::logic::modes::{
    evaluate_goal, mode_option, zones_and_points_for_events, GoalContext, SessionModeConfig,
    SessionModeType,
};
use crate::logic::overlay::draw_video_hud;
use crate::logic::records::format_metric;
use crate::logic::session::{
    build_session_export, extension_for_mime_type, format_duration, pick_recording_mime_type,
    tally_shots, ShotEvent, ShotOutcome, ShotPlayer,
};
use crate::logic::shotmap::{
    build_shot_map, calibration_label, clamp_to_court_display, compute_zone_stats,
    release_point_from_event, shooting_zones, zone_fill_color, zone_id_at_court_display,
    zone_text_color, CourtDisplayPoint, DistancePresetId, MappedShot, ShotMapCalibration,
    DISTANCE_PRESETS, MITJA_IMAGE_ASPECT,
};

const COURT_IMAGE_URL: &str = "/mitjaPistaNoLogo.webp";
const EXPORT_WIDTH: u32 = 1448;
const EXPORT_HEIGHT: u32 = 1086;

const BADGE_BASE: &str = "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-2xs font-semibold whitespace-nowrap";
const BADGE_BRAND: &str = "bg-brand-50 text-brand-700 dark:bg-brand-950/50 dark:text-brand-300";
const BADGE_NEUTRAL: &str = "bg-slate-100 text-slate-600 dark:bg-slate-700 dark:text-slate-300";
const BADGE_SUCCESS: &str = "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/50 dark:text-emerald-300";
const DOT_NEUTRAL: &str = "bg-slate-400 dark:bg-slate-500";
const DOT_SUCCESS: &str = "bg-emerald-500";
const CARD: &str = "rounded-card border border-line bg-surface shadow-sm";
const BTN_BASE: &str = "inline-flex max-w-full shrink-0 cursor-pointer items-center justify-center gap-2 rounded-control text-sm font-semibold transition-[color,background-color,border-color,box-shadow,transform] active:scale-[0.98] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand-400 focus-visible:ring-offset-2 disabled:pointer-events-none disabled:opacity-60 motion-reduce:active:scale-100 dark:focus-visible:ring-offset-slate-900";
const BTN_PRIMARY: &str = "bg-brand-500 text-white shadow-sm hover:bg-brand-600";
const BTN_SECONDARY: &str = "border border-brand-text/25 bg-brand-surface text-brand-text shadow-sm hover:border-brand-text/40 hover:bg-brand-100 dark:border-brand-text/30 dark:bg-brand-surface/40 dark:text-brand-200 dark:hover:bg-brand-surface/60";
const BTN_GHOST: &str = "text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-700/60";
const BTN_LG: &str = "min-h-12 px-4 py-2.5 text-sm";

fn format_elapsed(ms: f64) -> String {
    let total = (ms / 1000.0).floor().max(0.0) as i64;
    let minutes = total / 60;
    let seconds = total % 60;
    format!("{}:{:02}", minutes, seconds)
}

fn format_date(iso: &str) -> Option<String> {
    let date = js_sys::Date::new(&JsValue::from_str(iso));
    if date.get_time().is_nan() {
        return None;
    }
    let text = date.to_locale_date_string("ca-ES", &JsValue::UNDEFINED);
    let s: String = text.into();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn format_ca_distance(value: f64) -> String {
    let s = format!("{}", value);
    s.replace('.', ",")
}

fn load_court_image(on_done: impl FnOnce(Option<HtmlImageElement>) + 'static) {
    let Ok(img) = HtmlImageElement::new() else {
        on_done(None);
        return;
    };
    let done: Rc<RefCell<Option<Box<dyn FnOnce(Option<HtmlImageElement>)>>>> =
        Rc::new(RefCell::new(Some(Box::new(on_done))));
    let img_ok = img.clone();
    let d1 = done.clone();
    let onload = Closure::<dyn FnMut()>::new(move || {
        if let Some(f) = d1.borrow_mut().take() {
            f(Some(img_ok.clone()));
        }
    });
    let d2 = done.clone();
    let onerror = Closure::<dyn FnMut()>::new(move || {
        if let Some(f) = d2.borrow_mut().take() {
            f(None);
        }
    });
    img.set_onload(Some(onload.as_ref().unchecked_ref()));
    img.set_onerror(Some(onerror.as_ref().unchecked_ref()));
    img.set_src(COURT_IMAGE_URL);
    onload.forget();
    onerror.forget();
}

fn distance_between(a: &CourtDisplayPoint, b: &MappedShot) -> f64 {
    let dx = (a.u - b.u) * MITJA_IMAGE_ASPECT;
    let dy = a.v - b.v;
    (dx * dx + dy * dy).sqrt()
}

fn find_shot_near(point: CourtDisplayPoint, mapped: &[MappedShot]) -> Option<MappedShot> {
    let mut best: Option<MappedShot> = None;
    let mut best_distance = 0.045;
    for shot in mapped {
        let d = distance_between(&point, shot);
        if d <= best_distance {
            best_distance = d;
            best = Some(shot.clone());
        }
    }
    best
}

fn event_from_pointer(ev: &web_sys::PointerEvent, canvas: &HtmlCanvasElement) -> CourtDisplayPoint {
    let rect = canvas.get_bounding_client_rect();
    let u = if rect.width() > 0.0 {
        (ev.client_x() as f64 - rect.left()) / rect.width()
    } else {
        0.0
    };
    let v = if rect.height() > 0.0 {
        (ev.client_y() as f64 - rect.top()) / rect.height()
    } else {
        0.0
    };
    CourtDisplayPoint {
        u: u.clamp(0.0, 1.0),
        v: v.clamp(0.0, 1.0),
    }
}

struct ObserverKeep {
    observer: ResizeObserver,
    _cb: Closure<dyn FnMut()>,
}

impl Drop for ObserverKeep {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

#[component]
pub fn ShotMapPanel(
    events: Vec<ShotEvent>,
    rim: Option<RimEllipse>,
    frame_aspect: f64,
    stamp: String,
    started_at: String,
) -> impl IntoView {
    let container_ref = NodeRef::<html::Div>::new();
    let canvas_ref = NodeRef::<html::Canvas>::new();

    let calibration_shot_id = RwSignal::new(None::<String>);
    let preset_id = RwSignal::new(DistancePresetId::Ft);
    let custom_distance = RwSignal::new("5".to_string());
    let overrides = RwSignal::new(HashMap::<String, CourtDisplayPoint>::new());
    let selected_zone = RwSignal::new(None::<crate::logic::shotmap::ShootingZoneId>);
    let hover_zone = RwSignal::new(None::<crate::logic::shotmap::ShootingZoneId>);
    let drag_id = RwSignal::new(None::<String>);
    let image = RwSignal::new(None::<HtmlImageElement>);
    let exporting = RwSignal::new(false);
    let export_error = RwSignal::new(None::<String>);
    let css_width = RwSignal::new(0i32);

    let positioned_events: Vec<ShotEvent> = events
        .iter()
        .filter(|event| release_point_from_event(event).is_some())
        .cloned()
        .collect();
    let manual_only_count = events.len() - positioned_events.len();
    let show_map = rim.is_some() && !positioned_events.is_empty();

    let calibration_now: Rc<dyn Fn() -> ShotMapCalibration> = {
        let positioned = positioned_events.clone();
        Rc::new(move || {
            let eff = calibration_shot_id
                .get()
                .filter(|id| positioned.iter().any(|e| &e.id == id));
            let parsed_custom = custom_distance
                .get()
                .replace(',', ".")
                .parse::<f64>()
                .ok();
            let pid = preset_id.get();
            let reference_distance_m = if pid == DistancePresetId::Custom {
                parsed_custom.unwrap_or(f64::NAN)
            } else {
                DISTANCE_PRESETS
                    .iter()
                    .find(|p| p.id == pid)
                    .map(|p| p.distance_m)
                    .unwrap_or(0.0)
            };
            let safe = if reference_distance_m.is_finite() && reference_distance_m > 0.0 {
                reference_distance_m
            } else {
                0.0
            };
            ShotMapCalibration {
                reference_shot_id: eff,
                reference_distance_m: safe,
            }
        })
    };

    let mapped_now: Rc<dyn Fn() -> Vec<MappedShot>> = {
        let events_map = events.clone();
        let calibration_now = calibration_now.clone();
        Rc::new(move || {
            if !show_map {
                return Vec::new();
            }
            let calib = calibration_now();
            build_shot_map(
                &events_map,
                rim.as_ref(),
                frame_aspect,
                &calib,
                &overrides.get(),
            )
        })
    };

    // Load court artwork once.
    let image_keep: Rc<RefCell<Option<(Closure<dyn FnMut()>, Closure<dyn FnMut()>)>>> =
        Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let Ok(img) = HtmlImageElement::new() else {
            return;
        };
        let img_ok = img.clone();
        let onload = Closure::<dyn FnMut()>::new(move || {
            image.set(Some(img_ok.clone()));
        });
        let onerror = Closure::<dyn FnMut()>::new(move || {
            image.set(None);
        });
        img.set_onload(Some(onload.as_ref().unchecked_ref()));
        img.set_onerror(Some(onerror.as_ref().unchecked_ref()));
        img.set_src(COURT_IMAGE_URL);
        *image_keep.borrow_mut() = Some((onload, onerror));
    });

    // Track container width.
    let observer_keep: Rc<RefCell<Option<ObserverKeep>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        if !show_map {
            return;
        }
        let Some(container) = container_ref.get() else {
            return;
        };
        let update = Closure::<dyn FnMut()>::new(move || {
            let w = container_ref
                .get_untracked()
                .map(|c| c.client_width().max(0))
                .unwrap_or(0);
            css_width.set(w);
        });
        let _ = update.as_ref().unchecked_ref::<js_sys::Function>();
        css_width.set(container.client_width().max(0));
        if let Ok(observer) = ResizeObserver::new(update.as_ref().unchecked_ref()) {
            observer.observe(&container);
            *observer_keep.borrow_mut() = Some(ObserverKeep {
                observer,
                _cb: update,
            });
        }
    });

    // Draw the map whenever inputs change.
    {
        let events_draw = events.clone();
        let mapped_now = mapped_now.clone();
        let calibration_now = calibration_now.clone();
        Effect::new(move |_| {
            if !show_map {
                return;
            }
            let _ = css_width.get();
            let _ = image.get();
            let _ = selected_zone.get();
            let _ = hover_zone.get();
            let _ = drag_id.get();
            let _ = overrides.get();
            let _ = calibration_shot_id.get();
            let _ = preset_id.get();
            let _ = custom_distance.get();
            let w = css_width.get_untracked();
            if w <= 0 {
                return;
            }
            let Some(canvas) = canvas_ref.get() else {
                return;
            };
            let dpr = dom::window().device_pixel_ratio().min(2.0).max(1.0);
            let pixel_w = ((w as f64 * dpr).round().max(1.0)) as u32;
            let pixel_h = (((w as f64 / MITJA_IMAGE_ASPECT) * dpr).round().max(1.0)) as u32;
            ensure_size(&canvas, pixel_w, pixel_h);
            let Some(ctx) = context_2d(&canvas) else {
                return;
            };
            let mapped = mapped_now();
            let stats = compute_zone_stats(&mapped);
            let calib = calibration_now();
            let calib_text = calibration_label(&calib, &events_draw);
            let highlight = selected_zone.get_untracked().or(hover_zone.get_untracked());
            let active = drag_id.get_untracked();
            let img = image.get_untracked();
            draw_shot_map(
                &ctx,
                pixel_w as f64,
                pixel_h as f64,
                img.as_ref(),
                &ShotMapRenderInput {
                    shots: &mapped,
                    stats: &stats,
                    highlight_zone: highlight,
                    active_shot_id: active.as_deref(),
                    calibration_text: &calib_text,
                    subtitle: None,
                    export: false,
                },
            );
        });
    }

    let on_pointer_down = {
        let mapped_local = {
            let m = mapped_now.clone();
            dom::Handle::new_fn0r(move || m())
        };
        move |ev: web_sys::PointerEvent| {
            let Some(canvas) = canvas_ref.get_untracked() else {
                return;
            };
            let point = event_from_pointer(&ev, &canvas);
            let mapped = mapped_local.call_r::<Vec<MappedShot>>();
            if let Some(hit) = find_shot_near(point, &mapped) {
                ev.prevent_default();
                let _ = canvas.set_pointer_capture(ev.pointer_id());
                drag_id.set(Some(hit.event.id.clone()));
                selected_zone.set(Some(hit.zone_id));
                return;
            }
            let on_court = clamp_to_court_display(point.u, point.v);
            selected_zone.set(Some(zone_id_at_court_display(on_court.u, on_court.v)));
        }
    };

    let on_pointer_move = move |ev: web_sys::PointerEvent| {
        let Some(canvas) = canvas_ref.get_untracked() else {
            return;
        };
        let point = event_from_pointer(&ev, &canvas);
        if let Some(id) = drag_id.get_untracked() {
            ev.prevent_default();
            let clamped = clamp_to_court_display(point.u, point.v);
            overrides.update(|map| {
                map.insert(id, clamped);
            });
            return;
        }
        let on_court = clamp_to_court_display(point.u, point.v);
        hover_zone.set(Some(zone_id_at_court_display(on_court.u, on_court.v)));
    };

    let end_drag = move |ev: web_sys::PointerEvent| {
        if drag_id.get_untracked().is_none() {
            return;
        }
        if let Some(canvas) = canvas_ref.get_untracked() {
            if canvas.has_pointer_capture(ev.pointer_id()) {
                let _ = canvas.release_pointer_capture(ev.pointer_id());
            }
        }
        drag_id.set(None);
    };

    let download_png: Rc<dyn Fn()> = {
        let events_png = events.clone();
        let mapped_now = mapped_now.clone();
        let calibration_now = calibration_now.clone();
        let stamp = stamp.clone();
        let started_at = started_at.clone();
        Rc::new(move || {
            if exporting.get_untracked() {
                return;
            }
            exporting.set(true);
            export_error.set(None);
            let mapped = mapped_now();
            let stats = compute_zone_stats(&mapped);
            let calib = calibration_now();
            let calib_text = calibration_label(&calib, &events_png);
            let subtitle = format_date(&started_at);
            let stamp_inner = stamp.clone();
            let finish = move |court_image: Option<HtmlImageElement>| {
                let Some(court_image) = court_image else {
                    export_error.set(Some(
                        "No s’ha pogut descarregar el PNG. Torna-ho a provar.".to_string(),
                    ));
                    exporting.set(false);
                    return;
                };
                let Some(canvas) = dom::document()
                    .create_element("canvas")
                    .ok()
                    .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
                else {
                    export_error.set(Some(
                        "No s’ha pogut descarregar el PNG. Torna-ho a provar.".to_string(),
                    ));
                    exporting.set(false);
                    return;
                };
                canvas.set_width(EXPORT_WIDTH);
                canvas.set_height(EXPORT_HEIGHT);
                let Some(ctx) = context_2d(&canvas) else {
                    export_error.set(Some(
                        "No s’ha pogut descarregar el PNG. Torna-ho a provar.".to_string(),
                    ));
                    exporting.set(false);
                    return;
                };
                draw_shot_map(
                    &ctx,
                    EXPORT_WIDTH as f64,
                    EXPORT_HEIGHT as f64,
                    Some(&court_image),
                    &ShotMapRenderInput {
                        shots: &mapped,
                        stats: &stats,
                        highlight_zone: None,
                        active_shot_id: None,
                        calibration_text: &calib_text,
                        subtitle: subtitle.as_deref(),
                        export: true,
                    },
                );
                let stamp_cb = stamp_inner.clone();
                let cb = Closure::once_into_js(move |blob: Option<Blob>| {
                    exporting.set(false);
                    match blob {
                        Some(blob) => {
                            dom::download_blob(&blob, &format!("shotcoach-mapa-tirs-{}.png", stamp_cb))
                        }
                        None => export_error.set(Some(
                            "No s’ha pogut descarregar el PNG. Torna-ho a provar.".to_string(),
                        )),
                    }
                });
                let _ = canvas.to_blob_with_type(cb.unchecked_ref(), "image/png");
            };
            if let Some(img) = image.get_untracked() {
                finish(Some(img));
            } else {
                load_court_image(move |loaded| {
                    if let Some(img) = &loaded {
                        image.set(Some(img.clone()));
                    }
                    finish(loaded);
                });
            }
        })
    };
    let download_png_h = dom::Handle::new_fn0(move || download_png());

    let detail_zone_id = move || selected_zone.get().or(hover_zone.get());
    let has_overrides = move || !overrides.get().is_empty();

    let reference_options = {
        let events_ref = events.clone();
        positioned_events
            .iter()
            .map(|event| {
                let index = events_ref
                    .iter()
                    .position(|e| e.id == event.id)
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let id = event.id.clone();
                let label = format!(
                    "Tir {} · {} · {}",
                    index,
                    if event.outcome == ShotOutcome::Made {
                        "encistellat"
                    } else {
                        "fallat"
                    },
                    format_elapsed(event.elapsed_ms)
                );
                view! {
                    <option
                        value=id.clone()
                        selected=move || calibration_shot_id.get().as_deref() == Some(id.as_str())
                    >
                        {label}
                    </option>
                }
            })
            .collect_view()
    };

    let preset_buttons = DISTANCE_PRESETS
        .iter()
        .map(|preset| {
            let id = preset.id;
            let label = preset.label;
            let dist = preset.distance_m;
            let text = if dist > 0.0 {
                format!("{} · {} m", label, format_ca_distance(dist))
            } else {
                label.to_string()
            };
            view! {
                <button
                    type="button"
                    on:click=move |_| preset_id.set(id)
                    aria-pressed=move || if preset_id.get() == id { "true" } else { "false" }
                    class=move || {
                        let selected = preset_id.get() == id;
                        format!(
                            "min-h-9 rounded-full border px-3 py-1.5 text-xs font-semibold transition {}",
                            if selected {
                                "border-brand-500 bg-brand-50 text-brand-700 dark:bg-brand-950/50 dark:text-brand-300"
                            } else {
                                "border-line bg-surface text-ink-muted"
                            }
                        )
                    }
                >
                    {text}
                </button>
            }
        })
        .collect_view();

    let mapped_legend = {
        let m = mapped_now.clone();
        dom::Handle::new_fn0r(move || m())
    };
    let legend_count = move || {
        format!(
            "Tirs situats al mapa: {}",
            mapped_legend.call_r::<Vec<MappedShot>>().len()
        )
    };

    let mapped_disabled = {
        let m = mapped_now.clone();
        dom::Handle::new_fn0r(move || m())
    };
    let mapped_detail = {
        let m = mapped_now.clone();
        dom::Handle::new_fn0r(move || m())
    };
    let calibration_detail = {
        let c = calibration_now.clone();
        dom::Handle::new_fn0r(move || c())
    };
    let events_detail = dom::Handle::new_rc(Rc::new(events.clone()));
    let events_ref_text = dom::Handle::new_rc(Rc::new(events.clone()));
    let calibration_ref_text = {
        let c = calibration_now.clone();
        dom::Handle::new_fn0r(move || c())
    };
    let png_disabled = move || {
        exporting.get() || mapped_disabled.call_r::<Vec<MappedShot>>().is_empty()
    };
    let reference_hint = move || {
        let calib = calibration_ref_text.call_r::<ShotMapCalibration>();
        let has_ref = calib.reference_shot_id.is_some() && calib.reference_distance_m > 0.0;
        let base = if has_ref {
            let events = events_ref_text.rc_clone::<Vec<ShotEvent>>().unwrap_or_default();
            let text = calibration_label(&calib, &events);
            format!("{} · la resta de tirs es calculen respecte d'aquest.", text)
        } else {
            "Indica un tir de referència i una distància coneguda (per exemple, un tir lliure = 4,6 m) per calibrar les distàncies.".to_string()
        };
        if has_overrides() {
            format!("{} · Posicions ajustades manualment.", base)
        } else {
            base
        }
    };
    let detail_view = move || -> AnyView {
        let zone_id = detail_zone_id();
        let mapped = mapped_detail.call_r::<Vec<MappedShot>>();
        let stats = compute_zone_stats(&mapped);
        let detail_zone = zone_id.and_then(|id| shooting_zones().iter().find(|z| z.id == id).copied());
        let detail_stats = zone_id.and_then(|id| stats.get(&id).copied());
        match (detail_zone, detail_stats) {
            (Some(zone), Some(st)) => {
                let bg = if st.attempted > 0 { zone_fill_color(st.pct) } else { "#64748b" };
                let fg = if st.attempted > 0 { zone_text_color(st.pct) } else { "#ffffff" };
                let pct_text = match st.pct {
                    None => "—".to_string(),
                    Some(p) => format!("{}%", p.round()),
                };
                let sub = if st.attempted > 0 {
                    format!("{} encistellats de {} tirs", st.made, st.attempted)
                } else {
                    "Cap tir registrat en aquesta zona".to_string()
                };
                view! {
                    <span
                        class="flex h-9 min-w-14 items-center justify-center rounded-control px-2 text-sm font-extrabold"
                        style=format!("background-color:{};color:{}", bg, fg)
                    >
                        {pct_text}
                    </span>
                    <span class="min-w-0">
                        <span class="block font-bold text-ink">{zone.label}</span>
                        <span class="block text-xs text-ink-muted">{sub}</span>
                    </span>
                }
                .into_any()
            }
            _ => {
                let calib = calibration_detail.call_r::<ShotMapCalibration>();
                let events = events_detail.rc_clone::<Vec<ShotEvent>>().unwrap_or_default();
                let ref_index = calib
                    .reference_shot_id
                    .as_ref()
                    .and_then(|id| events.iter().position(|e| &e.id == id))
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let extra = if calib.reference_shot_id.is_some() && ref_index > 0 {
                    format!(" Tir de referència: Tir {}.", ref_index)
                } else {
                    String::new()
                };
                view! {
                    <span class="text-ink-muted">
                        {format!("Toca una zona o un punt del mapa per veure el percentatge i els tirs.{}", extra)}
                    </span>
                }
                .into_any()
            }
        }
    };

    view! {
        <div class=format!("{} overflow-hidden", CARD) aria-labelledby="shot-map-title">
            <div class="flex flex-col gap-4 p-4 sm:p-5">
                <div class="flex flex-wrap items-start justify-between gap-3">
                    <div class="min-w-0">
                        <h3 id="shot-map-title" class="text-lg font-bold text-ink sm:text-xl">
                            "Mapa de tirs"
                        </h3>
                        <p class="mt-0.5 text-sm text-ink-muted">
                            "Percentatge encistellat des de cada zona. Toca una zona o arrossega els punts per ajustar la posició."
                        </p>
                    </div>
                    <Show when=move || show_map>
                        <button
                            type="button"
                            class=format!("{} {} {}", BTN_BASE, BTN_PRIMARY, "min-h-11 px-3.5 py-2 text-sm")
                            disabled=move || png_disabled()
                            on:click=move |_| download_png_h.call()
                        >
                            <Show when=move || exporting.get()>
                                <span class="h-4 w-4 shrink-0 animate-spin rounded-full border-2 border-current border-t-transparent" aria-hidden="true"></span>
                            </Show>
                            "Descarregar PNG"
                        </button>
                    </Show>
                </div>

                <Show when=move || rim.is_none()>
                    <p class="rounded-control border border-line bg-canvas px-3.5 py-3 text-sm text-ink-muted">
                        "El mapa de tirs necessita la calibració del cèrcol. Torna a gravar la sessió calibrant el cèrcol (automàticament o amb dos tocs al cèrcol) per veure les posicions."
                    </p>
                </Show>

                <Show when=move || rim.is_some() && positioned_events.is_empty()>
                    <p class="rounded-control border border-line bg-canvas px-3.5 py-3 text-sm text-ink-muted">
                        "Encara no hi ha tirs amb posició. Els tirs marcats manualment no es poden situar al mapa; amb la detecció automàtica els punts apareixeran aquí."
                    </p>
                </Show>

                <Show when=move || show_map>
                    <div class="flex flex-col gap-3 rounded-control border border-line bg-canvas p-3.5">
                        <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
                            <label for="shot-map-reference" class="text-xs font-semibold text-ink-muted">
                                "Tir de referència"
                            </label>
                            <select
                                id="shot-map-reference"
                                on:change=move |ev| {
                                    let value = event_target_value(&ev);
                                    calibration_shot_id.set(if value.is_empty() { None } else { Some(value) });
                                }
                                class="min-h-10 min-w-0 flex-1 rounded-control border border-line bg-surface px-3 py-2 text-sm font-semibold text-ink"
                            >
                                <option value="">"Cap (calibratge orientatiu)"</option>
                                {reference_options.clone()}
                            </select>
                        </div>
                        <div class="flex flex-wrap items-center gap-2" role="group" aria-label="Distància del tir de referència">
                            {preset_buttons.clone()}
                            <Show when=move || preset_id.get() == DistancePresetId::Custom>
                                <span class="inline-flex items-center gap-1.5 text-sm text-ink">
                                    <input
                                        type="number"
                                        inputmode="decimal"
                                        min="1"
                                        max="30"
                                        step="0.1"
                                        prop:value=move || custom_distance.get()
                                        on:input=move |ev| custom_distance.set(event_target_value(&ev))
                                        aria-label="Distància personalitzada en metres"
                                        class="w-20 min-h-9 rounded-control border border-line bg-surface px-2.5 py-1.5 text-sm font-semibold text-ink"
                                    />
                                    <span class="text-ink-muted">"m"</span>
                                </span>
                            </Show>
                        </div>
                        <div class="flex flex-wrap items-center justify-between gap-2 text-xs text-ink-muted">
                            <span>
                                {move || reference_hint()}
                            </span>
                            <Show when=move || has_overrides()>
                                <button
                                    type="button"
                                    on:click=move |_| overrides.set(HashMap::new())
                                    class="inline-flex items-center gap-1 text-xs font-semibold text-brand-text"
                                >
                                    "Restablir posicions"
                                </button>
                            </Show>
                        </div>
                    </div>

                    <Show when=move || (manual_only_count > 0)>
                        <p class="text-xs text-ink-muted">
                            {if manual_only_count == 1 {
                                "1 tir marcat manualment no té posició i no surt al mapa.".to_string()
                            } else {
                                format!("{} tirs marcats manualment no tenen posició i no surten al mapa.", manual_only_count)
                            }}
                        </p>
                    </Show>

                    <div
                        node_ref=container_ref
                        class="relative w-full overflow-hidden rounded-card border border-line bg-canvas"
                    >
                        <canvas
                            node_ref=canvas_ref
                            role="img"
                            aria-label="Mapa de tirs de la pista amb percentatges per zona"
                            on:pointerdown=on_pointer_down
                            on:pointermove=on_pointer_move
                            on:pointerup=end_drag
                            on:pointercancel=end_drag
                            on:pointerleave=move |_| hover_zone.set(None)
                            style=move || format!(
                                "display:block;width:100%;height:auto;aspect-ratio:{} / {};touch-action:none;cursor:{}",
                                EXPORT_WIDTH,
                                EXPORT_HEIGHT,
                                if drag_id.get().is_some() { "grabbing" } else { "crosshair" }
                            )
                        ></canvas>
                    </div>

                    <div class="flex flex-wrap items-center gap-x-4 gap-y-2 text-xs text-ink-muted">
                        <span class="inline-flex items-center gap-1.5">
                            <span class="h-2.5 w-2.5 rounded-full bg-[#16a34a]" aria-hidden="true"></span>
                            "Encistellat"
                        </span>
                        <span class="inline-flex items-center gap-1.5">
                            <span class="h-2.5 w-2.5 rounded-full bg-[#dc2626]" aria-hidden="true"></span>
                            "Fallat"
                        </span>
                        <span class="inline-flex items-center gap-1.5">
                            <span class="h-2.5 w-2.5 rounded-sm bg-[#ab261d]" aria-hidden="true"></span>
                            "< 50%"
                        </span>
                        <span class="inline-flex items-center gap-1.5">
                            <span class="h-2.5 w-2.5 rounded-sm bg-[#f2bf56]" aria-hidden="true"></span>
                            "50–70%"
                        </span>
                        <span class="inline-flex items-center gap-1.5">
                            <span class="h-2.5 w-2.5 rounded-sm bg-[#56973b]" aria-hidden="true"></span>
                            "> 70%"
                        </span>
                        <span class="ml-auto">
                            {move || legend_count()}
                        </span>
                    </div>

                    <div
                        role="status"
                        aria-live="polite"
                        class="flex min-h-12 items-center gap-3 rounded-control border border-line bg-canvas px-3.5 py-2.5 text-sm"
                    >
                        {move || detail_view()}
                    </div>
                </Show>

                <Show when=move || export_error.get().is_some()>
                    <p role="alert" class="text-sm font-semibold text-danger-ink">
                        {move || export_error.get().unwrap_or_default()}
                    </p>
                </Show>
            </div>
        </div>
    }
}

fn start_overlay_export(
    video: HtmlVideoElement,
    stamp: String,
    events: Vec<ShotEvent>,
    duration_ms: f64,
    exporting: RwSignal<bool>,
    progress: RwSignal<i32>,
    error: RwSignal<Option<String>>,
    cancel_slot: Rc<RefCell<Option<Box<dyn Fn()>>>>,
) {
    let Some(canvas) = dom::document()
        .create_element("canvas")
        .ok()
        .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
    else {
        return;
    };
    let vw = video.video_width().max(1) as f64;
    let vh = video.video_height().max(1) as f64;
    let scale = (1280.0 / vw).min(1.0);
    let cw = (vw * scale).round().max(2.0) as u32;
    let ch = (vh * scale).round().max(2.0) as u32;
    canvas.set_width(cw);
    canvas.set_height(ch);
    let Some(ctx) = context_2d(&canvas) else {
        error.set(Some(
            "Aquest navegador no pot generar el vídeo amb el total; descarrega el vídeo original."
                .to_string(),
        ));
        return;
    };
    let Ok(stream) = canvas.capture_stream() else {
        error.set(Some(
            "Aquest navegador no pot generar el vídeo amb el total; descarrega el vídeo original."
                .to_string(),
        ));
        return;
    };
    let mime = pick_recording_mime_type(|m| MediaRecorder::is_type_supported(m));
    let recorder = if mime.is_empty() {
        MediaRecorder::new_with_media_stream(&stream)
    } else {
        let options = MediaRecorderOptions::new();
        options.set_mime_type(&mime);
        MediaRecorder::new_with_media_stream_and_media_recorder_options(&stream, &options)
    };
    let Ok(recorder) = recorder else {
        error.set(Some(
            "No s’ha pogut iniciar la gravació del vídeo amb el total en aquest navegador."
                .to_string(),
        ));
        return;
    };
    let chunks: Rc<RefCell<Vec<Blob>>> = Rc::new(RefCell::new(Vec::new()));
    let cancelled = Rc::new(Cell::new(false));
    let raf_slot: Rc<RefCell<Option<RafHandle>>> = Rc::new(RefCell::new(None));

    let chunks_data = chunks.clone();
    let on_data = Closure::<dyn FnMut(BlobEvent)>::new(move |ev: BlobEvent| {
        if let Some(data) = ev.data() {
            if data.size() > 0.0 {
                chunks_data.borrow_mut().push(data);
            }
        }
    });
    recorder.set_ondataavailable(Some(on_data.as_ref().unchecked_ref()));

    let cancel_fn: Rc<dyn Fn()> = {
        let cancelled = cancelled.clone();
        let raf_slot = raf_slot.clone();
        let video = video.clone();
        let recorder = recorder.clone();
        Rc::new(move || {
            cancelled.set(true);
            raf_slot.borrow_mut().take();
            let _ = video.pause();
            if recorder.state() == RecordingState::Recording {
                let _ = recorder.stop();
            }
        })
    };
    *cancel_slot.borrow_mut() = Some(Box::new({
        let cancel_fn = cancel_fn.clone();
        move || cancel_fn()
    }));

    let on_stop = {
        let cancel_slot = cancel_slot.clone();
        let raf_slot = raf_slot.clone();
        let cancelled = cancelled.clone();
        let chunks = chunks.clone();
        let stream = stream.clone();
        let recorder = recorder.clone();
        let mime = mime.clone();
        let stamp = stamp.clone();
        Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            *cancel_slot.borrow_mut() = None;
            raf_slot.borrow_mut().take();
            exporting.set(false);
            let tracks = stream.get_video_tracks();
            for i in 0..tracks.length() {
                if let Ok(track) = tracks.get(i).dyn_into::<MediaStreamTrack>() {
                    track.stop();
                }
            }
            if cancelled.get() {
                return;
            }
            let parts = js_sys::Array::new();
            for c in chunks.borrow().iter() {
                parts.push(c);
            }
            let recorder_mime = recorder.mime_type();
            let blob_type = if recorder_mime.is_empty() {
                if mime.is_empty() {
                    "video/webm".to_string()
                } else {
                    mime.clone()
                }
            } else {
                recorder_mime
            };
            let options = BlobPropertyBag::new();
            options.set_type(&blob_type);
            let Ok(blob) = Blob::new_with_blob_sequence_and_options(&parts, &options) else {
                return;
            };
            dom::download_blob(
                &blob,
                &format!(
                    "shotcoach-{}-total.{}",
                    stamp,
                    extension_for_mime_type(&blob_type)
                ),
            );
        })
    };
    recorder.set_onstop(Some(on_stop.as_ref().unchecked_ref()));

    exporting.set(true);
    progress.set(0);
    let _ = recorder.start_with_time_slice(200);

    let draw_frame = {
        let ctx = ctx.clone();
        let video = video.clone();
        let events = events.clone();
        let cw_f = cw as f64;
        let ch_f = ch as f64;
        move || {
            let _ = ctx.draw_image_with_html_video_element_and_dw_and_dh(
                &video, 0.0, 0.0, cw_f, ch_f,
            );
            let mut wrapper = Ctx2d(ctx.clone());
            draw_video_hud(
                &mut wrapper,
                cw_f,
                ch_f,
                video.current_time() * 1000.0,
                &events,
            );
        }
    };
    draw_frame();

    let on_time = {
        let draw_frame = draw_frame.clone();
        let video = video.clone();
        Closure::<dyn FnMut()>::new(move || {
            draw_frame();
            let pct = ((video.current_time() * 1000.0 * 100.0) / duration_ms.max(1.0))
                .min(100.0)
                .round() as i32;
            progress.set(pct);
        })
    };
    video.set_ontimeupdate(Some(on_time.as_ref().unchecked_ref()));

    let on_ended = {
        let video = video.clone();
        let recorder = recorder.clone();
        Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            let _ = &on_time;
            video.set_ontimeupdate(None);
            if recorder.state() == RecordingState::Recording {
                let _ = recorder.stop();
            }
        })
    };
    video.set_onended(Some(on_ended.as_ref().unchecked_ref()));

    on_data.forget();
    on_stop.forget();
    on_ended.forget();

    match video.play() {
        Ok(promise) => {
            let cancel_fn = cancel_fn.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if JsFuture::from(promise).await.is_err() {
                    error.set(Some(
                        "No s’ha pogut reproduir el vídeo per generar-ne la còpia amb el total."
                            .to_string(),
                    ));
                    cancel_fn();
                }
            });
        }
        Err(_) => {
            error.set(Some(
                "No s’ha pogut reproduir el vídeo per generar-ne la còpia amb el total.".to_string(),
            ));
            cancel_fn();
        }
    }
}

#[component]
pub fn SessionSummary(
    recording: FinishedRecording,
    on_reset: Callback<()>,
    record_outcome: Option<RecordOutcome>,
) -> impl IntoView {
    let tally = tally_shots(&recording.events);
    let mode: SessionModeConfig = recording.mode.clone();
    let mode_label = mode_option(mode.mode_type).label;
    let goal_maps = zones_and_points_for_events(
        &recording.events,
        recording.rim.as_ref(),
        recording.frame_aspect,
    );
    let goal = evaluate_goal(
        &mode,
        &recording.events,
        &GoalContext {
            now_ms: recording.duration_ms,
            started_at_ms: 0.0,
            zones_by_id: goal_maps.0,
            points_by_id: goal_maps.1,
        },
    );
    let gs = goal.stats.clone();
    let verdict = match mode.mode_type {
        SessionModeType::Intentos => format!(
            "{}/{} encertats ({}%)",
            gs.makes, gs.attempts, tally.percentage
        ),
        SessionModeType::Aciertos | SessionModeType::Contrarreloj => {
            if goal.reached {
                format!(
                    "Objectiu assolit en {}",
                    format_duration(gs.completion_ms.unwrap_or(gs.duration_ms))
                )
            } else {
                format!(
                    "{}/{} encerts — objectiu no assolit",
                    gs.makes,
                    mode.target
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "?".to_string())
                )
            }
        }
        SessionModeType::Racha => {
            if goal.reached {
                format!(
                    "Ratxa de {} aconseguida en {} tirs",
                    mode.target
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| gs.best_streak.to_string()),
                    gs.attempts
                )
            } else {
                format!("Millor ratxa: {} encerts seguits", gs.best_streak)
            }
        }
        SessionModeType::Tiempo => {
            if goal.reached {
                format!(
                    "Temps completat — {} encerts en {}",
                    gs.makes,
                    format_duration(gs.duration_ms)
                )
            } else {
                format!(
                    "Temps aturat als {} — {} encerts",
                    format_duration(gs.duration_ms),
                    gs.makes
                )
            }
        }
        SessionModeType::HastaFallar => format!(
            "Ratxa prèvia al primer tir fallat: {} encerts",
            gs.run_before_first_miss
        ),
        SessionModeType::Puntos => format!(
            "{} punts{}",
            gs.points,
            if goal.reached { " — objectiu assolit" } else { "" }
        ),
        SessionModeType::Zonas => format!(
            "{} zones amb encert{}",
            gs.distinct_zones_made,
            if goal.reached { " — circuit complet" } else { "" }
        ),
        SessionModeType::Duelo => {
            let a = gs.player_makes.get(&ShotPlayer::A).copied().unwrap_or(0);
            let b = gs.player_makes.get(&ShotPlayer::B).copied().unwrap_or(0);
            match gs.winner {
                Some(w) => format!(
                    "Guanya {} ({}–{})",
                    if w == ShotPlayer::A { "A" } else { "B" },
                    a,
                    b
                ),
                None => format!("Sense guanyador encara (A {} — B {})", a, b),
            }
        }
        SessionModeType::Libre => String::new(),
    };

    let video_url = web_sys::Url::create_object_url_with_blob(&recording.blob).unwrap_or_default();
    {
        let url = video_url.clone();
        on_cleanup(move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        });
    }

    let stamp: String = recording
        .started_at
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(14)
        .collect();
    let video_name = format!(
        "shotcoach-{}.{}",
        stamp,
        extension_for_mime_type(&recording.mime_type)
    );
    let json_name = format!("shotcoach-{}.json", stamp);

    let stats: Vec<(&'static str, String, bool)> = vec![
        ("Tirs fets", tally.shots.to_string(), false),
        ("Encistellats", tally.makes.to_string(), false),
        ("Fallats", tally.misses.to_string(), false),
        ("Efectivitat", format!("{}%", tally.percentage), true),
        ("Durada", format_duration(recording.duration_ms), false),
    ];

    let ds = recording.detection_stats;
    let ds_fps = ds
        .map(|d| {
            ((d.processed_frames as f64 / (recording.duration_ms / 1000.0).max(1.0)) * 10.0).round()
                / 10.0
        })
        .unwrap_or(0.0);
    let ds_seen_pct = ds
        .filter(|d| d.processed_frames > 0)
        .map(|d| ((d.ball_seen_frames as f64 * 100.0) / d.processed_frames as f64).round() as i64)
        .unwrap_or(0);
    let ds_occluded_pct = ds
        .filter(|d| d.processed_frames > 0)
        .map(|d| ((d.occluded_frames as f64 * 100.0) / d.processed_frames as f64).round() as i64)
        .unwrap_or(0);

    let download_json: Rc<dyn Fn()> = {
        let started_at = recording.started_at.clone();
        let duration_ms = recording.duration_ms;
        let mime_type = recording.mime_type.clone();
        let events = recording.events.clone();
        let json_name = json_name.clone();
        Rc::new(move || {
            let payload = build_session_export(&started_at, duration_ms, &mime_type, &events);
            if let Ok(json) = serde_json::to_string_pretty(&payload) {
                dom::download_text(&json, &json_name, "application/json");
            }
        })
    };
    let download_json_h = dom::Handle::new_fn0(move || download_json());

    let exporting_overlay = RwSignal::new(false);
    let export_progress = RwSignal::new(0i32);
    let export_error = RwSignal::new(None::<String>);
    let cancel_slot: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::new(RefCell::new(None));

    let download_overlay_video: Rc<dyn Fn()> = {
        let video_url = video_url.clone();
        let stamp = stamp.clone();
        let events = recording.events.clone();
        let duration_ms = recording.duration_ms;
        let cancel_slot = cancel_slot.clone();
        Rc::new(move || {
            if exporting_overlay.get_untracked() {
                return;
            }
            export_error.set(None);
            let Some(video) = dom::document()
                .create_element("video")
                .ok()
                .and_then(|e| e.dyn_into::<HtmlVideoElement>().ok())
            else {
                return;
            };
            video.set_src(&video_url);
            video.set_muted(true);
            dom::set_plays_inline(&video);
            let video_ok = video.clone();
            let stamp_ok = stamp.clone();
            let events_ok = events.clone();
            let cancel_ok = cancel_slot.clone();
            let on_loaded = Closure::once_into_js(move || {
                start_overlay_export(
                    video_ok.clone(),
                    stamp_ok.clone(),
                    events_ok.clone(),
                    duration_ms,
                    exporting_overlay,
                    export_progress,
                    export_error,
                    cancel_ok.clone(),
                );
            });
            video.set_onloadedmetadata(Some(on_loaded.unchecked_ref()));
            let on_error = Closure::once_into_js(move || {
                export_error.set(Some(
                    "No s’ha pogut llegir el vídeo per generar-ne la còpia amb el total."
                        .to_string(),
                ));
            });
            video.set_onerror(Some(on_error.unchecked_ref()));
        })
    };
    let download_overlay_h = dom::Handle::new_fn0(move || download_overlay_video());

    let cancel_overlay_export: Rc<dyn Fn()> = {
        let cancel_slot = cancel_slot.clone();
        Rc::new(move || {
            if let Some(f) = cancel_slot.borrow().as_ref() {
                f();
            }
        })
    };
    let cancel_overlay_h = dom::Handle::new_fn0(move || cancel_overlay_export());

    let record_is_record = record_outcome.as_ref().map(|o| o.is_record).unwrap_or(false);
    let record_previous_best = record_outcome
        .as_ref()
        .and_then(|o| o.previous_best.clone());
    let record_counted = record_outcome
        .as_ref()
        .map(|o| o.record.counted)
        .unwrap_or(false);
    let has_previous_best = record_previous_best.is_some();
    let previous_best_text = record_previous_best
        .as_ref()
        .map(|r| format_metric(r))
        .unwrap_or_default();
    let previous_best_h = dom::Handle::new_fn0r(move || previous_best_text.clone());
    let previous_best_line = move || format!("Rècord actual: {}", previous_best_h.call_r::<String>());

    let stats_cards = stats
        .into_iter()
        .map(|(label, value, highlight)| {
            view! {
                <div class=format!("{} p-4", CARD)>
                    <dt class="text-xs text-ink-muted">{label}</dt>
                    <dd class=format!(
                        "mt-1 text-2xl font-extrabold tabular-nums {}",
                        if highlight { "text-brand-text" } else { "text-ink" }
                    )>
                        {value}
                    </dd>
                </div>
            }
        })
        .collect_view();

    let started_at_for_map = recording.started_at.clone();
    let events_for_map = recording.events.clone();
    let rim_for_map = recording.rim;
    let frame_aspect_for_map = if recording.frame_aspect > 0.0 {
        recording.frame_aspect
    } else {
        16.0 / 9.0
    };
    let stamp_for_map = stamp.clone();

    view! {
        <section aria-labelledby="summary-title" class="animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-6">
            <header class="flex flex-col gap-1">
                <div>
                    <span class=format!("{} {}", BADGE_BASE, BADGE_BRAND)>"Sessió acabada"</span>
                </div>
                <h2 id="summary-title" class="mt-1 text-2xl font-bold text-ink sm:text-3xl">
                    "Resum de l'entrenament"
                </h2>
                <p class="text-sm text-ink-muted">
                    "Revisa el vídeo, consulta el mapa de tirs i descarrega la sessió en aquest dispositiu."
                </p>
            </header>

            <dl class="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-5">
                {stats_cards.clone()}
            </dl>

            <Show when=move || mode.mode_type != SessionModeType::Libre>
                <div class=format!("{} flex flex-col gap-1 p-4", CARD)>
                    <span class=format!(
                        "{} {}",
                        BADGE_BASE,
                        if goal.reached { BADGE_SUCCESS } else { BADGE_NEUTRAL }
                    )>
                        <span
                            class=format!(
                                "h-1.5 w-1.5 shrink-0 rounded-full {}",
                                if goal.reached { DOT_SUCCESS } else { DOT_NEUTRAL }
                            )
                            aria-hidden="true"
                        ></span>
                        {mode_label}
                    </span>
                    <p class="mt-1 font-semibold text-ink">{verdict.clone()}</p>
                    <Show when=move || record_is_record>
                        <p class="text-sm font-semibold text-brand-text">"Nou rècord en aquest mode!"</p>
                    </Show>
                    <Show when=move || !record_is_record && has_previous_best && record_counted>
                        <p class="text-sm text-ink-muted">
                            {move || previous_best_line()}
                        </p>
                    </Show>
                </div>
            </Show>

            <Show when=move || ds.is_some()>
                <div class=format!("{} flex flex-col gap-1 p-4", CARD)>
                    <span class=format!("{} {}", BADGE_BASE, BADGE_NEUTRAL)>
                        <span class=format!("h-1.5 w-1.5 shrink-0 rounded-full {}", DOT_NEUTRAL) aria-hidden="true"></span>
                        "Qualitat de detecció"
                    </span>
                    <p class="text-sm text-ink">
                        {format!(
                            "Anàlisi a {} fps · pilota vista el {}% · vista tapada el {}%",
                            ds_fps, ds_seen_pct, ds_occluded_pct
                        )}
                    </p>
                    <Show when=move || (ds_seen_pct < 30)>
                        <p class="text-sm text-ink-muted">
                            "Molt poc senyal de pilota: apropa la càmera al tirador o revisa la calibració de l’aro."
                        </p>
                    </Show>
                    <Show when=move || (ds_occluded_pct > 15)>
                        <p class="text-sm text-ink-muted">
                            "Moltes oclusions: mentre algú passa per davant de la càmera el recompte s’atura."
                        </p>
                    </Show>
                </div>
            </Show>

            <div class=format!("{} overflow-hidden", CARD)>
                <video
                    class="block max-h-[60vh] w-full bg-black"
                    src=video_url.clone()
                    controls
                    playsinline
                    aria-label="Vídeo de la sessió gravada"
                ></video>
            </div>

            <ShotMapPanel
                events=events_for_map
                rim=rim_for_map
                frame_aspect=frame_aspect_for_map
                stamp=stamp_for_map
                started_at=started_at_for_map
            />

            <div class="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
                <button
                    type="button"
                    class=format!("{} {} {}", BTN_BASE, BTN_PRIMARY, BTN_LG)
                    disabled=move || exporting_overlay.get()
                    on:click=move |_| download_overlay_h.call()
                >
                    {move || {
                        if exporting_overlay.get() {
                            format!("Generant vídeo amb el total… {}%", export_progress.get())
                        } else {
                            "Descarregar vídeo amb el total".to_string()
                        }
                    }}
                </button>
                <Show when=move || exporting_overlay.get()>
                    <button
                        type="button"
                        class=format!("{} {} {}", BTN_BASE, BTN_GHOST, BTN_LG)
                        on:click=move |_| cancel_overlay_h.call()
                    >
                        "Cancel·la"
                    </button>
                </Show>
                <a
                    class=format!("{} {} {}", BTN_BASE, BTN_SECONDARY, BTN_LG)
                    href=video_url.clone()
                    download=video_name
                >
                    "Descarregar el vídeo original"
                </a>
                <button
                    type="button"
                    class=format!("{} {} {}", BTN_BASE, BTN_SECONDARY, BTN_LG)
                    on:click=move |_| download_json_h.call()
                >
                    "Descarregar les dades de la sessió (.json)"
                </button>
                <button
                    type="button"
                    class=format!("{} {} {}", BTN_BASE, BTN_GHOST, BTN_LG)
                    on:click=move |_| on_reset.run(())
                >
                    "Nova sessió"
                </button>
            </div>

            <Show when=move || export_error.get().is_some()>
                <p role="alert" class="text-sm text-danger-text">
                    {move || export_error.get().unwrap_or_default()}
                </p>
            </Show>

            <p class="text-sm text-ink-muted">
                "El vídeo amb el total es genera en aquest dispositiu reproduint la gravació (tarda el mateix que el vídeo). El vídeo es descarrega en aquest dispositiu. La pujada automàtica a l'ordinador queda fora d'aquesta primera versió."
            </p>
        </section>
    }
}
