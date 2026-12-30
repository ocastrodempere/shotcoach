use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};

use super::state::{atomic_write, json_error, match_root, valid_match_job_id, AppState};
pub(crate) fn mtime_secs(path: &FsPath) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn read_json_file(path: &FsPath) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Library for the home screen: every match analysis stored on disk,
/// newest first. Reads the same status files the status endpoints serve.
pub(crate) async fn list_jobs(State(state): State<AppState>) -> Json<Value> {
    let mut jobs: Vec<Value> = Vec::new();
    let jobs_dir = match_root(&state).join("jobs");
    if let Ok(entries) = std::fs::read_dir(&jobs_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if file_name.ends_with(".config.json") {
                continue;
            }
            let Some(id) = file_name.strip_suffix(".json") else {
                continue;
            };
            if !valid_match_job_id(id) {
                continue;
            }
            let Some(status) = read_json_file(&path) else {
                continue;
            };
            let config = read_json_file(&jobs_dir.join(format!("{id}.config.json")));
            let mut job = json!({
                "id": id,
                "kind": "match",
                "status": status["status"].as_str().unwrap_or("error"),
                "stage": status["stage"].as_str().unwrap_or(""),
                "progress": status["progress"].as_f64().unwrap_or(0.0),
                "detail": status["detail"].as_str().unwrap_or(""),
                "shots": status["shots"].as_i64().unwrap_or(0),
                "title": match_title(config.as_ref()),
                "updated_at": mtime_secs(&path),
                "url": format!("/match?job={id}"),
            });
            if let Some(date) = config
                .as_ref()
                .and_then(|c| c["date"].as_str())
                .filter(|d| !d.is_empty())
            {
                job["date"] = json!(date);
            }
            jobs.push(job);
        }
    }
    jobs.sort_by(|a, b| {
        b["updated_at"]
            .as_u64()
            .unwrap_or(0)
            .cmp(&a["updated_at"].as_u64().unwrap_or(0))
    });
    Json(json!({ "jobs": jobs }))
}

pub(crate) fn match_title(config: Option<&Value>) -> String {
    if let Some(cfg) = config {
        let competition = cfg["competition"].as_str().unwrap_or("").trim();
        if !competition.is_empty() {
            return competition.to_string();
        }
        let home = cfg["teams"]["home"]["name"].as_str().unwrap_or("").trim();
        let away = cfg["teams"]["away"]["name"].as_str().unwrap_or("").trim();
        if !home.is_empty() && !away.is_empty() {
            return format!("{home} vs {away}");
        }
    }
    "Partido".to_string()
}

pub(crate) fn profile_path(state: &AppState) -> PathBuf {
    state.data_dir.as_ref().join("profile.json")
}

/// Onboarding profile shared by every page. Missing file means guest.
pub(crate) async fn get_profile(State(state): State<AppState>) -> Json<Value> {
    Json(read_json_file(&profile_path(&state)).unwrap_or_else(|| json!({})))
}

pub(crate) async fn put_profile(
    State(state): State<AppState>,
    Json(value): Json<Value>,
) -> Response {
    if !value.is_object() {
        return json_error(StatusCode::BAD_REQUEST, "profile must be a JSON object");
    }
    atomic_write(&profile_path(&state), &value.to_string());
    Json(value).into_response()
}
