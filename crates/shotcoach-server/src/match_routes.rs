use axum::extract::{Multipart, Path as AxumPath, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use shotcoach_core::match_pipeline::{process_match, MATCH_STAGE_RANGES};
use std::cell::Cell;
use std::path::{Path as FsPath, PathBuf};

use super::pages::{serve_file, video_media_type};
use super::state::{
    gzip_match_json, json_error, match_out_dir, match_root, match_status_path, match_upload_path,
    new_job_id, read_match_text, set_match_status, stream_field_to_disk, valid_match_job_id,
    AppState, VIDEO_EXTS,
};
pub(crate) fn process_match_job(state: &AppState, job_id: &str) {
    let root = match_root(state);
    let cfg_path = root.join("jobs").join(format!("{job_id}.config.json"));
    let out_dir = match_out_dir(state, job_id);
    let src = match_upload_path(state, job_id);
    let shots_seen = Cell::new(0i64);
    let config: Value = match std::fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
    {
        Some(c) => c,
        None => {
            set_match_status(
                state,
                job_id,
                "error",
                "error",
                0.0,
                "config",
                "config",
                Some(0),
                Some(false),
            );
            return;
        }
    };
    set_match_status(
        state,
        job_id,
        "processing",
        "scan",
        0.0,
        "Iniciando análisis",
        "",
        Some(0),
        Some(true),
    );
    let mut progress = |stage: &str, fraction: f64, detail: &str| {
        let (lo, hi) = MATCH_STAGE_RANGES
            .iter()
            .find(|(id, _, _)| *id == stage)
            .map(|(_, lo, hi)| (*lo, *hi))
            .unwrap_or((0.0, 100.0));
        set_match_status(
            state,
            job_id,
            "processing",
            stage,
            lo + (hi - lo) * fraction,
            detail,
            "",
            Some(shots_seen.get()),
            Some(true),
        );
    };
    let mut on_partial = |dataset: &Value| {
        let meta = &dataset["meta"];
        let shots = meta["shots"].as_i64().unwrap_or(0);
        shots_seen.set(shots);
        set_match_status(
            state,
            job_id,
            "processing",
            "scan",
            meta["progress"].as_f64().unwrap_or(0.0),
            &format!("{shots} tiros detectados"),
            "",
            Some(shots),
            Some(true),
        );
    };
    match process_match(
        &src,
        &out_dir,
        &config,
        Some(&mut progress),
        Some(&mut on_partial),
    ) {
        Ok(dataset) => {
            let shots = dataset["meta"]["shots"].as_i64().unwrap_or(0);
            shots_seen.set(shots);
            set_match_status(
                state,
                job_id,
                "done",
                "write",
                100.0,
                "Análisis completado",
                "",
                Some(shots),
                Some(false),
            );
        }
        Err(e) => {
            let msg = e.to_string();
            set_match_status(
                state,
                job_id,
                "error",
                "error",
                0.0,
                &msg,
                &msg,
                Some(shots_seen.get()),
                Some(false),
            );
        }
    }
    // Storage: the transcoded working copy is a pure intermediate
    // (playback and clip cutting use the upload), and the finished
    // dataset compresses ~7x as gzip. Neither loses data.
    let _ = std::fs::remove_file(out_dir.join("work.mp4"));
    gzip_match_json(&out_dir);
}

pub(crate) async fn match_upload(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    let mut config_text = "{}".to_string();
    let mut saved: Option<(String, PathBuf)> = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            _ => break,
        };
        match field.name() {
            Some("file") => {
                let file_name = field.file_name().unwrap_or("").to_string();
                let ext = FsPath::new(&file_name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{}", e.to_ascii_lowercase()))
                    .unwrap_or_default();
                if !VIDEO_EXTS.contains(&ext.as_str()) {
                    return json_error(
                        StatusCode::BAD_REQUEST,
                        "expected a video file (.mp4/.mov/.m4v)",
                    );
                }
                let mut field = field;
                let job_id = new_job_id();
                let src = match_root(&state)
                    .join("uploads")
                    .join(format!("{job_id}{ext}"));
                if let Err(e) = stream_field_to_disk(&mut field, &src, state.upload_chunk).await {
                    return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
                }
                saved = Some((job_id, src));
            }
            Some("config") => {
                if let Ok(text) = field.text().await {
                    config_text = text;
                }
            }
            _ => {}
        }
    }
    let Some((job_id, src)) = saved else {
        return json_error(
            StatusCode::BAD_REQUEST,
            "expected a video file (.mp4/.mov/.m4v)",
        );
    };
    let cfg: Value = match serde_json::from_str(if config_text.trim().is_empty() {
        "{}"
    } else {
        &config_text
    }) {
        Ok(v) => v,
        Err(_) => {
            let _ = std::fs::remove_file(&src);
            return json_error(StatusCode::BAD_REQUEST, "config must be valid JSON");
        }
    };
    let has_rim = cfg
        .get("rim")
        .map(|r| !r.is_null() && r != &json!({}))
        .unwrap_or(false);
    let paint_len = cfg
        .get("paint")
        .and_then(|p| p.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if !cfg.is_object() || !has_rim || paint_len != 4 {
        let _ = std::fs::remove_file(&src);
        return json_error(
            StatusCode::BAD_REQUEST,
            "Falta la calibración: marca el aro y las 4 esquinas de la pintura",
        );
    }
    let cfg_path = match_root(&state)
        .join("jobs")
        .join(format!("{job_id}.config.json"));
    if let Some(parent) = cfg_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cfg_path, cfg.to_string());
    set_match_status(
        &state,
        &job_id,
        "queued",
        "queued",
        0.0,
        "En cola",
        "",
        Some(0),
        Some(false),
    );
    let st = state.clone();
    let jid = job_id.clone();
    tokio::task::spawn_blocking(move || process_match_job(&st, &jid));
    Json(json!({
        "id": job_id,
        "status_url": format!("/api/match/jobs/{job_id}"),
        "result_url": format!("/api/match/jobs/{job_id}/match.json"),
        "video_url": format!("/api/match/jobs/{job_id}/video"),
    }))
    .into_response()
}

pub(crate) async fn match_job_status(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let path = match_status_path(&state, &job_id);
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(v) => Json(v).into_response(),
            Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "invalid status"),
        },
        Err(_) => json_error(StatusCode::NOT_FOUND, "unknown job"),
    }
}

pub(crate) async fn match_result(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
    req: Request,
) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let out_dir = match_out_dir(&state, &job_id);
    // Compressed at rest (match.json.gz); served decompressed so every
    // client gets plain JSON, not only gzip-aware ones.
    match read_match_text(&out_dir) {
        Some(text) => (
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            text,
        )
            .into_response(),
        None => json_error(StatusCode::NOT_FOUND, "not ready"),
    }
}

pub(crate) async fn match_video(
    State(state): State<AppState>,
    AxumPath(job_id): AxumPath<String>,
    req: Request,
) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let src = match_upload_path(&state, &job_id);
    if !src.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    serve_file(req, src, Some(video_media_type(&ext))).await
}
