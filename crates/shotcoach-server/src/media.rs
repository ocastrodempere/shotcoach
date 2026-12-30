use axum::body::Bytes;
use axum::extract::{Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use shotcoach_core::img::{encode_jpeg, resize, ResizeMode};
use shotcoach_core::video::{probe, read_frame_at, VideoReader, VideoWriter};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path as FsPath, PathBuf};

use super::pages::serve_file;
use super::state::{
    json_error, match_out_dir, match_status_path, match_upload_path, read_match_text, round2,
    stream_field_to_disk, valid_match_job_id, vstr, AppState, CLIP_MAX_WIDTH, CLIP_POST_SECONDS,
    CLIP_PRE_SECONDS, CSV_COLUMNS, FRAME_MAX_WIDTH, MAX_CLIP_IDS,
};
pub(crate) async fn match_frame(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    let mut tmp: Option<PathBuf> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            _ => break,
        };
        if field.name() != Some("file") {
            continue;
        }
        let file_name = field.file_name().unwrap_or("video.mp4").to_string();
        let suffix = FsPath::new(&file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_else(|| ".mp4".to_string());
        let path = std::env::temp_dir().join(format!(
            "shotcoach-frame-{}{}",
            uuid::Uuid::new_v4().simple(),
            suffix
        ));
        let mut field = field;
        if let Err(e) = stream_field_to_disk(&mut field, &path, state.upload_chunk).await {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        tmp = Some(path);
        break;
    }
    let Some(tmp) = tmp else {
        return json_error(
            StatusCode::BAD_REQUEST,
            "No se pudo leer un fotograma del vídeo",
        );
    };
    let res = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, (StatusCode, String)> {
        let bad = || {
            (
                StatusCode::BAD_REQUEST,
                "No se pudo leer un fotograma del vídeo".to_string(),
            )
        };
        let info = probe(&tmp).map_err(|_| bad())?;
        let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
        let total = info.frames;
        let target = (0.5 * fps).min((total - 1).max(0) as f64).trunc() as i64;
        let mut frame = read_frame_at(&tmp, target, fps).ok().flatten();
        if frame.is_none() {
            frame = read_frame_at(&tmp, 0, fps).ok().flatten();
        }
        let _ = std::fs::remove_file(&tmp);
        let Some(frame) = frame else {
            return Err(bad());
        };
        let frame = if frame.width > FRAME_MAX_WIDTH {
            let new_h =
                ((frame.height as f64 * FRAME_MAX_WIDTH as f64 / frame.width as f64).round()
                    as usize)
                    .max(1);
            resize(&frame, FRAME_MAX_WIDTH, new_h, ResizeMode::Area)
        } else {
            frame
        };
        encode_jpeg(&frame, 88).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "No se pudo codificar el fotograma".to_string(),
            )
        })
    })
    .await;
    match res {
        Ok(Ok(bytes)) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        Ok(Err((code, msg))) => json_error(code, &msg),
        Err(_) => json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "No se pudo codificar el fotograma",
        ),
    }
}

pub(crate) fn clip_bounds(ev: &Value, duration: f64) -> (f64, f64) {
    let t = ev["t"].as_f64().unwrap_or(0.0);
    let t_end = ev.get("tEnd").and_then(|v| v.as_f64()).unwrap_or(t + 1.5);
    let start = (t - CLIP_PRE_SECONDS).max(0.0);
    let mut end = t_end + CLIP_POST_SECONDS;
    if duration > 0.0 {
        end = end.min(duration);
    }
    if end <= start {
        end = if duration > 0.0 {
            (start + 0.1).min(duration)
        } else {
            start + 0.1
        };
    }
    (round2(start), round2(end))
}

pub(crate) fn cut_clip(
    src: &FsPath,
    dest: &FsPath,
    start: f64,
    end: f64,
    fps: f64,
    src_w: usize,
    src_h: usize,
) -> Result<(), String> {
    let mut out_w = src_w;
    let mut out_h = src_h;
    if out_w > CLIP_MAX_WIDTH {
        out_w = CLIP_MAX_WIDTH;
        out_h = ((src_h as f64 * out_w as f64 / src_w as f64).round() as usize).max(1);
    }
    out_w = (out_w - (out_w % 2)).max(2);
    out_h = (out_h - (out_h % 2)).max(2);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_file_name(format!(
        "{}.{}.tmp.webm",
        dest.file_stem().and_then(|s| s.to_str()).unwrap_or("clip"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let start_frame = ((start * fps).round() as i64).max(0);
    let end_frame = ((end * fps).round() as i64).max(start_frame + 1);
    let mut reader =
        VideoReader::open_range(src, start_frame, end_frame, fps).map_err(|e| e.to_string())?;
    let mut writer = VideoWriter::create(&tmp, out_w, out_h, fps).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    let mut written = 0usize;
    while let Some(frame) = reader.next_frame() {
        let frame = if frame.width != out_w || frame.height != out_h {
            resize(&frame, out_w, out_h, ResizeMode::Area)
        } else {
            frame
        };
        if let Err(e) = writer.write_frame(&frame) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        written += 1;
    }
    if let Err(e) = writer.finish() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    if written == 0 {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "No se pudo leer el vídeo para el clip {}",
            dest.file_name().and_then(|s| s.to_str()).unwrap_or("clip")
        ));
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

pub(crate) fn ensure_clips(
    state: &AppState,
    job_id: &str,
    out_dir: &FsPath,
    src: &FsPath,
    dataset: &Value,
    events: &[Value],
) -> Result<Vec<Value>, String> {
    let clips_dir = out_dir.join("clips");
    std::fs::create_dir_all(&clips_dir).map_err(|e| e.to_string())?;
    let duration = dataset["meta"]["video"]["durationS"]
        .as_f64()
        .unwrap_or(0.0);
    let mut result = Vec::new();
    let mut pending: Vec<(PathBuf, f64, f64)> = Vec::new();
    for ev in events {
        let shot_id = ev["id"].as_str().unwrap_or("").to_string();
        let (start, end) = clip_bounds(ev, duration);
        let clip_path = clips_dir.join(format!("{shot_id}.webm"));
        result.push(json!({
            "id": shot_id,
            "url": format!("/api/match/jobs/{job_id}/clips/{shot_id}.webm"),
            "start": start,
            "end": end,
            "durationS": round2(end - start),
        }));
        let exists = clip_path.is_file()
            && std::fs::metadata(&clip_path)
                .map(|m| m.len() > 0)
                .unwrap_or(false);
        if !exists {
            pending.push((clip_path, start, end));
        }
    }
    if pending.is_empty() {
        return Ok(result);
    }
    let _guard = state
        .clip_lock
        .lock()
        .map_err(|_| "clip lock poisoned".to_string())?;
    pending.retain(|(p, _, _)| {
        !(p.is_file() && std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false))
    });
    if pending.is_empty() {
        return Ok(result);
    }
    let info = probe(src).map_err(|e| format!("Cannot open video: {e}"))?;
    let fps = if info.fps > 0.0 {
        info.fps
    } else {
        dataset["meta"]["video"]["fps"].as_f64().unwrap_or(25.0)
    };
    for (clip_path, start, end) in pending {
        cut_clip(src, &clip_path, start, end, fps, info.width, info.height)?;
    }
    Ok(result)
}

pub(crate) fn load_done_match(
    state: &AppState,
    job_id: &str,
) -> Result<(Value, PathBuf, PathBuf), Response> {
    if !valid_match_job_id(job_id) {
        return Err(json_error(StatusCode::NOT_FOUND, "unknown job"));
    }
    let status_path = match_status_path(state, job_id);
    let status_text = match std::fs::read_to_string(&status_path) {
        Ok(t) => t,
        Err(_) => return Err(json_error(StatusCode::NOT_FOUND, "unknown job")),
    };
    let status: Value = serde_json::from_str(&status_text).unwrap_or_else(|_| json!({}));
    if status["status"].as_str() != Some("done") {
        return Err(json_error(StatusCode::CONFLICT, "job not finished"));
    }
    let out_dir = match_out_dir(state, job_id);
    let text =
        read_match_text(&out_dir).ok_or_else(|| json_error(StatusCode::NOT_FOUND, "not ready"))?;
    let dataset: Value = serde_json::from_str(&text)
        .ok()
        .ok_or_else(|| json_error(StatusCode::INTERNAL_SERVER_ERROR, "invalid match.json"))?;
    let src = match_upload_path(state, job_id);
    Ok((dataset, out_dir, src))
}

pub(crate) async fn match_clips(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let (dataset, out_dir, src) = match load_done_match(&state, &job_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let body: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "invalid JSON body"),
    };
    let ids_val = body.get("ids");
    let ids: Vec<String> = match ids_val.and_then(|v| v.as_array()) {
        Some(arr) if arr.iter().all(|i| i.is_string()) => arr
            .iter()
            .map(|i| i.as_str().unwrap().to_string())
            .collect(),
        _ => return json_error(StatusCode::BAD_REQUEST, "ids must be a list of shot ids"),
    };
    if ids.len() > MAX_CLIP_IDS {
        return json_error(
            StatusCode::BAD_REQUEST,
            &format!("too many ids (max {MAX_CLIP_IDS})"),
        );
    }
    let mut unique_ids: Vec<String> = Vec::new();
    for id in ids {
        if !unique_ids.contains(&id) {
            unique_ids.push(id);
        }
    }
    let events: Vec<Value> = dataset["events"].as_array().cloned().unwrap_or_default();
    let mut events_by_id: HashMap<String, Value> = HashMap::new();
    for ev in &events {
        if let Some(id) = ev.get("id").and_then(|v| v.as_str()) {
            if !id.is_empty() {
                events_by_id.insert(id.to_string(), ev.clone());
            }
        }
    }
    for id in &unique_ids {
        if !events_by_id.contains_key(id) {
            return json_error(StatusCode::NOT_FOUND, &format!("unknown shot id: {id}"));
        }
    }
    if !src.is_file() {
        return json_error(StatusCode::NOT_FOUND, "video not found");
    }
    let selected: Vec<Value> = unique_ids
        .iter()
        .map(|id| events_by_id[id].clone())
        .collect();
    let st = state.clone();
    let jid = job_id.clone();
    let res = tokio::task::spawn_blocking(move || {
        ensure_clips(&st, &jid, &out_dir, &src, &dataset, &selected)
    })
    .await;
    match res {
        Ok(Ok(clips)) => Json(json!({"clips": clips})).into_response(),
        Ok(Err(e)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "clip task failed"),
    }
}

pub(crate) fn valid_clip_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".webm") else {
        return false;
    };
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) async fn match_clip(
    State(state): State<AppState>,
    AxumPath((job_id, name)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    if !valid_clip_name(&name) {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let target = match_out_dir(&state, &job_id).join("clips").join(&name);
    if !target.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    serve_file(req, target, Some("video/webm")).await
}

pub(crate) fn format_clock(clock_sec: f64) -> String {
    let s = clock_sec.max(0.0) as i64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub(crate) fn zone_label(zone: &str) -> &str {
    match zone {
        "paint_center" => "Zona (pintura)",
        "wing_l_top" => "T2 esquina izq.",
        "wing_r_top" => "T2 esquina der.",
        "wing_l_mid" => "T2 45° izq.",
        "wing_r_mid" => "T2 45° der.",
        "mid_center" => "T2 central",
        "corner_l" => "Triple esquina izq.",
        "corner_r" => "Triple esquina der.",
        "three_l" => "Triple 45° izq.",
        "three_c" => "Triple central",
        "three_r" => "Triple 45° der.",
        "ft" => "Tiro libre",
        other => other,
    }
}

pub(crate) fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub(crate) fn acciones_csv(dataset: &Value, events: &[Value]) -> String {
    let match_obj = &dataset["match"];
    let teams = &match_obj["teams"];
    let mut names: HashMap<String, String> = HashMap::new();
    for side in ["home", "away"] {
        if let Some(roster) = teams[side]["roster"].as_array() {
            for p in roster {
                if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
                    let name = p
                        .get("name")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(id);
                    names.insert(id.to_string(), name.to_string());
                }
            }
        }
    }
    let mut out = String::new();
    out.push_str(&CSV_COLUMNS.join(","));
    out.push('\n');
    for ev in events {
        let team_side = ev.get("team").and_then(|v| v.as_str()).unwrap_or("home");
        let team_name = teams[team_side]
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(team_side)
            .to_string();
        let player_id = ev.get("player").and_then(|v| v.as_str()).unwrap_or("");
        let player_name = names
            .get(player_id)
            .cloned()
            .unwrap_or_else(|| player_id.to_string());
        let parabola = &ev["parabola"];
        let zone = ev.get("zone").and_then(|v| v.as_str()).unwrap_or("");
        let row = [
            vstr(&ev["id"]),
            vstr(&ev["t"]),
            vstr(&ev["q"]),
            format_clock(ev.get("clock").and_then(|v| v.as_f64()).unwrap_or(0.0)),
            team_name,
            player_name,
            if ev.get("outcome").and_then(|v| v.as_str()) == Some("made") {
                "anotado".to_string()
            } else {
                "fallado".to_string()
            },
            vstr(&ev["points"]),
            vstr(&ev["shotType"]),
            zone_label(zone).to_string(),
            vstr(&ev["distanceM"]),
            vstr(&parabola["xfg"]),
            vstr(&parabola["apexHeightM"]),
            vstr(&parabola["entryAngleDeg"]),
            vstr(&parabola["flightTimeS"]),
            vstr(&ev["playType"]),
        ];
        let line: Vec<String> = row.iter().map(|f| csv_field(f)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

pub(crate) async fn match_export(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let (dataset, out_dir, src) = match load_done_match(&state, &job_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let all_events: Vec<Value> = dataset["events"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|ev| {
                    ev.get("id")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.is_empty())
                        .unwrap_or(false)
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let selected: Vec<Value> = match params
        .get("ids")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        Some(ids_raw) => {
            let wanted: Vec<String> = ids_raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let by_id: HashMap<&str, &Value> = all_events
                .iter()
                .filter_map(|ev| ev.get("id").and_then(|v| v.as_str()).map(|id| (id, ev)))
                .collect();
            for id in &wanted {
                if !by_id.contains_key(id.as_str()) {
                    return json_error(StatusCode::NOT_FOUND, &format!("unknown shot id: {id}"));
                }
            }
            let wanted_set: std::collections::HashSet<&str> =
                wanted.iter().map(|s| s.as_str()).collect();
            all_events
                .iter()
                .filter(|ev| {
                    ev.get("id")
                        .and_then(|v| v.as_str())
                        .map(|id| wanted_set.contains(id))
                        .unwrap_or(false)
                })
                .cloned()
                .collect()
        }
        None => all_events.clone(),
    };
    if !selected.is_empty() && !src.is_file() {
        return json_error(StatusCode::NOT_FOUND, "video not found");
    }
    let st = state.clone();
    let jid = job_id.clone();
    let out_clone = out_dir.clone();
    let src_clone = src.clone();
    let ds_clone = dataset.clone();
    let sel_clone = selected.clone();
    let clips_res = tokio::task::spawn_blocking(move || -> Result<Vec<Value>, String> {
        if sel_clone.is_empty() {
            Ok(Vec::new())
        } else {
            ensure_clips(&st, &jid, &out_clone, &src_clone, &ds_clone, &sel_clone)
        }
    })
    .await;
    let clips = match clips_res {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "clip task failed"),
    };
    let acciones = json!({
        "match": dataset.get("match").cloned().unwrap_or(Value::Null),
        "meta": dataset.get("meta").cloned().unwrap_or(Value::Null),
        "events": selected,
    });
    let partido_text = read_match_text(&out_dir).unwrap_or_default();
    let csv = acciones_csv(&dataset, &selected);
    let acciones_text = serde_json::to_string_pretty(&acciones).unwrap_or_default();
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut add = |name: &str, data: &[u8]| -> Result<(), String> {
            zw.start_file(name, opts).map_err(|e| e.to_string())?;
            zw.write_all(data).map_err(|e| e.to_string())
        };
        if let Err(e) = add("acciones.csv", csv.as_bytes()) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        if let Err(e) = add("acciones.json", acciones_text.as_bytes()) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        if let Err(e) = add("partido.json", partido_text.as_bytes()) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        for clip in &clips {
            let id = clip["id"].as_str().unwrap_or("");
            let clip_path = out_dir.join("clips").join(format!("{id}.webm"));
            if let Ok(bytes) = std::fs::read(&clip_path) {
                if let Err(e) = add(&format!("clips/{id}.webm"), &bytes) {
                    return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
                }
            }
        }
        if let Err(e) = zw.finish().map_err(|e| e.to_string()) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
    }
    let bytes = cursor.into_inner();
    let filename = format!("partido-{job_id}-acciones.zip");
    let mut res = ([(header::CONTENT_TYPE, "application/zip")], bytes).into_response();
    if let Ok(hv) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        res.headers_mut().insert(header::CONTENT_DISPOSITION, hv);
    }
    res
}
