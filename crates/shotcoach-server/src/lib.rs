//! ShotCoach HTTP server: session demo (upload a shooting session, get
//! annotated clips and makes/misses) and match analysis (upload a full match
//! video, get the `shotcoach.match.v1` dataset, clips and ZIP export).

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use shotcoach_core::img::{encode_jpeg, resize, ResizeMode};
use shotcoach_core::match_pipeline::{process_match, MATCH_STAGE_RANGES};
use shotcoach_core::detect::YoloBallDetector;
use shotcoach_core::pipeline::{process_session, BallDetector, Rim};
use shotcoach_core::video::{probe, read_frame_at, VideoReader, VideoWriter};
use std::cell::Cell;
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use tower_http::services::ServeFile;

const VIDEO_EXTS: [&str; 6] = [".mp4", ".mov", ".m4v", ".webm", ".avi", ".mkv"];
const FRAME_MAX_WIDTH: usize = 1280;
const CLIP_MAX_WIDTH: usize = 960;
const CLIP_PRE_SECONDS: f64 = 2.5;
const CLIP_POST_SECONDS: f64 = 1.5;
const MAX_CLIP_IDS: usize = 60;

const CSV_COLUMNS: [&str; 16] = [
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

const DEMO_HTML: &str = r#"<!doctype html><html lang="es"><head><meta name="viewport" content="width=device-width,initial-scale=1">
<title>ShotCoach demo</title><style>body{font-family:system-ui;margin:16px}input,button{font-size:18px;padding:12px}</style></head>
<body><h1>ShotCoach demo</h1>
<p>Sube la grabación completa de una sesión de tiro. El ordenador localiza los tiros,
dibuja la parábola de cada uno y los separa en aciertos y fallos. No es tiempo real.</p>
<form action="/upload" method="post" enctype="multipart/form-data">
<input type="file" name="file" accept="video/*" required><br><br>
<button type="submit">Subir sesión y analizar</button></form>
<p><a href="/match">Análisis de partido: subir un vídeo completo y extraer tiros, zonas, rachas y datos</a></p></body></html>"#;

const MATCH_FALLBACK_HTML: &str = "<!doctype html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>\
<title>ShotCoach</title></head><body style='font-family:system-ui;margin:24px'>\
<h1>ShotCoach: análisis de partido</h1><p>La interfaz de partido no está compilada. \
Ejecuta <code>cargo run --bin shotcoach</code> tras compilar la web y recarga esta página.</p></body></html>";

#[derive(Clone)]
pub struct AppState {
    pub data_dir: Arc<PathBuf>,
    pub dist_dir: Arc<PathBuf>,
    pub rim: Option<String>,
    pub model: Option<String>,
    pub upload_chunk: usize,
    pub clip_lock: Arc<Mutex<()>>,
}

impl AppState {
    pub fn new(data_dir: impl Into<PathBuf>, dist_dir: impl Into<PathBuf>) -> Self {
        AppState {
            data_dir: Arc::new(data_dir.into()),
            dist_dir: Arc::new(dist_dir.into()),
            rim: std::env::var("SHOTCOACH_RIM").ok(),
            model: std::env::var("SHOTCOACH_MODEL").ok(),
            upload_chunk: 1024 * 1024,
            clip_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn from_env() -> Self {
        let data = std::env::var("SHOTCOACH_DATA").unwrap_or_else(|_| "data".to_string());
        let dist = std::env::var("SHOTCOACH_DIST").unwrap_or_else(|_| "dist".to_string());
        AppState::new(data, dist)
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/version", get(version_info))
        .route("/", get(root_redirect))
        .route("/session", get(index))
        .route("/demo", get(demo_page))
        .route("/upload", post(upload_session))
        .route("/api/jobs/{job_id}", get(job_status))
        .route("/results/{job_id}", get(result_page))
        .route("/files/{job_id}/shots/{name}", get(shot_clip))
        .route("/files/{job_id}/manifest.json", get(manifest_file))
        .route("/api/match/upload", post(match_upload))
        .route("/api/match/jobs/{job_id}", get(match_job_status))
        .route("/api/match/jobs/{job_id}/match.json", get(match_result))
        .route("/api/match/jobs/{job_id}/video", get(match_video))
        .route("/api/match/frame", post(match_frame))
        .route("/api/match/jobs/{job_id}/clips", post(match_clips))
        .route("/api/match/jobs/{job_id}/clips/{name}", get(match_clip))
        .route("/api/match/jobs/{job_id}/export.zip", get(match_export))
        .route("/match", get(match_page))
        .route("/match/", get(match_page))
        .fallback(dist_fallback)
        .layer(DefaultBodyLimit::disable())
        .with_state(state)
}

// ── Helpers ─────────────────────────────────────────────────────────────────

fn json_error(code: StatusCode, msg: &str) -> Response {
    (code, Json(json!({"error": msg}))).into_response()
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn new_job_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn valid_session_job_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_match_job_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn vstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn atomic_write(path: &FsPath, text: &str) {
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

async fn stream_field_to_disk(
    field: &mut axum::extract::multipart::Field<'_>,
    dest: &FsPath,
    chunk: usize,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| e.to_string())?;
    }
    let mut file = tokio::fs::File::create(dest).await.map_err(|e| e.to_string())?;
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

async fn serve_file(req: Request, path: PathBuf, content_type: Option<&'static str>) -> Response {
    let svc = ServeFile::new(path);
    match svc.oneshot(req).await {
        Ok(mut res) => {
            if let Some(ct) = content_type {
                res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
            }
            res.into_response()
        }
        Err(e) => match e {},
    }
}

fn video_media_type(ext: &str) -> &'static str {
    match ext {
        ".mp4" | ".m4v" => "video/mp4",
        ".mov" => "video/quicktime",
        ".webm" => "video/webm",
        ".avi" => "video/x-msvideo",
        ".mkv" => "video/x-matroska",
        _ => "video/mp4",
    }
}

fn mime_for(path: &FsPath) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("map") => "application/json",
        _ => "application/octet-stream",
    }
}

// ── Session mode ────────────────────────────────────────────────────────────

fn session_paths(state: &AppState, job_id: &str) -> (PathBuf, PathBuf, PathBuf) {
    let data = state.data_dir.as_ref();
    (
        data.join("uploads").join(format!("{job_id}.mp4")),
        data.join("results").join(job_id),
        data.join("results").join(format!("{job_id}.status.json")),
    )
}

fn set_status(state: &AppState, job_id: &str, status: &str, detail: &str) {
    let (_, _, status_path) = session_paths(state, job_id);
    let payload = json!({"id": job_id, "status": status, "detail": detail});
    atomic_write(&status_path, &payload.to_string());
}

fn process_session_job(state: &AppState, job_id: &str) {
    let (src, job_dir, _) = session_paths(state, job_id);
    set_status(state, job_id, "processing", "");
    let rim = state.rim.as_deref().and_then(Rim::parse);
    let model_path = state
        .model
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(|| state.data_dir.join("models").join("yolov8n.onnx"));
    let mut yolo = if model_path.exists() { YoloBallDetector::new(&model_path, 0.25).ok() } else { None };
    let detector: Option<&mut (dyn BallDetector + 'static)> =
        yolo.as_mut().map(|d| d as &mut (dyn BallDetector + 'static));
    match process_session(&src, &job_dir, rim.as_ref(), 3, 1280, 1280, 0.045, detector) {
        Ok(_) => set_status(state, job_id, "done", ""),
        Err(e) => set_status(state, job_id, "error", &e.to_string()),
    }
}

async fn health() -> Json<Value> {
    Json(json!({"ok": true}))
}

async fn version_info() -> Json<Value> {
    Json(shotcoach_version::info_json())
}

async fn root_redirect() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "/match")]).into_response()
}

async fn index(State(state): State<AppState>) -> Response {
    let html = state.dist_dir.join("index.html");
    if html.is_file() {
        if let Ok(text) = std::fs::read_to_string(&html) {
            return Html(text).into_response();
        }
    }
    Html(DEMO_HTML).into_response()
}

async fn demo_page() -> Html<&'static str> {
    Html(DEMO_HTML)
}

async fn upload_session(State(state): State<AppState>, mut multipart: Multipart) -> Response {
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            _ => break,
        };
        if field.name() != Some("file") {
            continue;
        }
        let file_name = field.file_name().unwrap_or("").to_string();
        let lower = file_name.to_lowercase();
        if !(lower.ends_with(".mp4") || lower.ends_with(".mov") || lower.ends_with(".m4v")) {
            return json_error(StatusCode::BAD_REQUEST, "expected an .mp4/.mov clip");
        }
        let mut field = field;
        let job_id = new_job_id();
        let (src, _, _) = session_paths(&state, &job_id);
        if let Err(e) = stream_field_to_disk(&mut field, &src, state.upload_chunk).await {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        set_status(&state, &job_id, "queued", "");
        let st = state.clone();
        let jid = job_id.clone();
        tokio::task::spawn_blocking(move || process_session_job(&st, &jid));
        return Json(json!({
            "id": job_id,
            "status_url": format!("/api/jobs/{job_id}"),
            "result_url": format!("/results/{job_id}"),
        }))
        .into_response();
    }
    json_error(StatusCode::BAD_REQUEST, "expected an .mp4/.mov clip")
}

async fn job_status(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>) -> Response {
    if !valid_session_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let (_, _, status_path) = session_paths(&state, &job_id);
    match std::fs::read_to_string(&status_path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(v) => Json(v).into_response(),
            Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "invalid status"),
        },
        Err(_) => json_error(StatusCode::NOT_FOUND, "unknown job"),
    }
}

fn section(title: &str, shots: &[&Value], color: &str, job_id: &str) -> String {
    let mut cards = String::new();
    for s in shots {
        let m = &s["metrics"];
        let clip = html_escape(s["clip"].as_str().unwrap_or(""));
        cards.push_str(&format!(
            "<div class=\"card\"><h3>Tiro {} · t={}s</h3>\
<video controls playsinline preload=\"metadata\" src=\"/files/{job_id}/shots/{clip}\"></video>\
<p>Entrada: {}° · arco: y={}px · liberación: ({}, {})</p>\
<p><a href=\"/files/{job_id}/shots/{clip}\" download>Descargar clip</a></p></div>",
            vstr(&s["index"]),
            vstr(&s["start_sec"]),
            vstr(&m["entry_angle_deg"]),
            vstr(&m["arc_peak_y"]),
            vstr(&m["release_x"]),
            vstr(&m["release_y"]),
        ));
    }
    let body = if cards.is_empty() { "<p>Sin tiros en esta categoría.</p>".to_string() } else { cards };
    format!("<section><h2 style=\"color:{color}\">{title} ({})</h2>{body}</section>", shots.len())
}

async fn result_page(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>) -> Response {
    if !valid_session_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let (_, job_dir, status_path) = session_paths(&state, &job_id);
    let manifest_path = job_dir.join("manifest.json");
    let status_text = match std::fs::read_to_string(&status_path) {
        Ok(t) => t,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "unknown job"),
    };
    let status: Value = serde_json::from_str(&status_text).unwrap_or_else(|_| json!({"status": "error"}));
    let status_str = status["status"].as_str().unwrap_or("error");
    if status_str != "done" || !manifest_path.exists() {
        let detail = html_escape(status.get("detail").and_then(|v| v.as_str()).unwrap_or(""));
        let refresh = if status_str == "error" { "" } else { "<meta http-equiv='refresh' content='3'>" };
        let note = if status_str == "error" { "Ha fallado el procesado." } else { "Esta página se actualiza sola." };
        return Html(format!(
            "<!doctype html><html lang='es'><head>{refresh}\
<meta name='viewport' content='width=device-width,initial-scale=1'><title>ShotCoach</title></head>\
<body><h1>Sesión {job_id}</h1><p>Estado: {status_str} {detail}</p><p>{note}</p></body></html>"
        ))
        .into_response();
    }
    let manifest: Value = match std::fs::read_to_string(&manifest_path).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        Some(m) => m,
        None => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "invalid manifest"),
    };
    let shots: Vec<&Value> = manifest["shots"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let makes: Vec<&Value> = shots.iter().copied().filter(|s| s["result"] == "make").collect();
    let misses: Vec<&Value> = shots.iter().copied().filter(|s| s["result"] == "miss").collect();
    let unknown: Vec<&Value> = shots.iter().copied().filter(|s| s["result"] == "unknown").collect();
    let html = format!(
        "<!doctype html><html lang=\"es\"><head><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>ShotCoach — aciertos y fallos</title>\
<style>body{{font-family:system-ui;margin:16px;background:#111;color:#eee}}\
.card{{background:#1e1e1e;border-radius:12px;padding:12px;margin:12px 0}}\
video{{width:100%;border-radius:8px}}a{{color:#7dd3fc}}</style></head>\
<body><h1>ShotCoach demo — resultado de la sesión</h1>\
{}\n{}\n{}\n<p><a href=\"/files/{job_id}/manifest.json\">Descargar manifiesto JSON</a></p>\
</body></html>",
        section("✅ Aciertos", &makes, "#4ade80", &job_id),
        section("❌ Fallos", &misses, "#f87171", &job_id),
        section("Sin clasificar", &unknown, "#fbbf24", &job_id),
    );
    Html(html).into_response()
}

fn valid_shot_file(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("shot-") else { return false };
    let Some(num) = rest.strip_suffix(".mp4") else { return false };
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

async fn shot_clip(
    State(state): State<AppState>,
    AxumPath((job_id, name)): AxumPath<(String, String)>,
    req: Request,
) -> Response {
    if !valid_session_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let (_, job_dir, _) = session_paths(&state, &job_id);
    let clip = job_dir.join("shots").join(&name);
    if !valid_shot_file(&name) || !clip.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    serve_file(req, clip, Some("video/mp4")).await
}

async fn manifest_file(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>, req: Request) -> Response {
    if !valid_session_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let (_, job_dir, _) = session_paths(&state, &job_id);
    let path = job_dir.join("manifest.json");
    if !path.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not ready");
    }
    serve_file(req, path, Some("application/json")).await
}

// ── Match mode ──────────────────────────────────────────────────────────────

fn match_root(state: &AppState) -> PathBuf {
    state.data_dir.join("match")
}

fn match_upload_path(state: &AppState, job_id: &str) -> PathBuf {
    let uploads = match_root(state).join("uploads");
    for ext in VIDEO_EXTS {
        let candidate = uploads.join(format!("{job_id}{ext}"));
        if candidate.exists() {
            return candidate;
        }
    }
    uploads.join(format!("{job_id}.mp4"))
}

fn match_status_path(state: &AppState, job_id: &str) -> PathBuf {
    match_root(state).join("jobs").join(format!("{job_id}.json"))
}

fn match_out_dir(state: &AppState, job_id: &str) -> PathBuf {
    match_root(state).join("results").join(job_id)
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

fn process_match_job(state: &AppState, job_id: &str) {
    let root = match_root(state);
    let cfg_path = root.join("jobs").join(format!("{job_id}.config.json"));
    let out_dir = match_out_dir(state, job_id);
    let src = match_upload_path(state, job_id);
    let shots_seen = Cell::new(0i64);
    let config: Value = match std::fs::read_to_string(&cfg_path).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        Some(c) => c,
        None => {
            set_match_status(state, job_id, "error", "error", 0.0, "config", "config", Some(0), Some(false));
            return;
        }
    };
    set_match_status(state, job_id, "processing", "scan", 0.0, "Iniciando análisis", "", Some(0), Some(true));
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
    match process_match(&src, &out_dir, &config, Some(&mut progress), Some(&mut on_partial)) {
        Ok(dataset) => {
            let shots = dataset["meta"]["shots"].as_i64().unwrap_or(0);
            shots_seen.set(shots);
            set_match_status(state, job_id, "done", "write", 100.0, "Análisis completado", "", Some(shots), Some(false));
        }
        Err(e) => {
            let msg = e.to_string();
            set_match_status(state, job_id, "error", "error", 0.0, &msg, &msg, Some(shots_seen.get()), Some(false));
        }
    }
}

async fn match_upload(State(state): State<AppState>, mut multipart: Multipart) -> Response {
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
                    return json_error(StatusCode::BAD_REQUEST, "expected a video file (.mp4/.mov/.m4v)");
                }
                let mut field = field;
                let job_id = new_job_id();
                let src = match_root(&state).join("uploads").join(format!("{job_id}{ext}"));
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
        return json_error(StatusCode::BAD_REQUEST, "expected a video file (.mp4/.mov/.m4v)");
    };
    let cfg: Value = match serde_json::from_str(if config_text.trim().is_empty() { "{}" } else { &config_text }) {
        Ok(v) => v,
        Err(_) => {
            let _ = std::fs::remove_file(&src);
            return json_error(StatusCode::BAD_REQUEST, "config must be valid JSON");
        }
    };
    let has_rim = cfg.get("rim").map(|r| !r.is_null() && r != &json!({})).unwrap_or(false);
    let paint_len = cfg.get("paint").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0);
    if !cfg.is_object() || !has_rim || paint_len != 4 {
        let _ = std::fs::remove_file(&src);
        return json_error(
            StatusCode::BAD_REQUEST,
            "Falta la calibración: marca el aro y las 4 esquinas de la pintura",
        );
    }
    let cfg_path = match_root(&state).join("jobs").join(format!("{job_id}.config.json"));
    if let Some(parent) = cfg_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&cfg_path, cfg.to_string());
    set_match_status(&state, &job_id, "queued", "queued", 0.0, "En cola", "", Some(0), Some(false));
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

async fn match_job_status(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>) -> Response {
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

async fn match_result(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>, req: Request) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let path = match_out_dir(&state, &job_id).join("match.json");
    if !path.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not ready");
    }
    serve_file(req, path, Some("application/json")).await
}

async fn match_video(State(state): State<AppState>, AxumPath(job_id): AxumPath<String>, req: Request) -> Response {
    if !valid_match_job_id(&job_id) {
        return json_error(StatusCode::NOT_FOUND, "unknown job");
    }
    let src = match_upload_path(&state, &job_id);
    if !src.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let ext = src.extension().and_then(|e| e.to_str()).map(|e| format!(".{}", e.to_ascii_lowercase())).unwrap_or_default();
    serve_file(req, src, Some(video_media_type(&ext))).await
}

async fn match_frame(State(state): State<AppState>, mut multipart: Multipart) -> Response {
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
        let path = std::env::temp_dir().join(format!("shotcoach-frame-{}{}", uuid::Uuid::new_v4().simple(), suffix));
        let mut field = field;
        if let Err(e) = stream_field_to_disk(&mut field, &path, state.upload_chunk).await {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e);
        }
        tmp = Some(path);
        break;
    }
    let Some(tmp) = tmp else {
        return json_error(StatusCode::BAD_REQUEST, "No se pudo leer un fotograma del vídeo");
    };
    let res = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, (StatusCode, String)> {
        let bad = || (StatusCode::BAD_REQUEST, "No se pudo leer un fotograma del vídeo".to_string());
        let info = probe(&tmp).map_err(|_| bad())?;
        let fps = if info.fps > 0.0 { info.fps } else { 25.0 };
        let total = info.frames;
        let target = (0.5 * fps).min((total - 1).max(0) as f64).trunc() as i64;
        let mut frame = read_frame_at(&tmp, target, fps).ok().flatten();
        if frame.is_none() {
            frame = read_frame_at(&tmp, 0, fps).ok().flatten();
        }
        let _ = std::fs::remove_file(&tmp);
        let Some(frame) = frame else { return Err(bad()) };
        let frame = if frame.width > FRAME_MAX_WIDTH {
            let new_h = ((frame.height as f64 * FRAME_MAX_WIDTH as f64 / frame.width as f64).round() as usize).max(1);
            resize(&frame, FRAME_MAX_WIDTH, new_h, ResizeMode::Area)
        } else {
            frame
        };
        encode_jpeg(&frame, 88)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "No se pudo codificar el fotograma".to_string()))
    })
    .await;
    match res {
        Ok(Ok(bytes)) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        Ok(Err((code, msg))) => json_error(code, &msg),
        Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "No se pudo codificar el fotograma"),
    }
}

fn clip_bounds(ev: &Value, duration: f64) -> (f64, f64) {
    let t = ev["t"].as_f64().unwrap_or(0.0);
    let t_end = ev.get("tEnd").and_then(|v| v.as_f64()).unwrap_or(t + 1.5);
    let start = (t - CLIP_PRE_SECONDS).max(0.0);
    let mut end = t_end + CLIP_POST_SECONDS;
    if duration > 0.0 {
        end = end.min(duration);
    }
    if end <= start {
        end = if duration > 0.0 { (start + 0.1).min(duration) } else { start + 0.1 };
    }
    (round2(start), round2(end))
}

fn cut_clip(src: &FsPath, dest: &FsPath, start: f64, end: f64, fps: f64, src_w: usize, src_h: usize) -> Result<(), String> {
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
    let mut reader = VideoReader::open_range(src, start_frame, end_frame, fps).map_err(|e| e.to_string())?;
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

fn ensure_clips(
    state: &AppState,
    job_id: &str,
    out_dir: &FsPath,
    src: &FsPath,
    dataset: &Value,
    events: &[Value],
) -> Result<Vec<Value>, String> {
    let clips_dir = out_dir.join("clips");
    std::fs::create_dir_all(&clips_dir).map_err(|e| e.to_string())?;
    let duration = dataset["meta"]["video"]["durationS"].as_f64().unwrap_or(0.0);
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
        let exists = clip_path.is_file() && std::fs::metadata(&clip_path).map(|m| m.len() > 0).unwrap_or(false);
        if !exists {
            pending.push((clip_path, start, end));
        }
    }
    if pending.is_empty() {
        return Ok(result);
    }
    let _guard = state.clip_lock.lock().map_err(|_| "clip lock poisoned".to_string())?;
    pending.retain(|(p, _, _)| !(p.is_file() && std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)));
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

fn load_done_match(state: &AppState, job_id: &str) -> Result<(Value, PathBuf, PathBuf), Response> {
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
    let match_path = out_dir.join("match.json");
    if !match_path.is_file() {
        return Err(json_error(StatusCode::NOT_FOUND, "not ready"));
    }
    let dataset: Value = std::fs::read_to_string(&match_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| json_error(StatusCode::INTERNAL_SERVER_ERROR, "invalid match.json"))?;
    let src = match_upload_path(state, job_id);
    Ok((dataset, out_dir, src))
}

async fn match_clips(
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
        Some(arr) if arr.iter().all(|i| i.is_string()) => arr.iter().map(|i| i.as_str().unwrap().to_string()).collect(),
        _ => return json_error(StatusCode::BAD_REQUEST, "ids must be a list of shot ids"),
    };
    if ids.len() > MAX_CLIP_IDS {
        return json_error(StatusCode::BAD_REQUEST, &format!("too many ids (max {MAX_CLIP_IDS})"));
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
    let selected: Vec<Value> = unique_ids.iter().map(|id| events_by_id[id].clone()).collect();
    let st = state.clone();
    let jid = job_id.clone();
    let res = tokio::task::spawn_blocking(move || ensure_clips(&st, &jid, &out_dir, &src, &dataset, &selected)).await;
    match res {
        Ok(Ok(clips)) => Json(json!({"clips": clips})).into_response(),
        Ok(Err(e)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(_) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "clip task failed"),
    }
}

fn valid_clip_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".webm") else { return false };
    !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn match_clip(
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

fn format_clock(clock_sec: f64) -> String {
    let s = clock_sec.max(0.0) as i64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn zone_label(zone: &str) -> &str {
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

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn acciones_csv(dataset: &Value, events: &[Value]) -> String {
    let match_obj = &dataset["match"];
    let teams = &match_obj["teams"];
    let mut names: HashMap<String, String> = HashMap::new();
    for side in ["home", "away"] {
        if let Some(roster) = teams[side]["roster"].as_array() {
            for p in roster {
                if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
                    let name = p.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(id);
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
        let player_name = names.get(player_id).cloned().unwrap_or_else(|| player_id.to_string());
        let parabola = &ev["parabola"];
        let zone = ev.get("zone").and_then(|v| v.as_str()).unwrap_or("");
        let row = [
            vstr(&ev["id"]),
            vstr(&ev["t"]),
            vstr(&ev["q"]),
            format_clock(ev.get("clock").and_then(|v| v.as_f64()).unwrap_or(0.0)),
            team_name,
            player_name,
            if ev.get("outcome").and_then(|v| v.as_str()) == Some("made") { "anotado".to_string() } else { "fallado".to_string() },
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

async fn match_export(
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
        .map(|a| a.iter().filter(|ev| ev.get("id").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false)).cloned().collect())
        .unwrap_or_default();
    let selected: Vec<Value> = match params.get("ids").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(ids_raw) => {
            let wanted: Vec<String> = ids_raw.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let by_id: HashMap<&str, &Value> = all_events
                .iter()
                .filter_map(|ev| ev.get("id").and_then(|v| v.as_str()).map(|id| (id, ev)))
                .collect();
            for id in &wanted {
                if !by_id.contains_key(id.as_str()) {
                    return json_error(StatusCode::NOT_FOUND, &format!("unknown shot id: {id}"));
                }
            }
            let wanted_set: std::collections::HashSet<&str> = wanted.iter().map(|s| s.as_str()).collect();
            all_events
                .iter()
                .filter(|ev| ev.get("id").and_then(|v| v.as_str()).map(|id| wanted_set.contains(id)).unwrap_or(false))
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
    let match_path = out_dir.join("match.json");
    let partido_text = std::fs::read_to_string(&match_path).unwrap_or_default();
    let csv = acciones_csv(&dataset, &selected);
    let acciones_text = serde_json::to_string_pretty(&acciones).unwrap_or_default();
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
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

async fn match_page(State(state): State<AppState>) -> Response {
    let html = state.dist_dir.join("match.html");
    if html.is_file() {
        if let Ok(text) = std::fs::read_to_string(&html) {
            return Html(text).into_response();
        }
    }
    Html(MATCH_FALLBACK_HTML).into_response()
}

async fn dist_fallback(State(state): State<AppState>, method: Method, req: Request) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let path = req.uri().path().trim_start_matches('/').to_string();
    if path.is_empty() || path.contains("..") || path.contains('\\') {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let target = state.dist_dir.join(&path);
    if !target.is_file() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let mime = mime_for(&target);
    serve_file(req, target, Some(mime)).await
}

/// Run the server on `HOST`/`PORT` (defaults `0.0.0.0:8000`).
pub async fn serve(state: AppState) -> anyhow::Result<()> {
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8000);
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!("ShotCoach listening on http://{addr}");
    axum::serve(listener, app(state)).await?;
    Ok(())
}
