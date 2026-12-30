mod court;
mod court3d;
mod data;
mod dom;
mod map;
mod modals;
mod plays;
mod processing;
mod results;
mod state;
mod stats;
mod streaks;
mod ui;
mod upload;

pub(crate) use court::*;
pub(crate) use court3d::*;
pub(crate) use data::*;
pub(crate) use dom::*;
pub(crate) use map::*;
pub(crate) use modals::*;
pub(crate) use plays::*;
pub(crate) use processing::*;
pub(crate) use results::*;
pub(crate) use state::*;
pub(crate) use stats::*;
pub(crate) use streaks::*;
pub(crate) use ui::*;
pub(crate) use upload::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::*;

use crate::logic::analytics::*;

#[component]
pub fn MatchApp() -> impl IntoView {
    let theme = RwSignal::new(
        doc()
            .document_element()
            .and_then(|el| el.get_attribute("data-theme"))
            .map(|t| if t == "dark" { "dark".to_string() } else { "light".to_string() })
            .unwrap_or_else(|| "light".to_string()),
    );
    let today = js_sys::Date::new_0().to_iso_string().as_string().unwrap_or_default();
    let date_str: String = today.chars().take(10).collect();
    let calib_canvas_ref = NodeRef::<html::Canvas>::new();
    let file_input_ref = NodeRef::<html::Input>::new();
    let review_video_ref = NodeRef::<html::Video>::new();
    let clip_video_ref = NodeRef::<html::Video>::new();

    let s = AppState {
        theme,
        job: RwSignal::new(None),
        status: RwSignal::new(None),
        dataset: RwSignal::new(None),
        tab: RwSignal::new("partido".to_string()),
        error: RwSignal::new(None),
        version: RwSignal::new(0),
        review_open: RwSignal::new(false),
        review_shot_id: RwSignal::new(None),
        video_open: RwSignal::new(false),
        export_item: RwSignal::new(None),
        file: RwSignal::new(None),
        video_url: RwSignal::new(None),
        meta: RwSignal::new(None),
        frame: RwSignal::new(None),
        points: RwSignal::new(Vec::new()),
        upload_error: RwSignal::new(None),
        busy: RwSignal::new(false),
        sample_busy: RwSignal::new(false),
        competition: RwSignal::new(String::new()),
        date: RwSignal::new(date_str),
        venue: RwSignal::new(String::new()),
        home_name: RwSignal::new("Local".to_string()),
        home_short: RwSignal::new("LOC".to_string()),
        away_name: RwSignal::new("Visitante".to_string()),
        away_short: RwSignal::new("VIS".to_string()),
        quarter_seconds: RwSignal::new(String::new()),
        attacking: RwSignal::new("home".to_string()),
        switch_half: RwSignal::new(false),
        roster_home: RwSignal::new(String::new()),
        roster_away: RwSignal::new(String::new()),
        detector: RwSignal::new("auto".to_string()),
        camera_mode: RwSignal::new("fixed".to_string()),
        ref_time: RwSignal::new(0.0),
        stride: RwSignal::new(3),
        max_scan_width: RwSignal::new(1280),
        cursor: RwSignal::new(-1),
        playing: RwSignal::new(false),
        speed: RwSignal::new(2.0),
        focus: RwSignal::new("all".to_string()),
        review_shots: RwSignal::new(Vec::new()),
        review_selected: RwSignal::new(String::new()),
        review_dirty: RwSignal::new(false),
        clips: RwSignal::new(Vec::new()),
        clips_busy: RwSignal::new(false),
        clips_error: RwSignal::new(None),
        elapsed_s: RwSignal::new(0),
        anim: RwSignal::new(None),
        pause_after: RwSignal::new(-1),
        map_focus: RwSignal::new("all".to_string()),
        map_quarter: RwSignal::new(0),
        map_player: RwSignal::new("all".to_string()),
        map_outcome: RwSignal::new("all".to_string()),
        map_show_zones: RwSignal::new(true),
        map_show_labels: RwSignal::new(true),
        map_show_dots: RwSignal::new(true),
        map_selected: RwSignal::new(None),
        stats_box_team: RwSignal::new("home".to_string()),
        stats_sort_key: RwSignal::new("points".to_string()),
        stats_sort_dir: RwSignal::new(-1),
        plays_team: RwSignal::new("all".to_string()),
        plays_quarter: RwSignal::new(0),
        plays_action: RwSignal::new("all".to_string()),
        plays_outcome: RwSignal::new("all".to_string()),
        plays_player: RwSignal::new("all".to_string()),
        plays_zone: RwSignal::new("all".to_string()),
        plays_play_type: RwSignal::new("all".to_string()),
        plays_expanded: RwSignal::new(Vec::new()),
        plays_format: RwSignal::new("pdf".to_string()),
        plays_clip: RwSignal::new(None),
        plays_zip_busy: RwSignal::new(false),
        plays_zip_error: RwSignal::new(None),
        clip_busy: RwSignal::new(false),
        clip_error: RwSignal::new(None),
        clip_ended: RwSignal::new(false),
        export_copied: RwSignal::new(false),
        export_dl_error: RwSignal::new(false),
        momentum_hover: RwSignal::new(-1),
        review_video_ref,
        clip_video_ref,
    };

    Effect::new(move |_| {
        let t = s.theme.get();
        if let Some(el) = doc().document_element() {
            let _ = el.set_attribute("data-theme", &t);
        }
    });

    // Deep link from the home library: /match?job=<id> reopens an existing
    // analysis instead of waiting for a fresh upload in this page.
    if let Ok(search) = win().location().search() {
        for pair in search.trim_start_matches('?').split('&') {
            if let Some(id) = pair.strip_prefix("job=") {
                if !id.is_empty() {
                    let id = id.to_string();
                    s.job.set(Some(JobInfo {
                        id: id.clone(),
                        video_url: format!("/api/match/jobs/{id}/video"),
                        file_name: id,
                    }));
                }
            }
        }
    }

    let poll_slot: Rc<RefCell<Option<Timer>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let job = s.job.get();
        *poll_slot.borrow_mut() = None;
        let Some(job) = job else {
            return;
        };
        let stopped = Rc::new(Cell::new(false));
        let busy = Rc::new(Cell::new(false));
        let last_partial: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let tick = move || {
            if stopped.get() || busy.get() {
                return;
            }
            busy.set(true);
            let job_id = job.id.clone();
            let stopped2 = stopped.clone();
            let busy2 = busy.clone();
            let last_partial2 = last_partial.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let res = fetch_json(&format!("/api/match/jobs/{}", job_id)).await;
                match res {
                    Ok(v) => {
                        let st = parse_job_status(&v);
                        s.status.set(Some(st.clone()));
                        if st.status == "done" {
                            if let Ok(mv) = fetch_json(&format!("/api/match/jobs/{}/match.json", job_id)).await {
                                if let Some(ds) = parse_dataset(&mv) {
                                    s.dataset.set(Some(ds));
                                    s.error.set(None);
                                    refresh_review_if_clean(s);
                                }
                            }
                            stopped2.set(true);
                        } else if st.status == "error" {
                            let msg = st
                                .error
                                .clone()
                                .or_else(|| if st.detail.is_empty() { None } else { Some(st.detail.clone()) })
                                .unwrap_or_else(|| "El análisis falló".to_string());
                            s.error.set(Some(msg));
                            stopped2.set(true);
                        } else if st.status == "processing" && st.partial != Some(false) && st.shots > 0 {
                            if let Ok(mv) = fetch_json(&format!("/api/match/jobs/{}/match.json", job_id)).await {
                                if let Some(ds) = parse_dataset(&mv) {
                                    let prog = ds.meta.get("progress").and_then(|p| p.as_f64()).unwrap_or(0.0);
                                    let key = format!("{}:{}", ds.events.len(), prog);
                                    if !ds.events.is_empty() && key != *last_partial2.borrow() {
                                        *last_partial2.borrow_mut() = key;
                                        s.dataset.set(Some(ds));
                                        refresh_review_if_clean(s);
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        s.error.set(Some(e));
                    }
                }
                busy2.set(false);
            });
        };
        let tick_rc = Rc::new(tick);
        let t1 = tick_rc.clone();
        let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(
            Closure::once_into_js(move || t1()).unchecked_ref(),
            250,
        );
        let t2 = tick_rc.clone();
        let handle = Timer::spawn(800, move || t2());
        *poll_slot.borrow_mut() = Some(handle);
    });

    let elapsed_slot: Rc<RefCell<Option<Timer>>> = Rc::new(RefCell::new(None));
    Effect::new(move |_| {
        let job = s.job.get();
        *elapsed_slot.borrow_mut() = None;
        s.elapsed_s.set(0);
        if job.is_none() {
            return;
        }
        let handle = Timer::spawn(1000, move || {
            let done = s
                .status
                .get_untracked()
                .map(|st| st.status == "done" || st.status == "error")
                .unwrap_or(false);
            if done {
                return;
            }
            s.elapsed_s.update(|v| *v += 1);
        });
        *elapsed_slot.borrow_mut() = Some(handle);
    });

    let play_handle = Timer::spawn(50, move || play_tick(s));
    std::mem::forget(play_handle);

    Effect::new(move |_| {
        let frame = s.frame.get();
        let points = s.points.get();
        let _meta = s.meta.get();
        if let Some(canvas) = calib_canvas_ref.get() {
            draw_calib(&canvas, frame.as_ref(), &points);
        } else if frame.is_some() {
            after_ms(60, move || {
                if let Some(canvas) = calib_canvas_ref.get_untracked() {
                    let f = s.frame.get_untracked();
                    let p = s.points.get_untracked();
                    draw_calib(&canvas, f.as_ref(), &p);
                }
            });
        }
    });

    let resize_cb = Closure::<dyn FnMut()>::new(move || {
        if let Some(canvas) = calib_canvas_ref.get_untracked() {
            let f = s.frame.get_untracked();
            let p = s.points.get_untracked();
            draw_calib(&canvas, f.as_ref(), &p);
        }
    });
    let _ = win().add_event_listener_with_callback("resize", resize_cb.as_ref().unchecked_ref());
    resize_cb.forget();

    Effect::new(move |_| {
        if !s.review_open.get() {
            return;
        }
        let id = s.review_selected.get();
        if id.is_empty() {
            return;
        }
        let Some(v) = review_video_ref.get() else {
            return;
        };
        let shots = s.review_shots.get_untracked();
        let Some(sh) = shots.iter().find(|x| x.id == id) else {
            return;
        };
        v.pause();
        let _ = v.set_current_time((sh.t - 0.6).max(0.0));
    });

    Effect::new(move |_| {
        let Some(id) = s.plays_clip.get() else {
            return;
        };
        let Some(v) = clip_video_ref.get() else {
            return;
        };
        let Some(ds) = s.dataset.get_untracked() else {
            return;
        };
        let Some(ev) = ds.events.iter().find(|e| e.id == id) else {
            return;
        };
        let start = (ev.t - 2.5).max(0.0);
        s.clip_ended.set(false);
        let _ = v.set_current_time(start);
        let _ = v.play();
    });

    view! {
        <div>
            {move || {
                if s.job.get().is_none() {
                    upload_view(s, calib_canvas_ref, file_input_ref)
                } else if s.dataset.get().is_none() {
                    processing_view(s)
                } else {
                    results_view(s)
                }
            }}
            {move || if s.review_open.get() { review_modal(s, review_video_ref) } else { empty_view() }}
            {move || if s.video_open.get() { video_modal(s) } else { empty_view() }}
            {move || match s.export_item.get() {
                Some(item) => export_modal(s, item),
                None => empty_view(),
            }}
        </div>
    }
}
