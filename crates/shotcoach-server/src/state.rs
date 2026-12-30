use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde_json::{json, Value};
use std::io::{Read as _, Write as _};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
pub(crate) const VIDEO_EXTS: [&str; 6] = [".mp4", ".mov", ".m4v", ".webm", ".avi", ".mkv"];
pub(crate) const FRAME_MAX_WIDTH: usize = 1280;
pub(crate) const CLIP_MAX_WIDTH: usize = 960;
pub(crate) const CLIP_PRE_SECONDS: f64 = 2.5;
pub(crate) const CLIP_POST_SECONDS: f64 = 1.5;
pub(crate) const MAX_CLIP_IDS: usize = 60;

pub(crate) const CSV_COLUMNS: [&str; 16] = [
    "id",
    "t",
    "cuarto",
    "reloj",
    "equipo",
    "jugador",
    "resultado",
    "puntos",
    "tipo",
    "zona",
    "distancia_m",
    "xfg",
    "apex_m",
    "angulo_entrada",
    "tiempo_vuelo",
    "tipo_jugada",
];

/// An available desktop update, filled in by the shell's updater check
/// (None in browser mode, where no shell exists).
#[derive(Clone, Debug, serde::Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    pub date: String,
}

#[derive(Clone)]
pub struct AppState {
    pub data_dir: Arc<PathBuf>,
    pub dist_dir: Arc<PathBuf>,
    pub upload_chunk: usize,
    pub clip_lock: Arc<Mutex<()>>,
    pub update_info: Arc<Mutex<Option<UpdateInfo>>>,
    pub update_installer: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl AppState {
    pub fn new(data_dir: impl Into<PathBuf>, dist_dir: impl Into<PathBuf>) -> Self {
        AppState {
            data_dir: Arc::new(data_dir.into()),
            dist_dir: Arc::new(dist_dir.into()),
            upload_chunk: 1024 * 1024,
            clip_lock: Arc::new(Mutex::new(())),
            update_info: Arc::new(Mutex::new(None)),
            update_installer: None,
        }
    }

    pub fn from_env() -> Self {
        let data = std::env::var("SHOTCOACH_DATA").unwrap_or_else(|_| "data".to_string());
        let dist = std::env::var("SHOTCOACH_DIST").unwrap_or_else(|_| "dist".to_string());
        AppState::new(data, dist)
    }
}
pub(crate) fn json_error(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"error": msg}))).into_response()
}

pub(crate) fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub(crate) fn new_job_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

pub(crate) fn valid_match_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn vstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(crate) fn atomic_write(path: &FsPath, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::write(&tmp, text);
    for _ in 0..25 {
        if std::fs::rename(&tmp, path).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = std::fs::write(path, text);
    let _ = std::fs::remove_file(&tmp);
}

pub(crate) async fn stream_field_to_disk(
    field: &mut axum::extract::multipart::Field<'_>,
    dest: &FsPath,
    chunk: usize,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| e.to_string())?;
    let _ = chunk;
    loop {
        match field.chunk().await {
            Ok(Some(bytes)) => {
                if let Err(e) = file.write_all(&bytes).await {
                    let _ = tokio::fs::remove_file(dest).await;
                    return Err(e.to_string());
                }
            }
            Ok(None) => break,
            Err(e) => {
                let _ = tokio::fs::remove_file(dest).await;
                return Err(e.to_string());
            }
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn match_root(state: &AppState) -> PathBuf {
    state.data_dir.join("match")
}

pub(crate) fn match_upload_path(state: &AppState, job_id: &str) -> PathBuf {
    let uploads = match_root(state).join("uploads");
    for ext in VIDEO_EXTS {
        let candidate = uploads.join(format!("{job_id}{ext}"));
        if candidate.exists() {
            return candidate;
        }
    }
    uploads.join(format!("{job_id}.mp4"))
}

pub(crate) fn match_status_path(state: &AppState, job_id: &str) -> PathBuf {
    match_root(state)
        .join("jobs")
        .join(format!("{job_id}.json"))
}

pub(crate) fn match_out_dir(state: &AppState, job_id: &str) -> PathBuf {
    match_root(state).join("results").join(job_id)
}

/// Dataset text for a job: `match.json.gz` at rest, plain `match.json`

pub(crate) fn read_match_text(out_dir: &FsPath) -> Option<String> {
    let gz = out_dir.join("match.json.gz");
    if gz.is_file() {
        let f = std::fs::File::open(&gz).ok()?;
        let mut s = String::new();
        GzDecoder::new(f).read_to_string(&mut s).ok()?;
        return Some(s);
    }
    std::fs::read_to_string(out_dir.join("match.json")).ok()
}

pub(crate) fn gzip_match_json(out_dir: &FsPath) {
    let plain = out_dir.join("match.json");
    if !plain.is_file() {
        return;
    }
    let Ok(bytes) = std::fs::read(&plain) else {
        return;
    };
    let tmp = out_dir.join("match.json.gz.tmp");
    let gz = out_dir.join("match.json.gz");
    let written = (|| -> bool {
        let f = match std::fs::File::create(&tmp) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let mut enc = GzEncoder::new(f, Compression::default());
        if enc.write_all(&bytes).is_err() {
            return false;
        }
        matches!(enc.finish(), Ok(_))
    })();
    if written {
        let _ = std::fs::rename(&tmp, &gz);
        let _ = std::fs::remove_file(&plain);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn set_match_status(
    state: &AppState,
    job_id: &str,
    status: &str,
    stage: &str,
    progress: f64,
    detail: &str,
    error: &str,
    shots: Option<i64>,
    partial: Option<bool>,
) {
    let path = match_status_path(state, job_id);
    let mut payload = json!({
        "id": job_id,
        "status": status,
        "stage": stage,
        "progress": round1(progress),
        "detail": detail,
        "shots": shots.unwrap_or(0),
        "partial": partial.unwrap_or(status == "processing"),
    });
    if !error.is_empty() {
        payload["error"] = json!(error);
    }
    atomic_write(&path, &payload.to_string());
}
