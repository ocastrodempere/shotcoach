use std::cell::{Cell, RefCell};
use std::rc::Rc;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{
    Blob, BlobEvent, BlobPropertyBag, HtmlCanvasElement, MediaRecorder, MediaRecorderOptions,
    MediaStream, RecordingState,
};

use super::audio_engine;
use super::canvas::{context_2d, draw_video_region, ensure_size, Ctx2d};
use super::dom::{self, IntervalHandle, RafHandle};
use super::FinishedRecording;

use crate::logic::analysis::{crop_around_rim, rim_from_crop_hoop, AnalysisCrop, LiveShotAnalysis};
use crate::logic::audio::{
    report_text, should_report, AudioAlertSettings,
};
use crate::logic::ball::{BallColor, BallDetectorOptions};
use crate::logic::detection::{
    DetectedShot, LiveShotTrackerOptions, ShotAnalysisOptions, TrackPoint,
};
use crate::logic::guidance::{detect_hoop, RimEllipse};
use crate::logic::modes::{
    evaluate_goal, zones_and_points_for_events, GoalContext, SessionModeConfig, SessionModeType,
};
use crate::logic::session::{
    format_duration, pick_recording_mime_type, remove_last_shot, tally_shots, DetectionStats,
    SessionTally, ShotEvent, ShotOutcome, ShotPlayer,
};
use crate::logic::trail::{draw_shot_trails, ShotTrailStore};

struct RecorderKeep {
    recorder: MediaRecorder,
    _data: Closure<dyn FnMut(BlobEvent)>,
    _error: Closure<dyn FnMut(web_sys::Event)>,
    _stop: Closure<dyn FnMut(web_sys::Event)>,
}

impl Drop for RecorderKeep {
    fn drop(&mut self) {
        if self.recorder.state() != RecordingState::Inactive {
            let _ = self.recorder.stop();
        }
    }
}

#[component]
pub fn RecordingSession(
    stream: RwSignal<Option<MediaStream>>,
    calibration: RwSignal<Option<RimEllipse>>,
    on_finish: Callback<FinishedRecording>,
    audio_settings: RwSignal<AudioAlertSettings>,
    mode: RwSignal<SessionModeConfig>,
    on_rim_recalibrated: Callback<RimEllipse>,
    ball_color: RwSignal<Option<BallColor>>,
) -> impl IntoView {
    let video_ref = NodeRef::<html::Video>::new();
    let trail_canvas_ref = NodeRef::<html::Canvas>::new();

    let events = RwSignal::new(Vec::<ShotEvent>::new());
    let elapsed_ms = RwSignal::new(0.0f64);
    let confirming_stop = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let notice = RwSignal::new(None::<(u32, ShotOutcome)>);
    let audio_stopped = RwSignal::new(false);
    let ball_seen = RwSignal::new(false);
    let occluded = RwSignal::new(false);
    let current_player = RwSignal::new(ShotPlayer::A);

    let events_ref: Rc<RefCell<Vec<ShotEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let started_at_ms: Rc<Cell<f64>> = Rc::new(Cell::new(dom::now_ms()));
    let started_at_iso: Rc<RefCell<String>> = Rc::new(RefCell::new(dom::iso_now()));
    let calibration_ref: Rc<Cell<Option<RimEllipse>>> = Rc::new(Cell::new(calibration.get_untracked()));
    let mode_ref: Rc<RefCell<SessionModeConfig>> = Rc::new(RefCell::new(mode.get_untracked()));
    let audio_settings_ref: Rc<RefCell<AudioAlertSettings>> =
        Rc::new(RefCell::new(audio_settings.get_untracked()));
    let audio_stopped_ref: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let current_player_ref: Rc<Cell<ShotPlayer>> = Rc::new(Cell::new(ShotPlayer::A));
    let finished_ref: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let recorder_ref: Rc<RefCell<Option<MediaRecorder>>> = Rc::new(RefCell::new(None));
    let chunks_ref: Rc<RefCell<Vec<Blob>>> = Rc::new(RefCell::new(Vec::new()));
    let trail_store: Rc<RefCell<ShotTrailStore>> = Rc::new(RefCell::new(ShotTrailStore::default()));
    let stats_ref: Rc<RefCell<Option<DetectionStats>>> = Rc::new(RefCell::new(None));
    let last_ball_seen_ref: Rc<Cell<f64>> = Rc::new(Cell::new(f64::NEG_INFINITY));
    let last_report_ref: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let notice_seq: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let notice_timer: Rc<RefCell<Option<i32>>> = Rc::new(RefCell::new(None));
    let frame_aspect_ref: Rc<Cell<f64>> = Rc::new(Cell::new(16.0 / 9.0));

    Effect::new({
        let r = calibration_ref.clone();
        move |_| {
            r.set(calibration.get());
        }
    });
    Effect::new({
        let r = mode_ref.clone();
        move |_| {
            *r.borrow_mut() = mode.get();
        }
    });
    Effect::new({
        let r = audio_settings_ref.clone();
        move |_| {
            *r.borrow_mut() = audio_settings.get();
        }
    });

    let finish_recording: Rc<dyn Fn()> = {
        let recorder_ref = recorder_ref.clone();
        let finished_ref = finished_ref.clone();
        Rc::new(move || {
            if finished_ref.get() {
                return;
            }
            finished_ref.set(true);
            if let Some(rec) = recorder_ref.borrow().as_ref() {
                if rec.state() == RecordingState::Recording {
                    let _ = rec.stop();
                }
            }
        })
    };

    let mark_shot: Rc<dyn Fn(ShotOutcome, Option<(f64, f64)>, Option<ShotPlayer>)> = {
        let events_ref = events_ref.clone();
        let started_at_ms = started_at_ms.clone();
        Rc::new(move |outcome, release, player| {
            let id = super::uuid();
            let elapsed = dom::now_ms() - started_at_ms.get();
            let mut event = ShotEvent::new(id, outcome, elapsed);
            if let Some((x, y)) = release {
                event.release_x = Some(x);
                event.release_y = Some(y);
            }
            event.player = player;
            let mut list = events_ref.borrow_mut();
            list.push(event);
            events.set(list.clone());
        })
    };

    let announce_shot: Rc<dyn Fn(ShotOutcome)> = {
        let audio_stopped_ref = audio_stopped_ref.clone();
        let audio_settings_ref = audio_settings_ref.clone();
        let events_ref = events_ref.clone();
        let last_report_ref = last_report_ref.clone();
        Rc::new(move |outcome| {
            if audio_stopped_ref.get() {
                return;
            }
            let settings = *audio_settings_ref.borrow();
            if settings.per_shot_sound {
                audio_engine::play_preset(if outcome == ShotOutcome::Made {
                    settings.made_sound
                } else {
                    settings.miss_sound
                });
            }
            let total = events_ref.borrow().len();
            if settings.spoken_report && should_report(total, settings.report_every) {
                if last_report_ref.get() != total {
                    last_report_ref.set(total);
                    let makes = tally_shots(&events_ref.borrow()).makes;
                    audio_engine::speak(&report_text(makes, total));
                }
            }
        })
    };

    let check_goal_finish: Rc<dyn Fn()> = {
        let mode_ref = mode_ref.clone();
        let finished_ref = finished_ref.clone();
        let events_ref = events_ref.clone();
        let calibration_ref = calibration_ref.clone();
        let started_at_ms = started_at_ms.clone();
        let frame_aspect_ref = frame_aspect_ref.clone();
        let finish_recording = finish_recording.clone();
        Rc::new(move || {
            let cfg = mode_ref.borrow().clone();
            if cfg.mode_type == SessionModeType::Libre || finished_ref.get() {
                return;
            }
            let events = events_ref.borrow().clone();
            let rim = calibration_ref.get();
            let aspect = frame_aspect_ref.get();
            let (zones_by_id, points_by_id) = zones_and_points_for_events(&events, rim.as_ref(), aspect);
            let result = evaluate_goal(
                &cfg,
                &events,
                &GoalContext {
                    now_ms: dom::now_ms(),
                    started_at_ms: started_at_ms.get(),
                    zones_by_id,
                    points_by_id,
                },
            );
            if result.finished {
                finish_recording();
            }
        })
    };

    let mark_shot_with_audio: Rc<dyn Fn(ShotOutcome, Option<(f64, f64)>)> = {
        let mode_ref = mode_ref.clone();
        let current_player_ref = current_player_ref.clone();
        let mark_shot = mark_shot.clone();
        let announce_shot = announce_shot.clone();
        let check_goal_finish = check_goal_finish.clone();
        Rc::new(move |outcome, release| {
            let player = if mode_ref.borrow().mode_type == SessionModeType::Duelo {
                Some(current_player_ref.get())
            } else {
                None
            };
            mark_shot(outcome, release, player);
            announce_shot(outcome);
            check_goal_finish();
        })
    };

    let handle_detected_shot: Rc<dyn Fn(DetectedShot)> = {
        let trail_store = trail_store.clone();
        let mark_shot_with_audio = mark_shot_with_audio.clone();
        let notice_seq = notice_seq.clone();
        let notice_timer = notice_timer.clone();
        Rc::new(move |shot: DetectedShot| {
            trail_store.borrow_mut().on_shot(&shot);
            mark_shot_with_audio(shot.outcome, Some((shot.release_x, shot.release_y)));
            let seq = notice_seq.get() + 1;
            notice_seq.set(seq);
            notice.set(Some((seq, shot.outcome)));
            if let Some(id) = notice_timer.borrow_mut().take() {
                dom::window().clear_timeout_with_handle(id);
            }
            let timer = notice_timer.clone();
            let id = dom::window()
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    Closure::once_into_js(move || {
                        *timer.borrow_mut() = None;
                        notice.set(None);
                    })
                    .unchecked_ref(),
                    2600,
                )
                .unwrap_or(0);
            *notice_timer.borrow_mut() = Some(id);
        })
    };

    // Attach stream to the preview video.
    Effect::new(move |_| {
        let current = stream.get();
        let Some(video) = video_ref.get() else {
            return;
        };
        if let Some(s) = current {
            video.set_src_object(Some(&s));
            video.set_muted(true);
            dom::set_plays_inline(&video);
            let _ = video.play();
        }
    });

    // MediaRecorder setup.
    let recorder_keep: Rc<RefCell<Option<RecorderKeep>>> = Rc::new(RefCell::new(None));
    {
    let chunks_ref = chunks_ref.clone();
    let started_at_ms = started_at_ms.clone();
    let started_at_iso = started_at_iso.clone();
    let recorder_ref = recorder_ref.clone();
    let events_ref = events_ref.clone();
    let calibration_ref = calibration_ref.clone();
    let mode_ref = mode_ref.clone();
    let stats_ref = stats_ref.clone();
    Effect::new(move |_| {
        let Some(media_stream) = stream.get_untracked() else {
            return;
        };
        let has_recorder = js_sys::Reflect::has(
            &dom::window(),
            &wasm_bindgen::JsValue::from_str("MediaRecorder"),
        )
        .unwrap_or(false);
        if !has_recorder {
            error.set(Some(
                "Aquest navegador no pot gravar vídeo. Prova amb Chrome, Edge o Safari actualitzats."
                    .to_string(),
            ));
            return;
        }
        let mime = pick_recording_mime_type(|m| MediaRecorder::is_type_supported(m));
        let recorder = if mime.is_empty() {
            MediaRecorder::new_with_media_stream(&media_stream)
        } else {
            let options = MediaRecorderOptions::new();
            options.set_mime_type(&mime);
            MediaRecorder::new_with_media_stream_and_media_recorder_options(&media_stream, &options)
        };
        let Ok(recorder) = recorder else {
            error.set(Some(
                "No s'ha pogut iniciar la gravació en aquest navegador.".to_string(),
            ));
            return;
        };
        chunks_ref.borrow_mut().clear();
        started_at_ms.set(dom::now_ms());
        *started_at_iso.borrow_mut() = dom::iso_now();
        *recorder_ref.borrow_mut() = Some(recorder.clone());

        let chunks = chunks_ref.clone();
        let on_data = Closure::<dyn FnMut(BlobEvent)>::new(move |ev: BlobEvent| {
            if let Some(data) = ev.data() {
                if data.size() > 0.0 {
                    chunks.borrow_mut().push(data);
                }
            }
        });
        let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            error.set(Some(
                "La gravació s'ha aturat per un problema del navegador.".to_string(),
            ));
        });
        let chunks_stop = chunks_ref.clone();
        let started_stop = started_at_ms.clone();
        let iso_stop = started_at_iso.clone();
        let events_stop = events_ref.clone();
        let calibration_stop = calibration_ref.clone();
        let mode_stop = mode_ref.clone();
        let stats_stop = stats_ref.clone();
        let mime_fallback = mime.clone();
        let recorder_stop = recorder.clone();
        let on_stop = Closure::<dyn FnMut(web_sys::Event)>::new(move |_ev: web_sys::Event| {
            let parts = js_sys::Array::new();
            for c in chunks_stop.borrow().iter() {
                parts.push(c);
            }
            let options = BlobPropertyBag::new();
            let blob_type = if recorder_stop.mime_type().is_empty() {
                if mime_fallback.is_empty() {
                    "video/webm".to_string()
                } else {
                    mime_fallback.clone()
                }
            } else {
                recorder_stop.mime_type()
            };
            options.set_type(&blob_type);
            let blob = Blob::new_with_blob_sequence_and_options(&parts, &options)
                .unwrap_or_else(|_| Blob::new().unwrap());
            let aspect = video_ref
                .get_untracked()
                .filter(|v| v.video_width() > 0 && v.video_height() > 0)
                .map(|v| v.video_width() as f64 / v.video_height() as f64)
                .unwrap_or(16.0 / 9.0);
            let finished = FinishedRecording {
                blob,
                mime_type: blob_type,
                duration_ms: dom::now_ms() - started_stop.get(),
                started_at: iso_stop.borrow().clone(),
                events: events_stop.borrow().clone(),
                rim: calibration_stop.get(),
                mode: mode_stop.borrow().clone(),
                detection_stats: *stats_stop.borrow(),
                frame_aspect: aspect,
            };
            on_finish.run(finished);
        });
        recorder.set_ondataavailable(Some(on_data.as_ref().unchecked_ref()));
        recorder.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        recorder.set_onstop(Some(on_stop.as_ref().unchecked_ref()));
        let _ = recorder.start_with_time_slice(1000);
        *recorder_keep.borrow_mut() = Some(RecorderKeep {
            recorder,
            _data: on_data,
            _error: on_error,
            _stop: on_stop,
        });

        let timer_slot: Rc<RefCell<Option<IntervalHandle>>> = Rc::new(RefCell::new(None));
        let started_timer = started_at_ms.clone();
        *timer_slot.borrow_mut() = Some(IntervalHandle::spawn(250, move || {
            elapsed_ms.set(dom::now_ms() - started_timer.get());
        }));
        // Keep the timer alive for the lifetime of the effect closure.
        let _ = timer_slot;
    });
    }

    // Live shot analysis loop.
    let analysis_slot: Rc<RefCell<Option<RafHandle>>> = Rc::new(RefCell::new(None));
    {
    let trail_store = trail_store.clone();
    let last_ball_seen_ref = last_ball_seen_ref.clone();
    let stats_ref = stats_ref.clone();
    let handle_detected_shot = handle_detected_shot.clone();
    let frame_aspect_ref = frame_aspect_ref.clone();
    Effect::new(move |_| {
        let Some(media_stream) = stream.get_untracked() else {
            return;
        };
        let _ = media_stream;
        let Some(calib) = calibration.get_untracked() else {
            *analysis_slot.borrow_mut() = None;
            return;
        };
        let Some(video) = video_ref.get() else {
            return;
        };
        let Some(canvas) = dom::document()
            .create_element("canvas")
            .ok()
            .and_then(|e| e.dyn_into::<HtmlCanvasElement>().ok())
        else {
            return;
        };
        let Some(ctx) = context_2d(&canvas) else {
            return;
        };
        let color = ball_color.get_untracked();
        let trail_store = trail_store.clone();
        let last_ball_seen_ref = last_ball_seen_ref.clone();
        let stats_ref = stats_ref.clone();
        let handle_detected_shot = handle_detected_shot.clone();
        let frame_aspect_ref = frame_aspect_ref.clone();

        let mut current_rim = calib;
        let mut crop: AnalysisCrop = crop_around_rim(&current_rim, 0.75);
        let seen_this_frame = Rc::new(Cell::new(false));
        let make_analysis = {
            let trail_store = trail_store.clone();
            let last_ball_seen_ref = last_ball_seen_ref.clone();
            let seen_this_frame = seen_this_frame.clone();
            let video = video.clone();
            move |rim: RimEllipse, crop: AnalysisCrop| {
                let ts = trail_store.clone();
                let seen_ref = last_ball_seen_ref.clone();
                let seen_flag = seen_this_frame.clone();
                let on_track: crate::logic::detection::TrackUpdateCallback =
                    Box::new(move |track_id, points: &[TrackPoint], t_ms: f64| {
                        ts.borrow_mut().ingest(track_id, points, t_ms);
                        if let (Some(first), Some(last)) = (points.first(), points.last()) {
                            if points.len() >= 4
                                && t_ms - last.t <= 700.0
                                && ((last.x - first.x).powi(2) + (last.y - first.y).powi(2)).sqrt()
                                    > 0.02
                            {
                                seen_ref.set(t_ms);
                                seen_flag.set(true);
                            }
                        }
                    });
                let aspect = if video.video_width() > 0 && video.video_height() > 0 {
                    Some(video.video_width() as f64 / video.video_height() as f64)
                } else {
                    None
                };
                LiveShotAnalysis::new(
                    rim,
                    BallDetectorOptions {
                        ball_color: color,
                        ..Default::default()
                    },
                    LiveShotTrackerOptions {
                        gap_ms: 700.0,
                        max_tracks: 12,
                        stitch: true,
                        on_track_update: Some(on_track),
                        analysis: ShotAnalysisOptions {
                            frame_aspect: aspect,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    Some(crop),
                )
            }
        };
        let mut analysis = make_analysis(current_rim, crop);
        let mut last_sample_ms = f64::NEG_INFINITY;
        let mut was_occluded = false;
        let mut processed_frames: u32 = 0;
        let mut occluded_frames: u32 = 0;
        let mut ball_seen_frames: u32 = 0;

        let handle = RafHandle::spawn(move |now: f64| {
            if now - last_sample_ms < 33.0 {
                return;
            }
            if video.ready_state() < 2 || video.video_width() == 0 || video.video_height() == 0 {
                return;
            }
            last_sample_ms = now;
            let vw = video.video_width() as f64;
            let vh = video.video_height() as f64;
            frame_aspect_ref.set(vw / vh);
            let width = 512u32;
            let src_x = crop.x0 * vw;
            let src_w = crop.width * vw;
            let height = ((width as f64 * vh) / src_w).round().max(1.0) as u32;
            let Some(frame) = draw_video_region(&video, &canvas, &ctx, src_x, src_w, width, height)
            else {
                return;
            };
            seen_this_frame.set(false);
            let shot = analysis.push_frame(&frame, now);
            if let Some(shot) = shot {
                handle_detected_shot(shot);
            }
            processed_frames += 1;
            let frame_occluded = analysis.last_frame_occluded();
            if frame_occluded {
                occluded_frames += 1;
            }
            if seen_this_frame.get() {
                ball_seen_frames += 1;
            }
            if processed_frames % 30 == 0 {
                *stats_ref.borrow_mut() = Some(DetectionStats {
                    processed_frames,
                    occluded_frames,
                    ball_seen_frames,
                });
            }
            if frame_occluded != was_occluded {
                was_occluded = frame_occluded;
                occluded.set(frame_occluded);
                if !frame_occluded {
                    if let Some(found) = detect_hoop(&frame) {
                        if let Some(new_rim) = rim_from_crop_hoop(&found, &crop) {
                            let dist = ((new_rim.cx - current_rim.cx).powi(2)
                                + (new_rim.cy - current_rim.cy).powi(2))
                            .sqrt();
                            if dist > 0.02 && dist < 0.15 {
                                current_rim = new_rim;
                                crop = crop_around_rim(&current_rim, 0.75);
                                analysis = make_analysis(current_rim, crop);
                                on_rim_recalibrated.run(new_rim);
                            }
                        }
                    }
                }
            }
        });
        *analysis_slot.borrow_mut() = Some(handle);
    });
    }

    // Trail overlay draw loop.
    let trail_slot: Rc<RefCell<Option<RafHandle>>> = Rc::new(RefCell::new(None));
    {
    let trail_store = trail_store.clone();
    let last_ball_seen_ref = last_ball_seen_ref.clone();
    Effect::new(move |_| {
        let trail_store = trail_store.clone();
        let last_ball_seen_ref = last_ball_seen_ref.clone();
        let handle = RafHandle::spawn(move |now: f64| {
            let Some(canvas) = trail_canvas_ref.get_untracked() else {
                return;
            };
            let Some(video) = video_ref.get_untracked() else {
                return;
            };
            let dpr = dom::window().device_pixel_ratio().min(2.0).max(1.0);
            let width = ((canvas.client_width() as f64 * dpr).round().max(1.0)) as u32;
            let height = ((canvas.client_height() as f64 * dpr).round().max(1.0)) as u32;
            ensure_size(&canvas, width, height);
            let Some(ctx) = context_2d(&canvas) else {
                return;
            };
            let seen_now = now - last_ball_seen_ref.get() < 700.0;
            if seen_now != ball_seen.get_untracked() {
                ball_seen.set(seen_now);
            }
            ctx.clear_rect(0.0, 0.0, width as f64, height as f64);
            if video.video_width() == 0 || video.video_height() == 0 {
                return;
            }
            let items = trail_store.borrow_mut().draw_items(now);
            let mut wrapper = Ctx2d(ctx);
            draw_shot_trails(
                &mut wrapper,
                &items,
                video.video_width() as f64,
                video.video_height() as f64,
                width as f64,
                height as f64,
            );
        });
        *trail_slot.borrow_mut() = Some(handle);
    });
    }

    // Time mode auto-finish.
    {
    let finish_recording = finish_recording.clone();
    Effect::new(move |_| {
        let elapsed = elapsed_ms.get();
        let cfg = mode.get();
        if cfg.mode_type == SessionModeType::Tiempo {
            if let Some(duration) = cfg.duration_ms {
                if elapsed >= duration {
                    finish_recording();
                }
            }
        }
    });
    }

    let undo_last_shot: Rc<dyn Fn()> = {
        let events_ref = events_ref.clone();
        let last_report_ref = last_report_ref.clone();
        Rc::new(move || {
            let next = remove_last_shot(&events_ref.borrow());
            *events_ref.borrow_mut() = next.clone();
            events.set(next);
            if events_ref.borrow().len() < last_report_ref.get() {
                last_report_ref.set(events_ref.borrow().len());
            }
        })
    };

    let stop_audio: Rc<dyn Fn()> = {
        let audio_stopped_ref = audio_stopped_ref.clone();
        Rc::new(move || {
            audio_stopped_ref.set(true);
            audio_stopped.set(true);
            audio_engine::stop_speaking();
        })
    };
    let reactivate_audio: Rc<dyn Fn()> = {
        let audio_stopped_ref = audio_stopped_ref.clone();
        Rc::new(move || {
            audio_stopped_ref.set(false);
            audio_stopped.set(false);
            audio_engine::unlock();
        })
    };

    let goal_progress: Rc<dyn Fn() -> Option<String>> = {
        let frame_aspect_ref = frame_aspect_ref.clone();
        let started_at_ms = started_at_ms.clone();
        Rc::new(move || {
            let cfg = mode.get();
            if cfg.mode_type == SessionModeType::Libre {
                return None;
            }
            let evs = events.get();
            let rim = calibration.get();
            let aspect = frame_aspect_ref.get();
            let (zones_by_id, points_by_id) =
                zones_and_points_for_events(&evs, rim.as_ref(), aspect);
            let started = started_at_ms.get();
            Some(
                evaluate_goal(
                    &cfg,
                    &evs,
                    &GoalContext {
                        now_ms: started + elapsed_ms.get(),
                        started_at_ms: started,
                        zones_by_id,
                        points_by_id,
                    },
                )
                .progress
                .text,
            )
        })
    };

    let tally: Rc<dyn Fn() -> SessionTally> = Rc::new(move || tally_shots(&events.get()));

    let stop_audio_h = {
        let f = stop_audio.clone();
        dom::Handle::new_fn0(move || f())
    };
    let reactivate_audio_h = {
        let f = reactivate_audio.clone();
        dom::Handle::new_fn0(move || f())
    };
    let goal_progress_h1 = {
        let f = goal_progress.clone();
        dom::Handle::new_fn0r(move || f())
    };
    let goal_progress_h2 = {
        let f = goal_progress.clone();
        dom::Handle::new_fn0r(move || f())
    };
    let tally_h1 = {
        let f = tally.clone();
        dom::Handle::new_fn0r(move || f())
    };
    let tally_h2 = {
        let f = tally.clone();
        dom::Handle::new_fn0r(move || f())
    };
    let tally_h3 = {
        let f = tally.clone();
        dom::Handle::new_fn0r(move || f())
    };
    let mark_made_h = {
        let f = mark_shot_with_audio.clone();
        dom::Handle::new_fn2(move |o: ShotOutcome, r: Option<(f64, f64)>| f(o, r))
    };
    let mark_miss_h = {
        let f = mark_shot_with_audio.clone();
        dom::Handle::new_fn2(move |o: ShotOutcome, r: Option<(f64, f64)>| f(o, r))
    };
    let mark_made = move || mark_made_h.call2(ShotOutcome::Made, None::<(f64, f64)>);
    let mark_miss = move || mark_miss_h.call2(ShotOutcome::Miss, None::<(f64, f64)>);
    let undo_h = {
        let f = undo_last_shot.clone();
        dom::Handle::new_fn0(move || f())
    };
    let finish_h = {
        let f = finish_recording.clone();
        dom::Handle::new_fn0(move || f())
    };
    let player_ref_h = dom::Handle::new_rc(current_player_ref.clone());
    let player_get = move || {
        player_ref_h
            .with_rc::<Cell<ShotPlayer>, _>(|c| c.get())
            .unwrap_or(ShotPlayer::A)
    };
    let player_set = move |p: ShotPlayer| {
        player_ref_h.with_rc::<Cell<ShotPlayer>, _>(|c| c.set(p));
    };
    let hud_aria = move || {
        let t = tally_h1.call_r::<SessionTally>();
        format!("Tirs {}, encistellats {}", t.shots, t.makes)
    };
    let hud_score = move || {
        let t = tally_h2.call_r::<SessionTally>();
        format!("{} / {}", t.shots, t.makes)
    };
    let hud_pct = move || format!("{}%", tally_h3.call_r::<SessionTally>().percentage);
    let goal_has = move || goal_progress_h1.call_r::<Option<String>>().is_some();
    let goal_text = move || goal_progress_h2.call_r::<Option<String>>().unwrap_or_default();

    view! {
        <section aria-labelledby="recording-title" class="recording-screen animate-fade-in-up mx-auto flex w-full max-w-page flex-col gap-4">
            <header class="flex items-center justify-between gap-3">
                <div class="min-w-0">
                    <h2 id="recording-title" class="truncate text-xl font-bold text-ink">"Gravant la sessió de tir"</h2>
                    <p class="text-sm text-ink-muted">
                        {move || if calibration.get().is_some() {
                            "Pas 3 · Detecció automàtica activa: els tirs es compten sols i pots corregir-los manualment."
                        } else {
                            "Pas 3 · Marca cada tir tot just després de llançar-lo."
                        }}
                    </p>
                </div>
                <Show when=move || {
                    let s = audio_settings.get();
                    s.per_shot_sound || s.spoken_report
                }>
                    <Show
                        when=move || audio_stopped.get()
                        fallback=move || view! {
                            <button
                                type="button"
                                class="inline-flex min-h-8 shrink-0 cursor-pointer items-center justify-center gap-2 rounded-control px-2.5 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-100"
                                on:click=move |_| stop_audio_h.call()
                                aria-label="Aturar els avisos d'àudio"
                            >
                                "Aturar àudio"
                            </button>
                        }
                    >
                        <button
                            type="button"
                            class="inline-flex min-h-8 shrink-0 cursor-pointer items-center justify-center gap-2 rounded-control px-2.5 py-1.5 text-xs font-semibold text-slate-700 hover:bg-slate-100"
                            on:click=move |_| reactivate_audio_h.call()
                        >
                            "Àudio aturat"
                        </button>
                    </Show>
                </Show>
            </header>

            <div class="video-frame video-frame--recording">
                <video node_ref=video_ref class="camera-preview" autoplay muted aria-label="Gravació de la sessió"></video>
                <canvas node_ref=trail_canvas_ref class="shot-trail-canvas" aria-hidden="true"></canvas>
                <div class="hud" aria-label=move || hud_aria()>
                    <span class="hud__timer">
                        <span class="hud__rec-dot" aria-hidden="true"></span>
                        {move || format!("REC {}", format_duration(elapsed_ms.get()))}
                    </span>
                    <strong class="hud__score">{move || hud_score()}</strong>
                    <span class="hud__labels">"Tirs · Encistellats"</span>
                    <span class="hud__percentage">{move || hud_pct()}</span>
                    <Show when=move || goal_has()>
                        <span class="hud__goal">{move || goal_text()}</span>
                    </Show>
                    <Show when=move || calibration.get().is_some()>
                        <span
                            class="hud__detector"
                            data-seen=move || if ball_seen.get() { "true" } else { "false" }
                            data-occluded=move || if occluded.get() { "true" } else { "false" }
                        >
                            {move || if occluded.get() {
                                "○ vista tapada"
                            } else if ball_seen.get() {
                                "● pilota vista"
                            } else {
                                "○ sense pilota"
                            }}
                        </span>
                    </Show>
                </div>
                <Show when=move || notice.get().is_some()>
                    <div
                        role="status"
                        aria-live="polite"
                        class=move || {
                            let outcome = notice.get().map(|n| n.1).unwrap_or(ShotOutcome::Miss);
                            format!("shot-notice shot-notice--{}", if outcome == ShotOutcome::Made { "made" } else { "miss" })
                        }
                    >
                        {move || match notice.get().map(|n| n.1) {
                            Some(ShotOutcome::Made) => "Tir detectat: encistellat!",
                            _ => "Tir detectat: fallat!",
                        }}
                    </div>
                </Show>
            </div>

            <Show when=move || error.get().is_some()>
                <div role="alert" class="flex items-start gap-2 rounded-control border border-danger-ink/30 bg-danger-surface px-3.5 py-3 text-sm leading-relaxed text-danger-ink">
                    <span>{move || error.get().unwrap_or_default()}</span>
                </div>
            </Show>

            <Show
                when=move || confirming_stop.get()
                fallback=move || view! {
                    <div class="recording-controls grid grid-cols-2 gap-3">
                        <Show when=move || mode.get().mode_type == SessionModeType::Duelo>
                            <div class="recording-duel-row col-span-2 flex items-center justify-between gap-3">
                                <span class="text-sm font-semibold text-ink">
                                    {move || {
                                        let evs = events.get();
                                        let a = tally_shots(&evs.iter().filter(|e| e.player == Some(ShotPlayer::A)).cloned().collect::<Vec<_>>()).makes;
                                        let b = tally_shots(&evs.iter().filter(|e| e.player == Some(ShotPlayer::B)).cloned().collect::<Vec<_>>()).makes;
                                        format!("Torn: {} · A {} — B {}", if current_player.get() == ShotPlayer::A { "A" } else { "B" }, a, b)
                                    }}
                                </span>
                                <button
                                    type="button"
                                    class="inline-flex min-h-8 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-2.5 py-1.5 text-xs font-semibold text-brand-text shadow-sm"
                                    on:click=move |_| {
                                        let current = player_get();
                                        let next = if current == ShotPlayer::A { ShotPlayer::B } else { ShotPlayer::A };
                                        player_set(next);
                                        current_player.set(next);
                                    }
                                >
                                    "Canvia torn"
                                </button>
                            </div>
                        </Show>
                        <button
                            type="button"
                            class="inline-flex min-h-16 cursor-pointer items-center justify-center gap-2 rounded-control border border-emerald-300 bg-emerald-50 px-3.5 py-2 text-base font-semibold text-emerald-700 hover:bg-emerald-100"
                            on:click=move |_| mark_made()
                        >
                            "Encistellat"
                        </button>
                        <button
                            type="button"
                            class="inline-flex min-h-16 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-3.5 py-2 text-base font-semibold text-brand-text shadow-sm"
                            on:click=move |_| mark_miss()
                        >
                            "Fallat"
                        </button>
                        <button
                            type="button"
                            class="inline-flex min-h-16 cursor-pointer items-center justify-center gap-2 rounded-control px-3.5 py-2 text-base font-semibold text-slate-700 hover:bg-slate-100 disabled:pointer-events-none disabled:opacity-60"
                            disabled=move || events.get().is_empty()
                            on:click=move |_| undo_h.call()
                        >
                            "Desfer l'últim"
                        </button>
                        <button
                            type="button"
                            class="inline-flex min-h-16 cursor-pointer items-center justify-center gap-2 rounded-control bg-rose-600 px-3.5 py-2 text-base font-semibold text-white shadow-sm hover:bg-rose-700"
                            on:click=move |_| confirming_stop.set(true)
                        >
                            "Acabar"
                        </button>
                    </div>
                }
            >
                <div class="rounded-card border border-danger-ink/30 bg-danger-surface p-5 text-center" role="group" aria-label="Confirmar la fi de la sessió">
                    <p class="text-base font-bold text-danger-ink">"Vols acabar la sessió i veure el resum?"</p>
                    <div class="mt-4 flex flex-wrap justify-center gap-3">
                        <button
                            type="button"
                            class="inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control bg-rose-600 px-3.5 py-2 text-sm font-semibold text-white shadow-sm hover:bg-rose-700"
                            on:click=move |_| finish_h.call()
                        >
                            "Sí, acaba"
                        </button>
                        <button
                            type="button"
                            class="inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control border border-brand-text/25 bg-brand-surface px-3.5 py-2 text-sm font-semibold text-brand-text shadow-sm"
                            on:click=move |_| confirming_stop.set(false)
                        >
                            "Continuar gravant"
                        </button>
                    </div>
                </div>
            </Show>
        </section>
    }
}
