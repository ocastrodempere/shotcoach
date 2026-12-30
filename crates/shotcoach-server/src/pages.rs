use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::path::{Path as FsPath, PathBuf};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use super::state::{json_error, AppState};
pub(crate) const MATCH_FALLBACK_HTML: &str = "<!doctype html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>\
<title>ShotCoach</title></head><body style='font-family:system-ui;margin:24px'>\
<h1>ShotCoach: análisis de partido</h1><p>La interfaz de partido no está compilada. \
Ejecuta <code>cargo run --bin shotcoach</code> tras compilar la web y recarga esta página.</p></body></html>";

pub(crate) const HOME_FALLBACK_HTML: &str = "<!doctype html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>\
<title>ShotCoach</title></head><body style='font-family:system-ui;margin:24px;background:#05080f;color:#eef2f8'>\
<h1>ShotCoach</h1><p>La pantalla de inicio no está compilada. Ejecuta <code>bash scripts/build.sh</code> y recarga.</p>\
<p><a style='color:#f59e0b' href='/match'>Analizar un partido</a></p></body></html>";

pub(crate) async fn serve_file(
    req: Request,
    path: PathBuf,
    content_type: Option<&'static str>,
) -> Response {
    let svc = ServeFile::new(path);
    match svc.oneshot(req).await {
        Ok(mut res) => {
            if let Some(ct) = content_type {
                res.headers_mut()
                    .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
            }
            res.into_response()
        }
        Err(e) => match e {},
    }
}

pub(crate) fn video_media_type(ext: &str) -> &'static str {
    match ext {
        ".mp4" | ".m4v" => "video/mp4",
        ".mov" => "video/quicktime",
        ".webm" => "video/webm",
        ".avi" => "video/x-msvideo",
        ".mkv" => "video/x-matroska",
        _ => "video/mp4",
    }
}

pub(crate) fn mime_for(path: &FsPath) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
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

pub(crate) async fn health() -> Json<Value> {
    Json(json!({"ok": true}))
}

pub(crate) async fn version_info() -> Json<Value> {
    Json(shotcoach_version::info_json())
}

pub(crate) async fn home_page(State(state): State<AppState>) -> Response {
    let html = state.dist_dir.join("home.html");
    if html.is_file() {
        if let Ok(text) = std::fs::read_to_string(&html) {
            return Html(text).into_response();
        }
    }
    Html(HOME_FALLBACK_HTML).into_response()
}

pub(crate) async fn match_page(State(state): State<AppState>) -> Response {
    let html = state.dist_dir.join("match.html");
    if html.is_file() {
        if let Ok(text) = std::fs::read_to_string(&html) {
            return Html(text).into_response();
        }
    }
    Html(MATCH_FALLBACK_HTML).into_response()
}

pub(crate) async fn dist_fallback(
    State(state): State<AppState>,
    method: Method,
    req: Request,
) -> Response {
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
