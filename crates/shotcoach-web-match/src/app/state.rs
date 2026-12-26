use std::collections::HashMap;

use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsValue;
use web_sys::*;

use crate::logic::analytics::*;
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AnimState {
    pub(crate) index: i32,
    pub(crate) start_wall: f64,
    pub(crate) duration_ms: f64,
    pub(crate) pause_ms: f64,
}

#[derive(Clone, PartialEq)]
pub(crate) struct JobInfo {
    pub(crate) id: String,
    pub(crate) video_url: String,
    pub(crate) file_name: String,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct JobStatus {
    pub(crate) status: String,
    pub(crate) stage: String,
    pub(crate) progress: f64,
    pub(crate) detail: String,
    pub(crate) shots: i64,
    pub(crate) partial: Option<bool>,
    pub(crate) error: Option<String>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ExportItem {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) format: String,
    pub(crate) filename: String,
    pub(crate) mime: String,
    pub(crate) content: String,
    pub(crate) bytes: Option<Vec<u8>>,
    pub(crate) desc: String,
    pub(crate) meta: String,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ClipInfo {
    pub(crate) id: String,
    pub(crate) url: String,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) duration_s: f64,
}

pub(crate) fn parse_job_status(v: &JsValue) -> JobStatus {
    JobStatus {
        status: jstr(v, "status").unwrap_or_default(),
        stage: jstr(v, "stage").unwrap_or_default(),
        progress: jf64(v, "progress").unwrap_or(0.0),
        detail: jstr(v, "detail").unwrap_or_default(),
        shots: ji64(v, "shots").unwrap_or(0),
        partial: jbool(v, "partial"),
        error: jstr(v, "error"),
    }
}

pub(crate) fn parse_dataset(v: &JsValue) -> Option<MatchDataset> {
    let text = js_sys::JSON::stringify(v).ok()?.as_string()?;
    serde_json::from_str::<MatchDataset>(&text).ok()
}

pub(crate) const CAL_STEPS: [(&str, &str); 6] = [
    ("Centro del aro", "Pulsa el centro del aro en la imagen"),
    ("Borde del aro", "Pulsa el borde exterior del aro"),
    ("Pintura: fondo izq.", "Esquina izquierda de la pintura en la línea de fondo"),
    ("Pintura: fondo der.", "Esquina derecha de la pintura en la línea de fondo"),
    ("Pintura: T.L. izq.", "Esquina izquierda de la pintura en la línea de tiros libres"),
    ("Pintura: T.L. der.", "Esquina derecha de la pintura en la línea de tiros libres"),
];

pub(crate) const PIPELINE: [(&str, &str); 5] = [
    ("scan", "Escaneo del vídeo"),
    ("flights", "Vuelos del balón"),
    ("shots", "Tiros y zonas"),
    ("metrics", "Métricas"),
    ("write", "Escritura"),
];

pub(crate) const TABS: [(&str, &str); 6] = [
    ("partido", "Partido"),
    ("mapa", "Mapa de tiro"),
    ("porcentajes", "Porcentajes"),
    ("rachas", "Rachas"),
    ("jugadas", "Jugadas"),
    ("datos", "Datos"),
];

#[derive(Clone, Copy)]
pub(crate) struct AppState {
    pub(crate) theme: RwSignal<String>,
    pub(crate) job: RwSignal<Option<JobInfo>>,
    pub(crate) status: RwSignal<Option<JobStatus>>,
    pub(crate) dataset: RwSignal<Option<MatchDataset>>,
    pub(crate) tab: RwSignal<String>,
    pub(crate) error: RwSignal<Option<String>>,
    pub(crate) version: RwSignal<u32>,
    pub(crate) review_open: RwSignal<bool>,
    pub(crate) review_shot_id: RwSignal<Option<String>>,
    pub(crate) video_open: RwSignal<bool>,
    pub(crate) export_item: RwSignal<Option<ExportItem>>,
    pub(crate) file: RwSignal<Option<File>>,
    pub(crate) video_url: RwSignal<Option<String>>,
    pub(crate) meta: RwSignal<Option<(u32, u32, f64)>>,
    pub(crate) frame: RwSignal<Option<HtmlImageElement>>,
    pub(crate) points: RwSignal<Vec<(f64, f64)>>,
    pub(crate) upload_error: RwSignal<Option<String>>,
    pub(crate) busy: RwSignal<bool>,
    pub(crate) sample_busy: RwSignal<bool>,
    pub(crate) competition: RwSignal<String>,
    pub(crate) date: RwSignal<String>,
    pub(crate) venue: RwSignal<String>,
    pub(crate) home_name: RwSignal<String>,
    pub(crate) home_short: RwSignal<String>,
    pub(crate) away_name: RwSignal<String>,
    pub(crate) away_short: RwSignal<String>,
    pub(crate) quarter_seconds: RwSignal<String>,
    pub(crate) attacking: RwSignal<String>,
    pub(crate) switch_half: RwSignal<bool>,
    pub(crate) roster_home: RwSignal<String>,
    pub(crate) roster_away: RwSignal<String>,
    pub(crate) detector: RwSignal<String>,
    pub(crate) camera_mode: RwSignal<String>,
    pub(crate) ref_time: RwSignal<f64>,
    pub(crate) stride: RwSignal<i64>,
    pub(crate) max_scan_width: RwSignal<i64>,
    pub(crate) cursor: RwSignal<i32>,
    pub(crate) playing: RwSignal<bool>,
    pub(crate) speed: RwSignal<f64>,
    pub(crate) focus: RwSignal<String>,
    pub(crate) review_shots: RwSignal<Vec<MatchEvent>>,
    pub(crate) review_selected: RwSignal<String>,
    pub(crate) review_dirty: RwSignal<bool>,
    pub(crate) clips: RwSignal<Vec<ClipInfo>>,
    pub(crate) clips_busy: RwSignal<bool>,
    pub(crate) clips_error: RwSignal<Option<String>>,
    pub(crate) elapsed_s: RwSignal<i64>,
    pub(crate) anim: RwSignal<Option<AnimState>>,
    pub(crate) pause_after: RwSignal<i32>,
    pub(crate) map_focus: RwSignal<String>,
    pub(crate) map_quarter: RwSignal<i32>,
    pub(crate) map_player: RwSignal<String>,
    pub(crate) map_outcome: RwSignal<String>,
    pub(crate) map_show_zones: RwSignal<bool>,
    pub(crate) map_show_labels: RwSignal<bool>,
    pub(crate) map_show_dots: RwSignal<bool>,
    pub(crate) map_selected: RwSignal<Option<String>>,
    pub(crate) stats_box_team: RwSignal<String>,
    pub(crate) stats_sort_key: RwSignal<String>,
    pub(crate) stats_sort_dir: RwSignal<i32>,
    pub(crate) plays_team: RwSignal<String>,
    pub(crate) plays_quarter: RwSignal<i32>,
    pub(crate) plays_action: RwSignal<String>,
    pub(crate) plays_outcome: RwSignal<String>,
    pub(crate) plays_player: RwSignal<String>,
    pub(crate) plays_zone: RwSignal<String>,
    pub(crate) plays_play_type: RwSignal<String>,
    pub(crate) plays_expanded: RwSignal<Vec<i32>>,
    pub(crate) plays_format: RwSignal<String>,
    pub(crate) plays_clip: RwSignal<Option<String>>,
    pub(crate) plays_zip_busy: RwSignal<bool>,
    pub(crate) plays_zip_error: RwSignal<Option<String>>,
    pub(crate) clip_busy: RwSignal<bool>,
    pub(crate) clip_error: RwSignal<Option<String>>,
    pub(crate) clip_ended: RwSignal<bool>,
    pub(crate) export_copied: RwSignal<bool>,
    pub(crate) export_dl_error: RwSignal<bool>,
    pub(crate) momentum_hover: RwSignal<i32>,
    pub(crate) review_video_ref: NodeRef<html::Video>,
    pub(crate) clip_video_ref: NodeRef<html::Video>,
}

pub(crate) fn new_match(s: AppState) {
    s.job.set(None);
    s.status.set(None);
    s.dataset.set(None);
    s.tab.set("partido".to_string());
    s.error.set(None);
    s.review_open.set(false);
    s.video_open.set(false);
    s.export_item.set(None);
    s.elapsed_s.set(0);
    s.playing.set(false);
    s.cursor.set(-1);
    s.anim.set(None);
    s.pause_after.set(-1);
}

pub(crate) fn open_review(s: AppState, initial_id: Option<String>) {
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let mut shots: Vec<MatchEvent> = ds.events.iter().filter(|e| e.is_shot()).cloned().collect();
    shots.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let sel = initial_id
        .filter(|id| shots.iter().any(|x| &x.id == id))
        .or_else(|| shots.first().map(|x| x.id.clone()));
    s.review_shots.set(shots);
    s.review_selected.set(sel.unwrap_or_default());
    s.review_dirty.set(false);
    s.review_open.set(true);
}

pub(crate) fn refresh_review_if_clean(s: AppState) {
    if !s.review_open.get_untracked() || s.review_dirty.get_untracked() {
        return;
    }
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let mut shots: Vec<MatchEvent> = ds.events.iter().filter(|e| e.is_shot()).cloned().collect();
    shots.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let prev = s.review_selected.get_untracked();
    let sel = if shots.iter().any(|x| x.id == prev) {
        prev
    } else {
        shots.first().map(|x| x.id.clone()).unwrap_or_default()
    };
    s.review_shots.set(shots);
    s.review_selected.set(sel);
}

pub(crate) fn patch_shot(s: AppState, id: &str, f: impl Fn(&mut MatchEvent)) {
    s.review_shots.update(|list| {
        for sh in list.iter_mut() {
            if sh.id == id {
                f(sh);
            }
        }
    });
    s.review_dirty.set(true);
}

pub(crate) fn replay_events(ds: &MatchDataset) -> Vec<MatchEvent> {
    ds.events
        .iter()
        .filter(|e| e.event_type != "sub" && e.event_type != "period" && e.event_type != "action")
        .cloned()
        .collect()
}

pub(crate) fn fire_event(s: AppState, events: &[MatchEvent], index: i32, now: f64) {
    if index < 0 {
        return;
    }
    let idx = index as usize;
    if idx >= events.len() {
        s.playing.set(false);
        s.anim.set(None);
        return;
    }
    let ev = &events[idx];
    let sp = s.speed.get_untracked();
    let (duration_ms, pause_ms) = if ev.event_type == "shot" {
        let ft = ev.parabola().flight_time_s;
        ((ft * 800.0).clamp(420.0, 1050.0) / sp, 280.0 / sp)
    } else {
        (80.0 / sp, 30.0 / sp)
    };
    s.cursor.set(index);
    s.anim.set(Some(AnimState {
        index,
        start_wall: now,
        duration_ms,
        pause_ms,
    }));
}

pub(crate) fn play_tick(s: AppState) {
    if !s.playing.get_untracked() {
        return;
    }
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let now = now_ms();
    match s.anim.get_untracked() {
        Some(a) => {
            if now >= a.start_wall + a.duration_ms + a.pause_ms {
                if s.pause_after.get_untracked() == a.index {
                    s.playing.set(false);
                    s.pause_after.set(-1);
                } else {
                    fire_event(s, &events, a.index + 1, now);
                }
            }
        }
        None => {
            fire_event(s, &events, s.cursor.get_untracked() + 1, now);
        }
    }
}

pub(crate) fn toggle_play(s: AppState) {
    if s.playing.get_untracked() {
        s.playing.set(false);
        return;
    }
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let cursor = s.cursor.get_untracked();
    if cursor >= events.len() as i32 - 1 {
        s.cursor.set(-1);
        s.anim.set(None);
        s.pause_after.set(-1);
        s.playing.set(true);
        return;
    }
    if let Some(a) = s.anim.get_untracked() {
        if a.index != cursor {
            s.anim.set(None);
        }
    }
    s.pause_after.set(-1);
    s.playing.set(true);
}

pub(crate) fn static_anim(events: &[MatchEvent], shot_idx: i32) -> Option<AnimState> {
    let ev = events.get(shot_idx as usize)?;
    if ev.event_type != "shot" {
        return None;
    }
    let dur = (ev.parabola().flight_time_s * 800.0).clamp(420.0, 1050.0);
    Some(AnimState {
        index: shot_idx,
        start_wall: now_ms() - dur - 5000.0,
        duration_ms: dur,
        pause_ms: 0.0,
    })
}

pub(crate) fn last_shot_index_at_or_before(events: &[MatchEvent], idx: i32) -> i32 {
    let mut i = idx.min(events.len() as i32 - 1);
    while i >= 0 {
        if events[i as usize].event_type == "shot" {
            return i;
        }
        i -= 1;
    }
    -1
}

pub(crate) fn step_by(s: AppState, delta: i32) {
    s.playing.set(false);
    s.pause_after.set(-1);
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let next = (s.cursor.get_untracked() + delta)
        .max(-1)
        .min(events.len() as i32 - 1);
    s.cursor.set(next);
    if next < 0 {
        s.anim.set(None);
        return;
    }
    let ev = &events[next as usize];
    if ev.event_type == "shot" {
        s.anim.set(static_anim(&events, next));
    } else {
        let shot_idx = last_shot_index_at_or_before(&events, next);
        s.anim.set(if shot_idx >= 0 { static_anim(&events, shot_idx) } else { None });
    }
}

pub(crate) fn scrub_to(s: AppState, t: f64) {
    s.playing.set(false);
    s.pause_after.set(-1);
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let mut idx = -1i32;
    for (i, ev) in events.iter().enumerate() {
        if ev.t <= t {
            idx = i as i32;
        } else {
            break;
        }
    }
    s.cursor.set(idx);
    let shot_idx = last_shot_index_at_or_before(&events, idx);
    s.anim.set(if shot_idx >= 0 { static_anim(&events, shot_idx) } else { None });
}

pub(crate) fn play_single(s: AppState, event_id: &str) {
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let Some(idx) = events.iter().position(|e| e.id == event_id) else {
        return;
    };
    s.tab.set("partido".to_string());
    s.cursor.set(idx as i32 - 1);
    s.anim.set(None);
    s.pause_after.set(idx as i32);
    s.playing.set(true);
}

pub(crate) fn jump_to_time(s: AppState, t: f64, play: bool) {
    let Some(ds) = s.dataset.get_untracked() else {
        return;
    };
    let events = replay_events(&ds);
    let mut idx = events
        .iter()
        .position(|e| e.t >= t)
        .map(|i| i as i32)
        .unwrap_or(events.len() as i32 - 1);
    if idx < 0 {
        idx = 0;
    }
    s.tab.set("partido".to_string());
    s.cursor.set(idx - 1);
    s.anim.set(None);
    s.pause_after.set(-1);
    s.playing.set(play);
}

pub(crate) fn reset_replay(s: AppState) {
    s.playing.set(false);
    s.pause_after.set(-1);
    s.cursor.set(-1);
    s.anim.set(None);
}
