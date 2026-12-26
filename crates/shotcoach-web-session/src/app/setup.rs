use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, MediaStream, ResizeObserver};

use super::audio_engine;
use super::camera;
use super::canvas::{context_2d, draw_video_full};
use super::dom::{self, IntervalHandle};
use super::DeviceCameraStatus;

use crate::logic::audio::{
    report_text, AudioAlertSettings, ShotSoundPreset, SOUND_PRESETS,
};
use crate::logic::ball::{BallColor, BallDetector, BallDetectorOptions};
use crate::logic::detection::{LiveShotTracker, LiveShotTrackerOptions, TrackPoint};
use crate::logic::guidance::{
    detect_hoop, estimate_light_stability, estimate_shift, refine_rim_cx, rim_from_two_taps,
    to_cover_point, to_cover_rect, to_grayscale, HoopBox, HoopTracker, RimEllipse, StabilityTracker,
};

#[derive(Clone, Copy, PartialEq, Default)]
struct Guidance {
    stable: bool,
    stable_progress: f64,
    hoop_box: Option<HoopBox>,
    light_stable: bool,
}

#[derive(Clone)]
struct CalibSample {
    r: f64,
    g: f64,
    b: f64,
    n: f64,
    points: Vec<TrackPoint>,
}

struct ListenerKeep {
    target: web_sys::EventTarget,
    event: &'static str,
    closure: Closure<dyn FnMut()>,
}

impl Drop for ListenerKeep {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback(
            self.event,
            self.closure.as_ref().unchecked_ref(),
        );
    }
}

struct ObserverKeep {
    observer: ResizeObserver,
    _cb: Closure<dyn FnMut(js_sys::Array)>,
}

impl Drop for ObserverKeep {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

const CHECKLIST: [&str; 4] = [
    "Col·loca el mòbil en horitzontal i estable, en trípode o ben recolzat.",
    "Enquadra el tirador sencer, sense tallar el cap ni els peus.",
    "Deixa marge superior per veure l'arc sencer i l'entrada al cèrcol.",
    "Busca bona llum a la pista i evita contrallums forts.",
];

fn sample_color_at(data: &[u8], w: usize, h: usize, x: f64, y: f64) -> Option<BallColor> {
    let cx = (x * w as f64).round() as isize;
    let cy = (y * h as f64).round() as isize;
    if cx < 1 || cy < 1 || cx >= w as isize - 1 || cy >= h as isize - 1 {
        return None;
    }
    let mut r = 0.0;
    let mut g = 0.0;
    let mut b = 0.0;
    let mut n = 0.0;
    for dy in -1..=1isize {
        for dx in -1..=1isize {
            let p = (((cy + dy) as usize) * w + (cx + dx) as usize) * 4;
            if p + 2 >= data.len() {
                continue;
            }
            r += data[p] as f64;
            g += data[p + 1] as f64;
            b += data[p + 2] as f64;
            n += 1.0;
        }
    }
    if n == 0.0 {
        None
    } else {
        Some(BallColor {
            r: (r / n).round(),
            g: (g / n).round(),
            b: (b / n).round(),
        })
    }
}

#[component]
pub fn CameraSetup(
    stream: RwSignal<Option<MediaStream>>,
    status: RwSignal<DeviceCameraStatus>,
    error: RwSignal<Option<String>>,
    on_start_camera: Callback<()>,
    on_ready: Callback<Option<RimEllipse>>,
    on_back: Callback<()>,
    audio_settings: RwSignal<AudioAlertSettings>,
    on_ball_color_learned: Callback<Option<BallColor>>,
) -> impl IntoView {
    let video_ref = NodeRef::<html::Video>::new();
    let frame_ref = NodeRef::<html::Div>::new();

    let show_help = RwSignal::new(false);
    let show_audio = RwSignal::new(false);
    let is_portrait = RwSignal::new(
        dom::window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0)
            > dom::window().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0),
    );
    let frame_size = RwSignal::new((0.0f64, 0.0f64));
    let video_size = RwSignal::new((0.0f64, 0.0f64));
    let manual_mode = RwSignal::new(false);
    let manual_center = RwSignal::new(None::<(f64, f64)>);
    let manual_rim = RwSignal::new(None::<RimEllipse>);
    let calibrated_rim = RwSignal::new(None::<RimEllipse>);
    let pending_rim = RwSignal::new(None::<RimEllipse>);
    let calibration_requested = RwSignal::new(false);
    let zoom_caps = RwSignal::new(None::<(f64, f64)>);
    let zoom_value = RwSignal::new(1.0f64);
    let guidance = RwSignal::new(Guidance::default());

    if status.get_untracked() == DeviceCameraStatus::Idle {
        on_start_camera.run(());
    }

    Effect::new(move |_| {
        let current = stream.get();
        let Some(video) = video_ref.get() else {
            return;
        };
        manual_mode.set(false);
        manual_center.set(None);
        manual_rim.set(None);
        calibrated_rim.set(None);
        pending_rim.set(None);
        calibration_requested.set(false);
        zoom_value.set(1.0);
        if let Some(s) = current {
            video.set_src_object(Some(&s));
            video.set_muted(true);
            dom::set_plays_inline(&video);
            let _ = video.play();
            zoom_caps.set(camera::zoom_caps(&s));
            camera::lock_exposure_focus(&s);
        } else {
            video.set_src_object(None);
            zoom_caps.set(None);
        }
    });

    let resize_keep: Rc<RefCell<Option<ListenerKeep>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let update = move || {
            let portrait = dom::window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(0.0)
                > dom::window().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
            is_portrait.set(portrait);
        };
        update();
        let closure = Closure::<dyn FnMut()>::new(update);
        let target: web_sys::EventTarget = dom::window().into();
        let _ = target.add_event_listener_with_callback("resize", closure.as_ref().unchecked_ref());
        *resize_keep.borrow_mut() = Some(ListenerKeep {
            target,
            event: "resize",
            closure,
        });
    });

    let observer_keep: Rc<RefCell<Option<ObserverKeep>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let Some(frame) = frame_ref.get() else {
            return;
        };
        let frame_c = frame.clone();
        let measure = move || {
            let w = frame_c.client_width() as f64;
            let h = frame_c.client_height() as f64;
            if frame_size.get_untracked() != (w, h) {
                frame_size.set((w, h));
            }
        };
        measure();
        let frame_c2 = frame.clone();
        let closure = Closure::<dyn FnMut(js_sys::Array)>::new(move |_| {
            let w = frame_c2.client_width() as f64;
            let h = frame_c2.client_height() as f64;
            if frame_size.get_untracked() != (w, h) {
                frame_size.set((w, h));
            }
        });
        if let Ok(observer) = ResizeObserver::new(closure.as_ref().unchecked_ref()) {
            observer.observe(&frame);
            *observer_keep.borrow_mut() = Some(ObserverKeep {
                observer,
                _cb: closure,
            });
        }
    });

    let video_listener_keep: Rc<RefCell<Option<ListenerKeep>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let Some(video) = video_ref.get() else {
            return;
        };
        let video_c = video.clone();
        let update = move || {
            let w = video_c.video_width() as f64;
            let h = video_c.video_height() as f64;
            if video_size.get_untracked() != (w, h) {
                video_size.set((w, h));
            }
        };
        update();
        let video_c2 = video.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            let w = video_c2.video_width() as f64;
            let h = video_c2.video_height() as f64;
            if video_size.get_untracked() != (w, h) {
                video_size.set((w, h));
            }
        });
        let target: web_sys::EventTarget = video.into();
        let _ = target.add_event_listener_with_callback("loadedmetadata", closure.as_ref().unchecked_ref());
        let _ = target.add_event_listener_with_callback("resize", closure.as_ref().unchecked_ref());
        *video_listener_keep.borrow_mut() = Some(ListenerKeep {
            target,
            event: "resize",
            closure,
        });
    });

    let interval_slot: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let has_stream = stream.get().is_some();
        *interval_slot.borrow_mut() = None;
        if !has_stream {
            guidance.set(Guidance::default());
            return;
        }
        let slot = interval_slot.clone();
        let small_canvas = dom::document()
            .create_element("canvas")
            .ok()
            .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok());
        let hoop_canvas = dom::document()
            .create_element("canvas")
            .ok()
            .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok());
        let (Some(small_canvas), Some(hoop_canvas)) = (small_canvas, hoop_canvas) else {
            return;
        };
        let Some(small_ctx) = context_2d(&small_canvas) else {
            return;
        };
        let Some(hoop_ctx) = context_2d(&hoop_canvas) else {
            return;
        };
        let mut stability = StabilityTracker::default();
        let mut hoop_tracker = HoopTracker::new(5, 0.06, 3);
        let mut prev_gray: Option<Vec<f32>> = None;
        let mut prev_dims = (0usize, 0usize);
        let mut light_means: Vec<f64> = Vec::new();
        let mut calib_detector: Option<BallDetector> = None;
        let mut calib_tracker: Option<LiveShotTracker> = None;
        let calib_samples: Rc<RefCell<HashMap<u64, CalibSample>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let hoop_data: Rc<RefCell<(usize, usize, Vec<u8>)>> =
            Rc::new(RefCell::new((0, 0, Vec::new())));

        let handle = IntervalHandle::spawn(100, move || {
            let Some(video) = video_ref.get_untracked() else {
                return;
            };
            if dom::document().hidden()
                || video.ready_state() < 2
                || video.video_width() == 0
                || video.video_height() == 0
            {
                return;
            }
            let width = 160u32;
            let height = ((width as f64 * video.video_height() as f64)
                / video.video_width() as f64)
                .round()
                .max(1.0) as u32;
            let Some(frame) = draw_video_full(&video, &small_canvas, &small_ctx, width, height)
            else {
                return;
            };
            let gray = to_grayscale(&frame);
            let now = dom::now_ms();
            let shift = match &prev_gray {
                Some(prev) if prev_dims == (width as usize, height as usize) => {
                    estimate_shift(prev, &gray, width as usize, height as usize)
                }
                _ => f64::INFINITY,
            };
            let stable = stability.update(shift, now);
            prev_gray = Some(gray.clone());
            prev_dims = (width as usize, height as usize);

            let hoop_w = 640u32;
            let hoop_h = ((hoop_w as f64 * video.video_height() as f64)
                / video.video_width() as f64)
                .round()
                .max(1.0) as u32;
            let hoop_found = draw_video_full(&video, &hoop_canvas, &hoop_ctx, hoop_w, hoop_h)
                .and_then(|hoop_frame| {
                    *hoop_data.borrow_mut() = (
                        hoop_frame.width,
                        hoop_frame.height,
                        hoop_frame.data.clone(),
                    );
                    detect_hoop(&hoop_frame)
                });

            let calib_active = calibration_requested.get_untracked()
                && pending_rim.get_untracked().is_some();
            if calib_active {
                if calib_tracker.is_none() {
                    let rim = pending_rim.get_untracked().unwrap();
                    let samples = calib_samples.clone();
                    let data_ref = hoop_data.clone();
                    let on_track: crate::logic::detection::TrackUpdateCallback =
                        Box::new(move |track_id, points, _t| {
                            let Some(last) = points.last() else {
                                return;
                            };
                            let (w, h, data) = {
                                let d = data_ref.borrow();
                                (d.0, d.1, d.2.clone())
                            };
                            let Some(c) = sample_color_at(&data, w, h, last.x, last.y) else {
                                return;
                            };
                            let mut map = samples.borrow_mut();
                            let prev = map.get(&track_id).cloned();
                            let n = prev.as_ref().map(|p| p.n).unwrap_or(0.0) + 1.0;
                            let (pr, pg, pb) = prev
                                .as_ref()
                                .map(|p| (p.r, p.g, p.b))
                                .unwrap_or((0.0, 0.0, 0.0));
                            map.insert(
                                track_id,
                                CalibSample {
                                    r: (pr * (n - 1.0) + c.r) / n,
                                    g: (pg * (n - 1.0) + c.g) / n,
                                    b: (pb * (n - 1.0) + c.b) / n,
                                    n,
                                    points: points.to_vec(),
                                },
                            );
                        });
                    calib_detector = Some(BallDetector::new(BallDetectorOptions::default()));
                    calib_tracker = Some(LiveShotTracker::new(
                        rim,
                        LiveShotTrackerOptions {
                            gap_ms: 700.0,
                            on_track_update: Some(on_track),
                            ..Default::default()
                        },
                    ));
                }
                let (w, h, data) = {
                    let d = hoop_data.borrow();
                    (d.0, d.1, d.2.clone())
                };
                let frame = crate::logic::guidance::RgbaFrame {
                    width: w,
                    height: h,
                    data,
                };
                let candidates = calib_detector.as_mut().unwrap().detect(&frame);
                let shot = calib_tracker.as_mut().unwrap().update(&candidates, now);
                if let Some(shot) = shot {
                    let mut best_id: Option<u64> = None;
                    let mut best_dist = f64::INFINITY;
                    for (id, s) in calib_samples.borrow().iter() {
                        for p in &s.points {
                            if p.t > shot.t_ms {
                                continue;
                            }
                            let d = ((p.x - shot.release_x).powi(2)
                                + (p.y - shot.release_y).powi(2))
                            .sqrt();
                            if d < best_dist {
                                best_dist = d;
                                best_id = Some(*id);
                            }
                        }
                    }
                    let color = best_id.and_then(|id| {
                        calib_samples.borrow().get(&id).map(|s| BallColor {
                            r: s.r.round(),
                            g: s.g.round(),
                            b: s.b.round(),
                        })
                    });
                    if let Some(rim) = pending_rim.get_untracked() {
                        calibrated_rim.set(Some(refine_rim_cx(rim, shot.row_offset)));
                    }
                    on_ball_color_learned.run(color);
                    calibration_requested.set(false);
                    pending_rim.set(None);
                }
            } else {
                calib_tracker = None;
                calib_detector = None;
                calib_samples.borrow_mut().clear();
            }

            let mean_lum = if gray.is_empty() {
                0.0
            } else {
                gray.iter().map(|v| *v as f64).sum::<f64>() / gray.len() as f64
            };
            light_means.push(mean_lum);
            if light_means.len() > 30 {
                light_means.remove(0);
            }
            let light = estimate_light_stability(&light_means);
            let tracked = hoop_tracker.update(hoop_found);
            let next = Guidance {
                stable,
                stable_progress: (stability.progress_at(now) * 100.0).round() / 100.0,
                hoop_box: tracked,
                light_stable: light.stable,
            };
            if guidance.get_untracked() != next {
                guidance.set(next);
            }
        });
        *slot.borrow_mut() = Some(handle);
    });

    let rim_candidate = move || {
        calibrated_rim
            .get()
            .or(manual_rim.get())
            .or(guidance.get().hoop_box.and_then(|b| b.rim))
    };
    let can_start = move || {
        calibrated_rim.get().is_some()
            || manual_rim.get().is_some()
            || (guidance.get().hoop_box.is_some() && guidance.get().stable)
    };

    let handle_ready = move || {
        dom::enter_camera_display_mode();
        audio_engine::unlock();
        on_ready.run(rim_candidate());
    };

    let handle_pointer_down = move |ev: web_sys::PointerEvent| {
        if !manual_mode.get_untracked() {
            return;
        }
        let Some(frame) = frame_ref.get_untracked() else {
            return;
        };
        let (fw, fh) = frame_size.get_untracked();
        let (vw, vh) = video_size.get_untracked();
        if fw <= 0.0 || fh <= 0.0 || vw <= 0.0 || vh <= 0.0 {
            return;
        }
        let rect = frame.get_bounding_client_rect();
        let (x, y) = to_cover_point(
            ev.client_x() as f64 - rect.left(),
            ev.client_y() as f64 - rect.top(),
            fw,
            fh,
            vw,
            vh,
        );
        if let Some(center) = manual_center.get_untracked() {
            let rim = rim_from_two_taps(center, (x, y), vw / vh);
            manual_rim.set(Some(rim));
            manual_center.set(None);
            manual_mode.set(false);
        } else {
            manual_center.set(Some((x, y)));
        }
    };

    let frame_layer = move || {
        let (fw, fh) = frame_size.get();
        let (vw, vh) = video_size.get();
        if fw > 0.0 && fh > 0.0 && vw > 0.0 && vh > 0.0 {
            Some(to_cover_rect(0.0, 0.0, 1.0, 1.0, fw, fh, vw, vh))
        } else {
            None
        }
    };
    let hoop_rect = move || {
        let (fw, fh) = frame_size.get();
        let (vw, vh) = video_size.get();
        let b = guidance.get().hoop_box?;
        if fw > 0.0 && fh > 0.0 && vw > 0.0 && vh > 0.0 {
            Some(to_cover_rect(b.x, b.y, b.width, b.height, fw, fh, vw, vh))
        } else {
            None
        }
    };
    let manual_rim_rect = move || {
        let (fw, fh) = frame_size.get();
        let (vw, vh) = video_size.get();
        let r = manual_rim.get()?;
        if fw > 0.0 && fh > 0.0 && vw > 0.0 && vh > 0.0 {
            Some(to_cover_rect(
                r.cx - r.rx,
                r.cy - r.ry,
                r.rx * 2.0,
                r.ry * 2.0,
                fw,
                fh,
                vw,
                vh,
            ))
        } else {
            None
        }
    };
    let manual_center_rect = move || {
        let (fw, fh) = frame_size.get();
        let (vw, vh) = video_size.get();
        let c = manual_center.get()?;
        if fw > 0.0 && fh > 0.0 && vw > 0.0 && vh > 0.0 {
            Some(to_cover_rect(
                c.0 - 0.012,
                c.1 - 0.02,
                0.024,
                0.04,
                fw,
                fh,
                vw,
                vh,
            ))
        } else {
            None
        }
    };

    let update_audio = move |patch: &dyn Fn(&mut AudioAlertSettings)| {
        let mut next = audio_settings.get_untracked();
        patch(&mut next);
        audio_settings.set(next);
    };

    view! {
        <section class="setup-screen" aria-labelledby="setup-title">
            <h2 id="setup-title" class="sr-only">"Enquadra la sessió abans de gravar"</h2>
            <div
                node_ref=frame_ref
                class="setup-camera"
                on:pointerdown=handle_pointer_down
                style=move || if stream.get().is_some() && manual_mode.get() { "cursor: crosshair;" } else { "" }
            >
                <video
                    node_ref=video_ref
                    class="setup-camera__video"
                    autoplay
                    muted
                    aria-label="Vista prèvia de la càmera"
                />
                <Show when=move || stream.get().is_none()>
                    <div class="video-placeholder" role="status">
                        <svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-10 w-10 text-brand-300" aria-hidden="true">
                            <path d="M10.66 6H14a2 2 0 0 1 2 2v2.5l5.248-3.062A.5.5 0 0 1 22 7.87v8.196" />
                            <path d="M16 16a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h2" />
                            <line x1="2" x2="22" y1="2" y2="22" />
                        </svg>
                        <p>{move || if status.get() == DeviceCameraStatus::Requesting { "Activant la càmera…" } else { "La vista prèvia apareixerà aquí" }}</p>
                        <Show when=move || error.get().is_some()>
                            <p role="alert" class="max-w-md rounded-control border border-danger-ink/30 bg-danger-surface px-3.5 py-3 text-sm leading-relaxed text-danger-ink">
                                {move || error.get().unwrap_or_default()}
                            </p>
                        </Show>
                        <Show when=move || status.get() != DeviceCameraStatus::Requesting>
                            <button
                                type="button"
                                class="inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-3.5 py-2 text-sm font-semibold text-white shadow-sm hover:bg-brand-600"
                                on:click=move |_| on_start_camera.run(())
                            >
                                {move || if error.get().is_some() { "Tornar-ho a provar" } else { "Activar la càmera" }}
                            </button>
                        </Show>
                    </div>
                </Show>
                <Show when=move || stream.get().is_some() && frame_layer().is_some()>
                    <div
                        class="frame-guide-layer"
                        style=move || {
                            let r = frame_layer().unwrap_or_default();
                            format!("left: {}%; top: {}%; width: {}%; height: {}%;", r.left, r.top, r.width, r.height)
                        }
                    >
                        <div class="frame-guide" aria-hidden="true">
                            <span class="frame-guide__line frame-guide__line--v1"></span>
                            <span class="frame-guide__line frame-guide__line--v2"></span>
                            <span class="frame-guide__line frame-guide__line--h1"></span>
                            <span class="frame-guide__line frame-guide__line--h2"></span>
                            <span class="frame-guide__box frame-guide__box--arc"></span>
                            <span class="frame-guide__box frame-guide__box--shooter"></span>
                            <span class="frame-guide__label frame-guide__label--arc">"Arc i cèrcol"</span>
                            <span class="frame-guide__label frame-guide__label--shooter">"Tirador complet"</span>
                        </div>
                    </div>
                </Show>
                <Show when=move || stream.get().is_some() && hoop_rect().is_some() && manual_rim.get().is_none() && !manual_mode.get()>
                    <span
                        class="hoop-detected"
                        style=move || {
                            let r = hoop_rect().unwrap_or_default();
                            format!("left: {}%; top: {}%; width: {}%; height: {}%;", r.left, r.top, r.width, r.height)
                        }
                        aria-hidden="true"
                    ></span>
                </Show>
                <Show when=move || stream.get().is_some() && manual_rim_rect().is_some()>
                    <span
                        class="hoop-detected"
                        style=move || {
                            let r = manual_rim_rect().unwrap_or_default();
                            format!("left: {}%; top: {}%; width: {}%; height: {}%; border-radius: 50%;", r.left, r.top, r.width, r.height)
                        }
                        aria-hidden="true"
                    ></span>
                </Show>
                <Show when=move || stream.get().is_some() && manual_center_rect().is_some()>
                    <span
                        class="hoop-detected"
                        style=move || {
                            let r = manual_center_rect().unwrap_or_default();
                            format!("left: {}%; top: {}%; width: {}%; height: {}%; border-radius: 50%;", r.left, r.top, r.width, r.height)
                        }
                        aria-hidden="true"
                    ></span>
                </Show>
                <Show when=move || stream.get().is_some() && is_portrait.get()>
                    <p class="orientation-warning" role="status">
                        <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-5 w-5 shrink-0" aria-hidden="true">
                            <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" />
                            <path d="M12 9v4" />
                            <path d="M12 17h.01" />
                        </svg>
                        "Gira el mòbil en horitzontal."
                    </p>
                </Show>
            </div>

            <div class="setup-topbar">
                <button
                    type="button"
                    class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                    on:click=move |_| on_back.run(())
                    aria-label="Enrere"
                    title="Enrere"
                >
                    <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-4 w-4" aria-hidden="true">
                        <path d="m12 19-7-7 7-7" />
                        <path d="M19 12H5" />
                    </svg>
                </button>
                <Show when=move || stream.get().is_some()>
                    <div class="setup-checks" role="status" aria-live="polite">
                        <span class=move || format!("setup-pill {}", if guidance.get().stable { "is-ok" } else { "" })>
                            <span class="setup-pill__dot" aria-hidden="true"></span>
                            {move || if guidance.get().stable { "Estable" } else { "Mantén quiet" }}
                            <Show when=move || !guidance.get().stable>
                                <span class="setup-pill__progress" aria-hidden="true">
                                    <span style=move || format!("width: {}%", (guidance.get().stable_progress * 100.0).round())></span>
                                </span>
                            </Show>
                        </span>
                        <span class=move || {
                            let g = guidance.get();
                            let ok = g.hoop_box.is_some() || manual_rim.get().is_some() || calibrated_rim.get().is_some();
                            format!("setup-pill {}", if ok { "is-ok" } else { "" })
                        }>
                            <span class="setup-pill__dot" aria-hidden="true"></span>
                            {move || {
                                if manual_mode.get() {
                                    if manual_center.get().is_some() { "Toca la vora del cèrcol".to_string() } else { "Toca el centre del cèrcol".to_string() }
                                } else if calibrated_rim.get().is_some() {
                                    "Aro calibrat".to_string()
                                } else if manual_rim.get().is_some() {
                                    "Aro manual".to_string()
                                } else if let Some(b) = guidance.get().hoop_box {
                                    if b.score < 0.7 { "Aro poc segur".to_string() } else { "Aro detectat".to_string() }
                                } else {
                                    "Enfoca el cèrcol".to_string()
                                }
                            }}
                        </span>
                        <span class=move || format!("setup-pill {}", if guidance.get().light_stable { "is-ok" } else { "" })>
                            <span class="setup-pill__dot" aria-hidden="true"></span>
                            {move || if guidance.get().light_stable { "Llum estable" } else { "Llum inestable" }}
                        </span>
                    </div>
                </Show>
                <button
                    type="button"
                    class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                    on:click=move |_| { show_audio.update(|v| *v = !*v); show_help.set(false); }
                    aria-label="Configuració d'àudio"
                    title="Configuració d'àudio"
                >
                    <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-4 w-4" aria-hidden="true">
                        <path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z" />
                        <path d="M16 9a5 5 0 0 1 0 6" />
                        <path d="M19.364 18.364a9 9 0 0 0 0-12.728" />
                    </svg>
                </button>
                <button
                    type="button"
                    class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                    on:click=move |_| { show_help.update(|v| *v = !*v); show_audio.set(false); }
                    aria-label="Ajuda d'enquadrament"
                    title="Ajuda d'enquadrament"
                >
                    <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-4 w-4" aria-hidden="true">
                        <rect width="8" height="4" x="8" y="2" rx="1" ry="1" />
                        <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2" />
                        <path d="m9 14 2 2 4-4" />
                    </svg>
                </button>
            </div>

            <Show when=move || show_help.get()>
                <div class="setup-sheet" role="dialog" aria-label="Ajuda d'enquadrament">
                    <div class="flex items-start gap-2">
                        <div>
                            <h3 class="text-sm font-bold text-white">"Abans de començar"</h3>
                            <ul class="mt-2 list-disc space-y-1.5 pl-4 text-[0.8rem] leading-snug text-white/85 marker:text-brand-300">
                                {CHECKLIST.iter().map(|item| view! { <li>{*item}</li> }).collect_view()}
                            </ul>
                        </div>
                    </div>
                    <button
                        type="button"
                        class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                        disabled=move || status.get() == DeviceCameraStatus::Requesting
                        on:click=move |_| on_start_camera.run(())
                    >
                        {move || if status.get() == DeviceCameraStatus::Requesting { "Activant la càmera…" } else { "Reactivar la càmera" }}
                    </button>
                    <p class="text-xs leading-relaxed text-white/65">
                        "Si la imatge es talla, allunya una mica el mòbil o baixa l'enquadrament fins que es vegin el tirador i el cèrcol."
                    </p>
                </div>
            </Show>

            <Show when=move || show_audio.get()>
                <div class="setup-sheet" role="dialog" aria-label="Configuració d'àudio">
                    <div class="flex items-center gap-2">
                        <h3 class="text-sm font-bold text-white">"Avisos d'àudio"</h3>
                    </div>
                    <label class="audio-field">
                        <span>"So en cada tir"</span>
                        <input
                            type="checkbox"
                            prop:checked=move || audio_settings.get().per_shot_sound
                            on:change=move |ev| {
                                let checked = event_target_checked(&ev);
                                update_audio(&|s| s.per_shot_sound = checked);
                            }
                        />
                    </label>
                    <label class="audio-field">
                        <span>"So si encerta"</span>
                        <select
                            aria-label="So si encerta"
                            prop:value=move || audio_settings.get().made_sound.as_str().to_string()
                            disabled=move || !audio_settings.get().per_shot_sound
                            on:change=move |ev| {
                                let v = event_target_value(&ev);
                                if let Some(p) = ShotSoundPreset::from_str(&v) {
                                    update_audio(&|s| s.made_sound = p);
                                }
                            }
                        >
                            {SOUND_PRESETS.iter().map(|p| view! { <option value=p.as_str()>{p.label()}</option> }).collect_view()}
                        </select>
                    </label>
                    <label class="audio-field">
                        <span>"So si falla"</span>
                        <select
                            aria-label="So si falla"
                            prop:value=move || audio_settings.get().miss_sound.as_str().to_string()
                            disabled=move || !audio_settings.get().per_shot_sound
                            on:change=move |ev| {
                                let v = event_target_value(&ev);
                                if let Some(p) = ShotSoundPreset::from_str(&v) {
                                    update_audio(&|s| s.miss_sound = p);
                                }
                            }
                        >
                            {SOUND_PRESETS.iter().map(|p| view! { <option value=p.as_str()>{p.label()}</option> }).collect_view()}
                        </select>
                    </label>
                    <div class="flex flex-wrap gap-2">
                        <button
                            type="button"
                            class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                            on:click=move |_| {
                                audio_engine::unlock();
                                audio_engine::play_preset(audio_settings.get_untracked().made_sound);
                            }
                        >
                            "Prova encert"
                        </button>
                        <button
                            type="button"
                            class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                            on:click=move |_| {
                                audio_engine::unlock();
                                audio_engine::play_preset(audio_settings.get_untracked().miss_sound);
                            }
                        >
                            "Prova fallada"
                        </button>
                    </div>
                    <label class="audio-field">
                        <span>"Informe parlat"</span>
                        <input
                            type="checkbox"
                            prop:checked=move || audio_settings.get().spoken_report
                            on:change=move |ev| {
                                let checked = event_target_checked(&ev);
                                update_audio(&|s| s.spoken_report = checked);
                            }
                        />
                    </label>
                    <label class="audio-field">
                        <span>"Anuncia cada (tirs)"</span>
                        <input
                            type="number"
                            aria-label="Anuncia cada tirs"
                            min="5"
                            max="500"
                            step="5"
                            prop:value=move || audio_settings.get().report_every.to_string()
                            disabled=move || !audio_settings.get().spoken_report
                            on:input=move |ev| {
                                if let Ok(value) = event_target_value(&ev).trim().parse::<f64>() {
                                    if value.is_finite() {
                                        let clamped = (value.trunc() as i64).clamp(5, 500);
                                        update_audio(&|s| s.report_every = clamped);
                                    }
                                }
                            }
                        />
                    </label>
                    <button
                        type="button"
                        class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 self-start rounded-control px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-white/10"
                        on:click=move |_| {
                            audio_engine::unlock();
                            audio_engine::speak(&report_text(27, 50));
                        }
                    >
                        "Prova la veu"
                    </button>
                    <p class="text-xs leading-relaxed text-white/65">
                        "Durant la gravació pots aturar tots els avisos amb el botó «Aturar àudio»."
                    </p>
                </div>
            </Show>

            <Show when=move || stream.get().is_some()>
                <div class="setup-actions">
                    {[0.5f64, 1.0, 2.0].iter().map(|&value| {
                        let supported = move || {
                            zoom_caps.get().map(|(min, max)| value >= min && value <= max).unwrap_or(false)
                        };
                        view! {
                            <button
                                type="button"
                                class=move || {
                                    if (zoom_value.get() - value).abs() < 1e-9 {
                                        "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-2.5 py-1.5 text-xs font-semibold text-white shadow-sm"
                                    } else {
                                        "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-white/10"
                                    }
                                }
                                disabled=move || !supported()
                                on:click=move |_| {
                                    zoom_value.set(value);
                                    if let Some(s) = stream.get_untracked() {
                                        camera::apply_zoom(&s, value);
                                    }
                                }
                                aria-label=format!("Zoom {}×", value)
                                title=move || if supported() { format!("Zoom {}×", value) } else { "Zoom no disponible en aquest dispositiu".to_string() }
                            >
                                {format!("{}×", value)}
                            </button>
                        }
                    }).collect_view()}
                    <Show when=move || rim_candidate().is_some() && calibrated_rim.get().is_none()>
                        <button
                            type="button"
                            class=move || {
                                if calibration_requested.get() {
                                    "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-2.5 py-1.5 text-xs font-semibold text-white shadow-sm"
                                } else {
                                    "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-white/10"
                                }
                            }
                            disabled=move || calibration_requested.get()
                            on:click=move |_| {
                                if let Some(rim) = rim_candidate() {
                                    pending_rim.set(Some(rim));
                                    calibration_requested.set(true);
                                }
                            }
                            title="Fes un tir a cistella perquè l'app centri l'aro on creua el baló"
                        >
                            {move || if calibration_requested.get() { "Tira a cistella…" } else { "Calibrar amb un tir" }}
                        </button>
                    </Show>
                    <Show when=move || calibrated_rim.get().is_some()>
                        <button type="button" disabled class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-2.5 py-1.5 text-xs font-semibold text-white opacity-80 shadow-sm">
                            "Aro calibrat"
                        </button>
                    </Show>
                    <button
                        type="button"
                        class="inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-3.5 py-2 text-sm font-semibold text-white shadow-sm hover:bg-brand-600 disabled:pointer-events-none disabled:opacity-60"
                        disabled=move || !can_start()
                        on:click=move |_| handle_ready()
                    >
                        <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="h-4 w-4" aria-hidden="true">
                            <polygon points="6 3 20 12 6 21 6 3" />
                        </svg>
                        "Començar"
                    </button>
                    <button
                        type="button"
                        class=move || {
                            if manual_mode.get() {
                                "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-2.5 py-1.5 text-xs font-semibold text-white shadow-sm"
                            } else {
                                "inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                            }
                        }
                        on:click=move |_| {
                            let next = !manual_mode.get_untracked();
                            manual_mode.set(next);
                            manual_center.set(None);
                            if next {
                                manual_rim.set(None);
                                calibrated_rim.set(None);
                                calibration_requested.set(false);
                                pending_rim.set(None);
                            }
                        }
                    >
                        {move || if manual_mode.get() { "Cancel·la ajust" } else { "Ajustar aro" }}
                    </button>
                    <Show when=move || !can_start()>
                        <button
                            type="button"
                            class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-white/10"
                            on:click=move |_| handle_ready()
                        >
                            "Continuar igual"
                        </button>
                    </Show>
                </div>
            </Show>
        </section>
    }
}
