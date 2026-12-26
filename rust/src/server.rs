//! Local HTTP server: match upload, job status, match.json, video (Range),
//! calibration frames, clips, ZIP export and the built web app.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::config::MatchConfig;
use crate::pipeline::{process_match, Observer};
use crate::video;

pub struct AppState {
    pub data_dir: PathBuf,
    pub dist_dir: PathBuf,
}

impl AppState {
    fn match_root(&self) -> PathBuf {
        self.data_dir.join("match")
    }
    fn uploads_dir(&self) -> PathBuf {
        self.match_root().join("uploads")
    }
    fn jobs_dir(&self) -> PathBuf {
        self.match_root().join("jobs")
    }
    fn results_dir(&self) -> PathBuf {
        self.match_root().join("results")
    }
    fn out_dir(&self, job_id: &str) -> PathBuf {
        self.results_dir().join(job_id)
    }
    fn status_path(&self, job_id: &str) -> PathBuf {
        self.jobs_dir().join(format!("{job_id}.json"))
    }
    fn config_path(&self, job_id: &str) -> PathBuf {
        self.jobs_dir().join(format!("{job_id}.config.json"))
    }
    fn find_upload(&self, job_id: &str) -> Option<PathBuf> {
        for ext in [".mp4", ".mov", ".m4v", ".webm", ".avi", ".mkv"] {
            let p = self.uploads_dir().join(format!("{job_id}{ext}"));
            if p.exists() {
                return Some(p);
            }
        }
        Some(self.uploads_dir().join(format!("{job_id}.mp4")))
    }
}

static STATUS_LOCK: Mutex<()> = Mutex::new(());

fn write_json_atomic(path: &Path, payload: &Value) {
    let text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    let _guard = STATUS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::write(&tmp, text.as_bytes()).is_ok() {
        for _ in 0..25 {
            if std::fs::rename(&tmp, path).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = std::fs::write(path, text.as_bytes());
    let _ = std::fs::remove_file(&tmp);
}

#[allow(clippy::too_many_arguments)]
fn set_status(
    state: &AppState,
    job_id: &str,
    status: &str,
    stage: &str,
    progress: f64,
    detail: &str,
    error: &str,
    shots: i64,
    partial: bool,
) {
    let mut payload = serde_json::Map::new();
    payload.insert("id".into(), json!(job_id));
    payload.insert("status".into(), json!(status));
    payload.insert("stage".into(), json!(stage));
    payload.insert("progress".into(), json!((progress * 10.0).round() / 10.0));
    payload.insert("detail".into(), json!(detail));
    payload.insert("shots".into(), json!(shots));
    payload.insert("partial".into(), json!(partial));
    if !error.is_empty() {
        payload.insert("error".into(), json!(error));
    }
    write_json_atomic(&state.status_path(job_id), &Value::Object(payload));
}

struct JobObserver {
    state: Arc<AppState>,
    job_id: String,
    shots_seen: i64,
}

impl Observer for JobObserver {
    fn progress(&mut self, stage: &str, fraction: f64, detail: &str) {
        let lo_hi = crate::dataset::STAGE_RANGES.iter().find(|(s, _, _)| *s == stage).map(|(_, a, b)| (*a, *b)).unwrap_or((0.0, 100.0));
        let global = lo_hi.0 + (lo_hi.1 - lo_hi.0) * fraction.clamp(0.0, 1.0);
        set_status(&self.state, &self.job_id, "processing", stage, global, detail, "", self.shots_seen, true);
    }
    fn partial(&mut self, dataset: &Value) {
        let meta = &dataset["meta"];
        self.shots_seen = meta["shots"].as_i64().unwrap_or(self.shots_seen);
        let progress = meta["progress"].as_f64().unwrap_or(0.0);
        set_status(
            &self.state,
            &self.job_id,
            "processing",
            "scan",
            progress,
            &format!("{} tiros detectados", self.shots_seen),
            "",
            self.shots_seen,
            true,
        );
    }
}

fn process_job(state: Arc<AppState>, job_id: String) {
    let src = state.find_upload(&job_id).unwrap_or_else(|| state.uploads_dir().join(format!("{job_id}.mp4")));
    let out_dir = state.out_dir(&job_id);
    let cfg_text = std::fs::read_to_string(state.config_path(&job_id)).unwrap_or_else(|_| "{}".to_string());
    let config: MatchConfig = match serde_json::from_str(&cfg_text) {
        Ok(c) => c,
        Err(e) => {
            set_status(&state, &job_id, "error", "error", 0.0, &format!("Configuración inválida: {e}"), &format!("Configuración inválida: {e}"), 0, false);
            return;
        }
    };
    set_status(&state, &job_id, "processing", "scan", 0.0, "Iniciando análisis", "", 0, true);
    let mut obs = JobObserver { state: state.clone(), job_id: job_id.clone(), shots_seen: 0 };
    match process_match(&src, &out_dir, &config, Some(&mut obs)) {
        Ok(ds) => {
            let shots = ds["meta"]["shots"].as_i64().unwrap_or(0);
            set_status(&state, &job_id, "done", "write", 100.0, "Análisis completado", "", shots, false);
        }
        Err(e) => {
            let msg = e.to_string();
            set_status(&state, &job_id, "error", "error", 0.0, &msg, &msg, obs.shots_seen, false);
        }
    }
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error": message}))).into_response()
}

fn video_media_type(ext: &str) -> &'static str {
    match ext {
        ".mov" => "video/quicktime",
        ".webm" => "video/webm",
        ".avi" => "video/x-msvideo",
        ".mkv" => "video/x-matroska",
        _ => "video/mp4",
    }
}

// ── Multipart streaming ──────────────────────────────────────────────────────
const UPLOAD_CHUNK: usize = 1024 * 1024;

struct MultipartSink {
    fields: HashMap<String, Vec<u8>>,
    file: Option<(String, PathBuf)>,
}

enum PartSink {
    File { writer: std::io::BufWriter<std::fs::File>, filename: String, path: PathBuf },
    Field { name: String, data: Vec<u8> },
}

struct MultipartParser {
    delim: Vec<u8>, // "--boundary"
    buf: Vec<u8>,
    state: u8, // 0 preamble, 1 headers, 2 body, 3 done
    sink: Option<PartSink>,
    fields: HashMap<String, Vec<u8>>,
    file: Option<(String, PathBuf)>,
    file_path: Box<dyn Fn(&str) -> PathBuf + Send>,
    error: Option<String>,
}

impl MultipartParser {
    fn new(boundary: &str, file_path: Box<dyn Fn(&str) -> PathBuf + Send>) -> Self {
        MultipartParser {
            delim: format!("--{boundary}").into_bytes(),
            buf: Vec::new(),
            state: 0,
            sink: None,
            fields: HashMap::new(),
            file: None,
            file_path,
            error: None,
        }
    }

    fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
        if needle.is_empty() || hay.len() < needle.len() {
            return None;
        }
        (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
    }

    fn flush_sink(&mut self) {
        if let Some(sink) = self.sink.take() {
            match sink {
                PartSink::File { mut writer, filename, path } => {
                    use std::io::Write;
                    let _ = writer.flush();
                    drop(writer);
                    self.file = Some((filename, path));
                }
                PartSink::Field { name, data } => {
                    self.fields.insert(name, data);
                }
            }
        }
    }

    fn feed(&mut self, data: &[u8]) {
        if self.error.is_some() || self.state == 3 {
            return;
        }
        self.buf.extend_from_slice(data);
        loop {
            match self.state {
                0 => {
                    // preamble until first boundary
                    let Some(pos) = Self::find(&self.buf, &self.delim, 0) else {
                        // keep only the tail that could hold a partial delimiter
                        let keep = self.delim.len();
                        if self.buf.len() > keep {
                            let cut = self.buf.len() - keep;
                            self.buf.drain(..cut);
                        }
                        return;
                    };
                    self.buf.drain(..pos + self.delim.len());
                    if self.buf.len() < 2 {
                        return;
                    }
                    if &self.buf[..2] == b"--" {
                        self.state = 3;
                        return;
                    }
                    if &self.buf[..2] != b"\r\n" {
                        self.error = Some("multipart: delimitador inválido".into());
                        return;
                    }
                    self.buf.drain(..2);
                    self.state = 1;
                }
                1 => {
                    let Some(pos) = Self::find(&self.buf, b"\r\n\r\n", 0) else {
                        if self.buf.len() > 16384 {
                            self.error = Some("multipart: cabeceras demasiado largas".into());
                        }
                        return;
                    };
                    let headers = String::from_utf8_lossy(&self.buf[..pos]).to_string();
                    self.buf.drain(..pos + 4);
                    let mut name = String::new();
                    let mut filename: Option<String> = None;
                    for line in headers.split("\r\n") {
                        let lower = line.to_lowercase();
                        if lower.starts_with("content-disposition:") {
                            for piece in line.split(';') {
                                let p = piece.trim();
                                if let Some(rest) = p.strip_prefix("name=") {
                                    name = rest.trim_matches('"').to_string();
                                } else if let Some(rest) = p.strip_prefix("filename=") {
                                    filename = Some(rest.trim_matches('"').to_string());
                                }
                            }
                        }
                    }
                    if let Some(fname) = filename {
                        let path = (self.file_path)(&fname);
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        match std::fs::File::create(&path) {
                            Ok(f) => {
                                self.sink = Some(PartSink::File {
                                    writer: std::io::BufWriter::with_capacity(UPLOAD_CHUNK, f),
                                    filename: fname,
                                    path,
                                });
                            }
                            Err(e) => {
                                self.error = Some(format!("No se pudo crear el archivo: {e}"));
                                return;
                            }
                        }
                    } else {
                        self.sink = Some(PartSink::Field { name, data: Vec::new() });
                    }
                    self.state = 2;
                }
                2 => {
                    // look for CRLF + delimiter
                    let mut needle = Vec::with_capacity(self.delim.len() + 2);
                    needle.extend_from_slice(b"\r\n");
                    needle.extend_from_slice(&self.delim);
                    if let Some(pos) = Self::find(&self.buf, &needle, 0) {
                        // write data before boundary
                        let chunk: Vec<u8> = self.buf[..pos].to_vec();
                        self.write_chunk(&chunk);
                        self.buf.drain(..pos + needle.len());
                        if self.buf.len() < 2 {
                            return; // wait for the trailing CRLF / --
                        }
                        if &self.buf[..2] == b"--" {
                            self.state = 3;
                            self.flush_sink();
                            return;
                        }
                        if &self.buf[..2] == b"\r\n" {
                            self.buf.drain(..2);
                            self.flush_sink();
                            self.state = 1;
                            continue;
                        }
                        // tolerate missing CRLF
                        self.flush_sink();
                        self.state = 1;
                    } else {
                        let keep = needle.len() + 1;
                        if self.buf.len() > keep {
                            let cut = self.buf.len() - keep;
                            let chunk: Vec<u8> = self.buf[..cut].to_vec();
                            self.buf.drain(..cut);
                            self.write_chunk(&chunk);
                        }
                        return;
                    }
                }
                _ => return,
            }
        }
    }

    fn write_chunk(&mut self, data: &[u8]) {
        match &mut self.sink {
            Some(PartSink::File { writer, .. }) => {
                use std::io::Write;
                if writer.write_all(data).is_err() {
                    self.error = Some("No se pudo escribir el vídeo en disco".into());
                }
            }
            Some(PartSink::Field { data: buf, .. }) => {
                buf.extend_from_slice(data);
                if buf.len() > 8 * 1024 * 1024 {
                    self.error = Some("multipart: campo demasiado grande".into());
                }
            }
            None => {}
        }
    }

    fn finish(mut self) -> Result<MultipartSink, String> {
        self.flush_sink();
        if let Some(e) = self.error {
            return Err(e);
        }
        Ok(MultipartSink { fields: self.fields, file: self.file })
    }
}

fn boundary_from_headers(headers: &HeaderMap) -> Result<String, String> {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "Falta Content-Type".to_string())?;
    for piece in ct.split(';') {
        let p = piece.trim();
        if let Some(rest) = p.strip_prefix("boundary=") {
            return Ok(rest.trim_matches('"').to_string());
        }
    }
    Err("Content-Type sin boundary".into())
}

async fn receive_multipart(
    headers: &HeaderMap,
    body: Body,
    file_path: Box<dyn Fn(&str) -> PathBuf + Send>,
) -> Result<MultipartSink, String> {
    let boundary = boundary_from_headers(headers)?;
    let mut parser = MultipartParser::new(&boundary, file_path);
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let data = chunk.map_err(|e| format!("Error leyendo el cuerpo: {e}"))?;
        parser.feed(&data);
        if parser.error.is_some() {
            break;
        }
    }
    parser.finish()
}

// ── Handlers ─────────────────────────────────────────────────────────────────
async fn health() -> impl IntoResponse {
    Json(json!({"ok": true}))
}

async fn index() -> Response {
    let mut res = StatusCode::FOUND.into_response();
    res.headers_mut().insert(header::LOCATION, header::HeaderValue::from_static("/match"));
    res
}

async fn match_page(State(state): State<Arc<AppState>>) -> Response {
    let html = state.dist_dir.join("match.html");
    if let Ok(text) = std::fs::read_to_string(&html) {
        return ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], text).into_response();
    }
    let fallback = "<!doctype html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'><title>ShotCoach</title></head><body style='font-family:system-ui;margin:24px'><h1>ShotCoach: análisis de partido</h1><p>La interfaz de partido no está compilada. Ejecuta <code>npm run build</code> en la raíz del repositorio y recarga esta página.</p></body></html>";
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], fallback).into_response()
}

fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let decoded = percent_encoding::percent_decode_str(rel).decode_utf8().ok()?.to_string();
    if decoded.is_empty() || decoded.starts_with('/') {
        return None;
    }
    for part in decoded.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return None;
        }
    }
    let p = base.join(&decoded);
    if p.is_file() { Some(p) } else { None }
}

async fn dist_file(State(state): State<Arc<AppState>>, folder: &str, rel: &str) -> Response {
    let Some(path) = safe_join(&state.dist_dir.join(folder), rel) else {
        return json_error(StatusCode::NOT_FOUND, "not found");
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream().to_string();
    let mime = if path.extension().and_then(|e| e.to_str()) == Some("woff2") { "font/woff2".to_string() } else { mime };
    match std::fs::read(&path) {
        Ok(bytes) => ([(header::CONTENT_TYPE, mime)], bytes).into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn assets(State(state): State<Arc<AppState>>, AxumPath(path): AxumPath<String>) -> Response {
    dist_file(State(state), "assets", &path).await
}
async fn fonts(State(state): State<Arc<AppState>>, AxumPath(path): AxumPath<String>) -> Response {
    dist_file(State(state), "fonts", &path).await
}
async fn brand(State(state): State<Arc<AppState>>, AxumPath(path): AxumPath<String>) -> Response {
    dist_file(State(state), "brand", &path).await
}
async fn sample(State(state): State<Arc<AppState>>, AxumPath(path): AxumPath<String>) -> Response {
    dist_file(State(state), "sample", &path).await
}

async fn match_upload(State(state): State<Arc<AppState>>, headers: HeaderMap, body: Body) -> Response {
    let uploads = state.uploads_dir();
    let _ = std::fs::create_dir_all(&uploads);
    let uploads_dir = uploads.clone();
    let path_fn = move |fname: &str| -> PathBuf {
        let ext = Path::new(fname).extension().and_then(|e| e.to_str()).map(|e| format!(".{}", e.to_lowercase())).unwrap_or_else(|| ".mp4".to_string());
        uploads_dir.join(format!("__pending__{}{ext}", uuid::Uuid::new_v4().simple()))
    };
    let parts = match receive_multipart(&headers, body, Box::new(path_fn)).await {
        Ok(p) => p,
        Err(e) => return json_error(StatusCode::BAD_REQUEST, &e),
    };
    let Some((filename, pending_path)) = parts.file else {
        return json_error(StatusCode::BAD_REQUEST, "expected a video file");
    };
    let ext = Path::new(&filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_lowercase()))
        .unwrap_or_default();
    if !["mp4", "mov", "m4v", "webm", "avi", "mkv"].contains(&ext.trim_start_matches('.')) {
        let _ = std::fs::remove_file(&pending_path);
        return json_error(StatusCode::BAD_REQUEST, "expected a video file (.mp4/.mov/.m4v)");
    }
    let cfg_text = parts.fields.get("config").map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_else(|| "{}".to_string());
    let cfg_value: Value = match serde_json::from_str(&cfg_text) {
        Ok(v) => v,
        Err(_) => {
            let _ = std::fs::remove_file(&pending_path);
            return json_error(StatusCode::BAD_REQUEST, "config must be valid JSON");
        }
    };
    if cfg_value.get("rim").map(|v| v.is_null()).unwrap_or(true) || cfg_value.get("paint").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0) != 4 {
        let _ = std::fs::remove_file(&pending_path);
        return json_error(StatusCode::BAD_REQUEST, "Falta la calibración: marca el aro y las 4 esquinas de la pintura");
    }
    let job_id = &uuid::Uuid::new_v4().simple().to_string()[..12];
    let _ = std::fs::create_dir_all(state.jobs_dir());
    let final_path = state.uploads_dir().join(format!("{job_id}{ext}"));
    if let Err(e) = std::fs::rename(&pending_path, &final_path) {
        let _ = std::fs::remove_file(&pending_path);
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, &format!("No se pudo guardar el vídeo: {e}"));
    }
    let _ = std::fs::write(state.config_path(job_id), cfg_text.as_bytes());
    set_status(&state, job_id, "queued", "queued", 0.0, "En cola", "", 0, false);
    let st = state.clone();
    let jid = job_id.to_string();
    tokio::task::spawn_blocking(move || process_job(st, jid));
    Json(json!({
        "id": job_id,
        "status_url": format!("/api/match/jobs/{job_id}"),
        "result_url": format!("/api/match/jobs/{job_id}/match.json"),
        "video_url": format!("/api/match/jobs/{job_id}/video"),
    }))
    .into_response()
}

async fn match_job_status(State(state): State<Arc<AppState>>, AxumPath(job_id): AxumPath<String>) -> Response {
    let path = state.status_path(&job_id);
    match std::fs::read_to_string(&path) {
        Ok(text) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, "unknown job"),
    }
}

async fn match_result(State(state): State<Arc<AppState>>, AxumPath(job_id): AxumPath<String>) -> Response {
    let path = state.out_dir(&job_id).join("match.json");
    match std::fs::read_to_string(&path) {
        Ok(text) => ([(header::CONTENT_TYPE, "application/json")], text).into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, "not ready"),
    }
}

fn file_stream(file: tokio::fs::File, len: u64) -> Body {
    let stream = futures_util::stream::unfold(Some((file, len)), |state| async move {
        let (mut file, remaining) = state?;
        if remaining == 0 {
            return None;
        }
        let to_read = remaining.min(256 * 1024) as usize;
        let mut buf = vec![0u8; to_read];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                let rem = remaining - n as u64;
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), if rem > 0 { Some((file, rem)) } else { None }))
            }
            Err(e) => Some((Err(e), None)),
        }
    });
    Body::from_stream(stream)
}

async fn serve_video_with_range(path: &Path, media_type: &str, headers: &HeaderMap) -> Response {
    let Ok(meta) = tokio::fs::metadata(path).await else {
        return json_error(StatusCode::NOT_FOUND, "not found");
    };
    let size = meta.len();
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return json_error(StatusCode::NOT_FOUND, "not found"),
    };
    let range_header = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    if let Some(r) = range_header {
        if let Some(spec) = r.strip_prefix("bytes=") {
            let (a, b) = spec.split_once('-').unwrap_or((spec, ""));
            let start: u64 = a.trim().parse().unwrap_or(0);
            let end: u64 = if b.trim().is_empty() { size.saturating_sub(1) } else { b.trim().parse::<u64>().unwrap_or(size - 1).min(size.saturating_sub(1)) };
            if start > end || start >= size {
                let mut res = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
                res.headers_mut().insert(header::CONTENT_RANGE, format!("bytes */{size}").parse().unwrap());
                return res;
            }
            let len = end - start + 1;
            if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                return json_error(StatusCode::INTERNAL_SERVER_ERROR, "read error");
            }
            let body = file_stream(file, len);
            let mut res = StatusCode::PARTIAL_CONTENT.into_response();
            res.headers_mut().insert(header::CONTENT_TYPE, media_type.parse().unwrap());
            res.headers_mut().insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
            res.headers_mut().insert(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}").parse().unwrap());
            res.headers_mut().insert(header::CONTENT_LENGTH, len.to_string().parse().unwrap());
            *res.body_mut() = body;
            return res;
        }
    }
    if file.seek(std::io::SeekFrom::Start(0)).await.is_err() {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "read error");
    }
    let body = file_stream(file, size);
    let mut res = StatusCode::OK.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, media_type.parse().unwrap());
    res.headers_mut().insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
    res.headers_mut().insert(header::CONTENT_LENGTH, size.to_string().parse().unwrap());
    *res.body_mut() = body;
    res
}

async fn match_video(State(state): State<Arc<AppState>>, AxumPath(job_id): AxumPath<String>, headers: HeaderMap) -> Response {
    let Some(src) = state.find_upload(&job_id) else {
        return json_error(StatusCode::NOT_FOUND, "not found");
    };
    if !src.exists() {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let ext = src.extension().and_then(|e| e.to_str()).map(|e| format!(".{}", e.to_lowercase())).unwrap_or_else(|| ".mp4".to_string());
    serve_video_with_range(&src, video_media_type(&ext), &headers).await
}

async fn match_frame(State(_state): State<Arc<AppState>>, headers: HeaderMap, body: Body) -> Response {
    let tmp_dir = std::env::temp_dir();
    let path_fn = move |fname: &str| -> PathBuf {
        let ext = Path::new(fname).extension().and_then(|e| e.to_str()).map(|e| format!(".{}", e)).unwrap_or_else(|| ".mp4".to_string());
        tmp_dir.join(format!("sc-frame-{}{}", uuid::Uuid::new_v4().simple(), ext))
    };
    let parts = match receive_multipart(&headers, body, Box::new(path_fn)).await {
        Ok(p) => p,
        Err(e) => return json_error(StatusCode::BAD_REQUEST, &e),
    };
    let Some((_fname, path)) = parts.file else {
        return json_error(StatusCode::BAD_REQUEST, "expected a video file");
    };
    let probe = match video::probe(&path) {
        Ok(i) => i,
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return json_error(StatusCode::BAD_REQUEST, "No se pudo leer un fotograma del vídeo");
        }
    };
    let fps = if probe.fps > 0.0 { probe.fps } else { 25.0 };
    let target = (0.5 * fps).min((probe.frames.max(1) - 1) as f64).max(0.0);
    let t_sec = target / fps;
    let res = tokio::task::spawn_blocking(move || {
        let out = video::extract_frame_jpeg(&path, t_sec, 1280);
        let _ = std::fs::remove_file(&path);
        out
    })
    .await;
    match res {
        Ok(Ok(bytes)) => ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response(),
        _ => json_error(StatusCode::BAD_REQUEST, "No se pudo leer un fotograma del vídeo"),
    }
}

// ── Clips, CSV and ZIP export ────────────────────────────────────────────────
const CLIP_MAX_WIDTH: u32 = 960;
const CLIP_PRE_SECONDS: f64 = 2.5;
const CLIP_POST_SECONDS: f64 = 1.5;
const MAX_CLIP_IDS: usize = 60;

static CLIP_LOCK: Mutex<()> = Mutex::new(());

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
    (((start * 100.0).round()) / 100.0, ((end * 100.0).round()) / 100.0)
}

fn ensure_clips(job_id: &str, out_dir: &Path, src: &Path, dataset: &Value, events: &[Value]) -> Result<Vec<Value>, String> {
    let clips_dir = out_dir.join("clips");
    let _ = std::fs::create_dir_all(&clips_dir);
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
            "durationS": (((end - start) * 100.0).round()) / 100.0,
        }));
        let exists = clip_path.exists() && std::fs::metadata(&clip_path).map(|m| m.len()).unwrap_or(0) > 0;
        if !exists {
            pending.push((clip_path, start, end));
        }
    }
    if pending.is_empty() {
        return Ok(result);
    }
    let _guard = CLIP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (clip_path, start, end) in pending {
        let ok = clip_path.exists() && std::fs::metadata(&clip_path).map(|m| m.len()).unwrap_or(0) > 0;
        if ok {
            continue;
        }
        video::cut_clip(src, &clip_path, start, (end - start).max(0.05), CLIP_MAX_WIDTH).map_err(|e| e.to_string())?;
    }
    Ok(result)
}

fn load_done_match(state: &AppState, job_id: &str) -> Result<(Value, PathBuf, PathBuf), (StatusCode, String)> {
    let status_path = state.status_path(job_id);
    if !status_path.exists() {
        return Err((StatusCode::NOT_FOUND, "unknown job".into()));
    }
    let status: Value = std::fs::read_to_string(&status_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    if status["status"] != "done" {
        return Err((StatusCode::CONFLICT, "job not finished".into()));
    }
    let out_dir = state.out_dir(job_id);
    let match_path = out_dir.join("match.json");
    if !match_path.exists() {
        return Err((StatusCode::NOT_FOUND, "not ready".into()));
    }
    let dataset: Value = std::fs::read_to_string(&match_path).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or((StatusCode::NOT_FOUND, "not ready".into()))?;
    let src = state.find_upload(job_id).ok_or((StatusCode::NOT_FOUND, "video not found".into()))?;
    Ok((dataset, out_dir, src))
}

async fn match_clips(State(state): State<Arc<AppState>>, AxumPath(job_id): AxumPath<String>, body: Bytes) -> Response {
    let (dataset, out_dir, src) = match load_done_match(&state, &job_id) {
        Ok(v) => v,
        Err((code, msg)) => return json_error(code, &msg),
    };
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "invalid JSON body"),
    };
    let Some(ids_arr) = parsed.get("ids").and_then(|v| v.as_array()) else {
        return json_error(StatusCode::BAD_REQUEST, "ids must be a list of shot ids");
    };
    let ids: Vec<String> = ids_arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
    if ids.len() != ids_arr.len() {
        return json_error(StatusCode::BAD_REQUEST, "ids must be a list of shot ids");
    }
    if ids.len() > MAX_CLIP_IDS {
        return json_error(StatusCode::BAD_REQUEST, &format!("too many ids (max {MAX_CLIP_IDS})"));
    }
    let mut unique = Vec::new();
    for id in ids {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    let events = dataset["events"].as_array().cloned().unwrap_or_default();
    let by_id: HashMap<String, Value> = events
        .iter()
        .filter_map(|ev| ev["id"].as_str().map(|id| (id.to_string(), ev.clone())))
        .collect();
    for id in &unique {
        if !by_id.contains_key(id) {
            return json_error(StatusCode::NOT_FOUND, &format!("unknown shot id: {id}"));
        }
    }
    if !src.exists() {
        return json_error(StatusCode::NOT_FOUND, "video not found");
    }
    let selected: Vec<Value> = unique.iter().filter_map(|id| by_id.get(id).cloned()).collect();
    let jid = job_id.clone();
    let res = tokio::task::spawn_blocking(move || ensure_clips(&jid, &out_dir, &src, &dataset, &selected)).await;
    match res {
        Ok(Ok(clips)) => Json(json!({"clips": clips})).into_response(),
        Ok(Err(e)) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn match_clip_file(State(state): State<Arc<AppState>>, AxumPath((job_id, name)): AxumPath<(String, String)>) -> Response {
    let valid = name.ends_with(".webm")
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && !name.contains("..");
    if !valid {
        return json_error(StatusCode::NOT_FOUND, "not found");
    }
    let path = state.out_dir(&job_id).join("clips").join(&name);
    match tokio::fs::read(&path).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, "video/webm")], bytes).into_response(),
        Err(_) => json_error(StatusCode::NOT_FOUND, "not found"),
    }
}

fn jstr(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn format_clock(secs: f64) -> String {
    let s = secs.max(0.0) as i64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn csv_escape(v: &str) -> String {
    if v.contains(',') || v.contains('"') || v.contains('\n') || v.contains('\r') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_string()
    }
}

const ZONE_LABELS: &[(&str, &str)] = &[
    ("paint_center", "Zona (pintura)"),
    ("wing_l_top", "T2 esquina izq."),
    ("wing_r_top", "T2 esquina der."),
    ("wing_l_mid", "T2 45° izq."),
    ("wing_r_mid", "T2 45° der."),
    ("mid_center", "T2 central"),
    ("corner_l", "Triple esquina izq."),
    ("corner_r", "Triple esquina der."),
    ("three_l", "Triple 45° izq."),
    ("three_c", "Triple central"),
    ("three_r", "Triple 45° der."),
    ("ft", "Tiro libre"),
];

fn acciones_csv(dataset: &Value, events: &[Value]) -> String {
    let mut names: HashMap<String, String> = HashMap::new();
    for side in ["home", "away"] {
        if let Some(roster) = dataset["match"]["teams"][side]["roster"].as_array() {
            for p in roster {
                if let (Some(id), Some(name)) = (p["id"].as_str(), p["name"].as_str()) {
                    names.insert(id.to_string(), name.to_string());
                }
            }
        }
    }
    let mut out = String::new();
    out.push_str("id,t,cuarto,reloj,equipo,jugador,resultado,puntos,tipo,zona,distancia_m,xfg,apex_m,angulo_entrada,tiempo_vuelo,tipo_jugada\n");
    for ev in events {
        let team_side = ev["team"].as_str().unwrap_or("home");
        let team_name = dataset["match"]["teams"][team_side]["name"].as_str().unwrap_or(team_side);
        let player_raw = ev["player"].as_str().unwrap_or("");
        let player_name = names.get(player_raw).map(|s| s.as_str()).unwrap_or(player_raw);
        let parabola = &ev["parabola"];
        let zone = ev["zone"].as_str().unwrap_or("");
        let zone_label = ZONE_LABELS.iter().find(|(k, _)| *k == zone).map(|(_, l)| *l).unwrap_or(zone);
        let cells: Vec<String> = vec![
            ev["id"].as_str().unwrap_or("").to_string(),
            jstr(&ev["t"]),
            jstr(&ev["q"]),
            format_clock(ev["clock"].as_f64().unwrap_or(0.0)),
            team_name.to_string(),
            player_name.to_string(),
            if ev["outcome"].as_str() == Some("made") { "anotado".to_string() } else { "fallado".to_string() },
            jstr(&ev["points"]),
            ev["shotType"].as_str().unwrap_or("").to_string(),
            zone_label.to_string(),
            jstr(&ev["distanceM"]),
            jstr(&parabola["xfg"]),
            jstr(&parabola["apexHeightM"]),
            jstr(&parabola["entryAngleDeg"]),
            jstr(&parabola["flightTimeS"]),
            ev["playType"].as_str().unwrap_or("").to_string(),
        ];
        out.push_str(&cells.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

async fn match_export(State(state): State<Arc<AppState>>, AxumPath(job_id): AxumPath<String>, Query(q): Query<HashMap<String, String>>) -> Response {
    let (dataset, out_dir, src) = match load_done_match(&state, &job_id) {
        Ok(v) => v,
        Err((code, msg)) => return json_error(code, &msg),
    };
    let all_events: Vec<Value> = dataset["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|ev| ev["id"].as_str().map(|s| !s.is_empty()).unwrap_or(false))
        .collect();
    let selected: Vec<Value> = match q.get("ids").map(|s| s.trim().to_string()) {
        Some(ids) if !ids.is_empty() => {
            let wanted: Vec<String> = ids.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let by_id: HashMap<String, Value> = all_events.iter().map(|ev| (ev["id"].as_str().unwrap_or("").to_string(), ev.clone())).collect();
            for w in &wanted {
                if !by_id.contains_key(w) {
                    return json_error(StatusCode::NOT_FOUND, &format!("unknown shot id: {w}"));
                }
            }
            all_events.iter().filter(|ev| wanted.contains(&ev["id"].as_str().unwrap_or("").to_string())).cloned().collect()
        }
        _ => all_events.clone(),
    };
    if !selected.is_empty() && !src.exists() {
        return json_error(StatusCode::NOT_FOUND, "video not found");
    }
    let jid = job_id.clone();
    let out2 = out_dir.clone();
    let src2 = src.clone();
    let ds2 = dataset.clone();
    let sel2 = selected.clone();
    let clips_res = tokio::task::spawn_blocking(move || {
        if sel2.is_empty() {
            Ok(Vec::new())
        } else {
            ensure_clips(&jid, &out2, &src2, &ds2, &sel2)
        }
    })
    .await;
    let clips = match clips_res {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let acciones = json!({"match": dataset["match"], "meta": dataset["meta"], "events": selected});
    let zip_path = out_dir.join(format!("export-{}.zip", &uuid::Uuid::new_v4().simple().to_string()[..8]));
    let build = {
        let zip_path = zip_path.clone();
        let out_dir = out_dir.clone();
        let dataset = dataset.clone();
        let selected = selected.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            use std::io::Write;
            zw.start_file("acciones.csv", opts).map_err(|e| e.to_string())?;
            zw.write_all(acciones_csv(&dataset, &selected).as_bytes()).map_err(|e| e.to_string())?;
            zw.start_file("acciones.json", opts).map_err(|e| e.to_string())?;
            zw.write_all(serde_json::to_string_pretty(&acciones).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())?;
            let match_text = std::fs::read_to_string(out_dir.join("match.json")).unwrap_or_default();
            zw.start_file("partido.json", opts).map_err(|e| e.to_string())?;
            zw.write_all(match_text.as_bytes()).map_err(|e| e.to_string())?;
            for clip in &clips {
                let id = clip["id"].as_str().unwrap_or("");
                let p = out_dir.join("clips").join(format!("{id}.webm"));
                if p.exists() {
                    zw.start_file(format!("clips/{id}.webm"), opts).map_err(|e| e.to_string())?;
                    zw.write_all(&std::fs::read(&p).unwrap_or_default()).map_err(|e| e.to_string())?;
                }
            }
            zw.finish().map_err(|e| e.to_string())?;
            Ok(())
        })
    };
    match build.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e),
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
    let bytes = match std::fs::read(&zip_path) {
        Ok(b) => b,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let _ = std::fs::remove_file(&zip_path);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"partido-{job_id}-acciones.zip\""))
        .body(Body::from(bytes))
        .unwrap_or_else(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "zip error"))
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/", get(index))
        .route("/match", get(match_page))
        .route("/match/", get(match_page))
        .route("/assets/{*path}", get(assets))
        .route("/fonts/{*path}", get(fonts))
        .route("/brand/{*path}", get(brand))
        .route("/sample/{*path}", get(sample))
        .route("/api/match/upload", post(match_upload))
        .route("/api/match/frame", post(match_frame))
        .route("/api/match/jobs/{job_id}", get(match_job_status))
        .route("/api/match/jobs/{job_id}/match.json", get(match_result))
        .route("/api/match/jobs/{job_id}/video", get(match_video))
        .route("/api/match/jobs/{job_id}/clips", post(match_clips))
        .route("/api/match/jobs/{job_id}/clips/{name}", get(match_clip_file))
        .route("/api/match/jobs/{job_id}/export.zip", get(match_export))
        .with_state(state)
}

pub async fn serve(host: &str, port: u16, state: Arc<AppState>) -> anyhow::Result<()> {
    let app = build_router(state);
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("ShotCoach (Rust) escuchando en http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
