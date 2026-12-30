//! ShotCoach HTTP server: match analysis (upload a full match video, get
//! the `shotcoach.match.v1` dataset, clips and ZIP export), the home
//! library listing and the desktop update endpoints.
//!
//! Module split (Phase 1 of ARCHITECTURE.md, routes unchanged):
//! `state` paths and persistence, `pages` HTML shells and static files,
//! `jobs` library listing, `match_routes` the match flow, `media` frames,
//! clips and exports.

mod jobs;
mod match_routes;
mod media;
mod pages;
mod state;
mod updates;

pub use state::{set_match_status, AppState, UpdateInfo};

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use jobs::{get_profile, list_jobs, put_profile};
use match_routes::{match_job_status, match_result, match_upload, match_video};
use media::{match_clip, match_clips, match_export, match_frame};
use pages::{dist_fallback, health, home_page, match_page, version_info};
use updates::{get_update, install_update};

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/version", get(version_info))
        .route("/", get(home_page))
        .route("/home", get(home_page))
        .route("/api/jobs", get(list_jobs))
        .route("/api/profile", get(get_profile).put(put_profile))
        .route("/api/update", get(get_update))
        .route("/api/update/install", post(install_update))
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

/// Run the server on `HOST`/`PORT` (defaults `0.0.0.0:8000`).
pub async fn serve(state: AppState) -> anyhow::Result<()> {
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8000);
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    serve_listener(state, listener).await
}

/// Serve on an already-bound listener (the desktop shell binds `127.0.0.1:0`
/// itself so the OS picks a free port, then opens its window on that port).
pub async fn serve_listener(
    state: AppState,
    listener: tokio::net::TcpListener,
) -> anyhow::Result<()> {
    if let Ok(addr) = listener.local_addr() {
        eprintln!("ShotCoach listening on http://{addr}");
    }
    axum::serve(listener, app(state)).await?;
    Ok(())
}
