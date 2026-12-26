mod audio_engine;
mod camera;
mod canvas;
mod dom;
mod picker;
mod recording;
mod setup;
mod shotmap_render;
mod summary;

use leptos::prelude::*;
use web_sys::MediaStream;

use crate::logic::audio::AudioAlertSettings;
use crate::logic::ball::BallColor;
use crate::logic::guidance::RimEllipse;
use crate::logic::modes::{
    evaluate_goal, zones_and_points_for_events, GoalContext, SessionModeConfig, SessionModeType,
};
use crate::logic::records::{
    best_for_mode, build_record, is_record, load_records, save_records, SessionRecord, StorageLike,
};
use crate::logic::session::{DetectionStats, ShotEvent};

#[derive(Clone, PartialEq)]
pub struct FinishedRecording {
    pub blob: web_sys::Blob,
    pub mime_type: String,
    pub duration_ms: f64,
    pub started_at: String,
    pub events: Vec<ShotEvent>,
    pub rim: Option<RimEllipse>,
    pub mode: SessionModeConfig,
    pub detection_stats: Option<DetectionStats>,
    pub frame_aspect: f64,
}

#[derive(Clone, PartialEq)]
pub struct RecordOutcome {
    pub record: SessionRecord,
    pub is_record: bool,
    pub previous_best: Option<SessionRecord>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Picker,
    Setup,
    Recording,
    Summary,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceCameraStatus {
    Idle,
    Requesting,
    Ready,
    Error,
}

struct LocalStorage(web_sys::Storage);

impl StorageLike for LocalStorage {
    fn get_item(&self, key: &str) -> Option<String> {
        self.0.get_item(key).ok().flatten()
    }
    fn set_item(&mut self, key: &str, value: &str) {
        let _ = self.0.set_item(key, value);
    }
}

fn default_storage() -> Option<LocalStorage> {
    dom::window().local_storage().ok().flatten().map(LocalStorage)
}

fn uuid() -> String {
    if let Ok(crypto) = dom::window().crypto() {
        return crypto.random_uuid();
    }
    format!("{}-{}", dom::now_ms() as i64, js_sys::Math::random())
}

#[component]
pub fn App() -> impl IntoView {
    let screen = RwSignal::new(Screen::Picker);
    let stream = RwSignal::new(None::<MediaStream>);
    let cam_status = RwSignal::new(DeviceCameraStatus::Idle);
    let cam_error = RwSignal::new(None::<String>);
    let rim_calibration = RwSignal::new(None::<RimEllipse>);
    let audio_settings = RwSignal::new(AudioAlertSettings::default());
    let session_mode = RwSignal::new(SessionModeConfig::new(SessionModeType::Libre));
    let ball_color = RwSignal::new(None::<BallColor>);
    let storage = default_storage();
    let records = RwSignal::new(load_records(
        storage.as_ref().map(|s| s as &dyn StorageLike),
    ));
    let last_record_outcome = RwSignal::new(None::<RecordOutcome>);
    let recording = RwSignal::new(None::<FinishedRecording>);

    let handle_select_device = Callback::new(move |_: ()| {
        dom::enter_camera_display_mode();
        rim_calibration.set(None);
        screen.set(Screen::Setup);
    });

    let handle_setup_ready = Callback::new(move |rim: Option<RimEllipse>| {
        rim_calibration.set(rim);
        screen.set(Screen::Recording);
    });

    let handle_finish = Callback::new(move |finished: FinishedRecording| {
        let mode = finished.mode.clone();
        let (zones_by_id, points_by_id) =
            zones_and_points_for_events(&finished.events, finished.rim.as_ref(), finished.frame_aspect);
        let result = evaluate_goal(
            &mode,
            &finished.events,
            &GoalContext {
                now_ms: finished.duration_ms,
                started_at_ms: 0.0,
                zones_by_id,
                points_by_id,
            },
        );
        let at_iso = dom::iso_now();
        let record = build_record(&mode, result.reached, &result.stats, &at_iso, &uuid());
        let mut storage = default_storage();
        let existing = load_records(storage.as_ref().map(|s| s as &dyn StorageLike));
        let outcome = RecordOutcome {
            record: record.clone(),
            is_record: is_record(&record, &existing),
            previous_best: best_for_mode(&existing, mode.mode_type).cloned(),
        };
        let mut next = existing;
        next.push(record);
        save_records(&next, storage.as_mut().map(|s| s as &mut dyn StorageLike));
        records.set(next);
        last_record_outcome.set(Some(outcome));
        recording.set(Some(finished));
        dom::exit_camera_display_mode();
        camera::stop_camera(stream, cam_status, cam_error);
        screen.set(Screen::Summary);
    });

    let handle_back_to_picker = Callback::new(move |_: ()| {
        dom::exit_camera_display_mode();
        camera::stop_camera(stream, cam_status, cam_error);
        rim_calibration.set(None);
        screen.set(Screen::Picker);
    });

    let handle_reset = Callback::new(move |_: ()| {
        recording.set(None);
        dom::exit_camera_display_mode();
        camera::stop_camera(stream, cam_status, cam_error);
        rim_calibration.set(None);
        screen.set(Screen::Picker);
    });

    let handle_rim_recalibrated = Callback::new(move |rim: RimEllipse| {
        rim_calibration.set(Some(rim));
    });

    move || match screen.get() {
        Screen::Setup => view! {
            <h1 class="sr-only">"ShotCoach — Sessió de tir"</h1>
            <setup::CameraSetup
                stream=stream
                status=cam_status
                error=cam_error
                on_start_camera=Callback::new(move |_: ()| camera::start_camera(stream, cam_status, cam_error))
                on_ready=handle_setup_ready
                on_back=handle_back_to_picker
                audio_settings=audio_settings
                on_ball_color_learned=Callback::new(move |color: Option<BallColor>| ball_color.set(color))
            />
        }
        .into_any(),
        _ => view! {
            <AppShell>
                {move || match screen.get() {
                    Screen::Picker => view! {
                        <picker::SourcePicker
                            on_select_device=handle_select_device
                            mode=session_mode
                            records=records
                        />
                    }
                    .into_any(),
                    Screen::Recording => {
                        if stream.get_untracked().is_some() {
                            view! {
                                <recording::RecordingSession
                                    stream=stream
                                    calibration=rim_calibration
                                    on_finish=handle_finish
                                    audio_settings=audio_settings
                                    mode=session_mode
                                    on_rim_recalibrated=handle_rim_recalibrated
                                    ball_color=ball_color
                                />
                            }
                            .into_any()
                        } else {
                            view! {
                                <div class="mx-auto max-w-narrow rounded-card border border-line bg-surface p-6 text-center shadow-sm">
                                    <h2 class="text-xl font-bold text-ink">"La càmera ja no està disponible"</h2>
                                    <button
                                        type="button"
                                        class="mt-4 inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-control bg-brand-500 px-3.5 py-2 text-sm font-semibold text-white shadow-sm hover:bg-brand-600"
                                        on:click=move |_| handle_back_to_picker.run(())
                                    >
                                        "Tornar a l'inici"
                                    </button>
                                </div>
                            }
                            .into_any()
                        }
                    }
                    Screen::Summary => {
                        if let Some(rec) = recording.get() {
                            view! {
                                <summary::SessionSummary
                                    recording=rec
                                    on_reset=handle_reset
                                    record_outcome=last_record_outcome.get()
                                />
                            }
                            .into_any()
                        } else {
                            view! { <div></div> }.into_any()
                        }
                    }
                    Screen::Setup => view! { <div></div> }.into_any(),
                }}
            </AppShell>
        }
        .into_any(),
    }
}

#[component]
fn AppShell(children: Children) -> impl IntoView {
    view! {
        <div class="min-h-dvh bg-canvas bg-[radial-gradient(130%_55%_at_50%_-8%,var(--color-brand-surface),transparent_78%)]">
            <h1 class="sr-only">"ShotCoach — Sessió de tir"</h1>
            <header class="sticky top-0 z-40 px-3 pt-[calc(env(safe-area-inset-top,0px)+0.5rem)] pb-1">
                <div class="mx-auto flex h-14 w-full max-w-page items-center gap-2.5 rounded-full border border-line bg-surface/95 px-2.5 shadow-sm backdrop-blur-md">
                    <img
                        src="/brand/andromeda-mark.png"
                        alt="Andromeda LAB"
                        class="h-8 w-8 shrink-0 rounded-control object-contain"
                    />
                    <div class="min-w-0 flex-1">
                        <p class="truncate text-sm leading-tight font-bold text-ink">"ShotCoach"</p>
                        <p class="truncate text-2xs leading-tight text-ink-muted">"Sessió de tir"</p>
                    </div>
                    <span class="shrink-0 rounded-full bg-brand-50 px-2.5 py-1 text-2xs font-semibold text-brand-700 dark:bg-brand-950/50 dark:text-brand-300">
                        "Andromeda LAB"
                    </span>
                </div>
            </header>
            <main class="mx-auto w-full max-w-page px-page pt-4 pb-[calc(1.5rem+env(safe-area-inset-bottom))]">
                {children()}
            </main>
        </div>
    }
}
