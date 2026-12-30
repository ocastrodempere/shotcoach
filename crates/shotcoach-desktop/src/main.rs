#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! ShotCoach desktop shell (Phase 3 of ARCHITECTURE.md).
//!
//! The window is a thin shell: it binds the existing Axum server on an
//! ephemeral loopback port in this same process and opens one window on
//! that origin. No Tauri commands duplicate HTTP routes, so the browser
//! and desktop builds share exactly one backend and one UI.

use shotcoach_server::{serve_listener, AppState, UpdateInfo};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{path::BaseDirectory, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_updater::UpdaterExt;

// shortcut: stub for the availability helper ort's prebuilt CoreML objects
// reference; the current macOS SDK no longer exports it. We require
// macOS 13.4 (.cargo/config.toml), so "at least" is always true there.
// Remove when ort ships binaries linked against a current SDK.
#[cfg(target_os = "macos")]
#[no_mangle]
pub unsafe extern "C" fn __isPlatformVersionAtLeast(
    _platform: i32,
    _major: u32,
    _minor: u32,
    _patch: u32,
) -> i32 {
    1
}

/// `dist/` the server serves: env override, then the bundled resource,
/// then the workspace build output used in development.
fn resolve_dist(handle: &tauri::AppHandle) -> PathBuf {
    if let Ok(dist) = std::env::var("SHOTCOACH_DIST") {
        return PathBuf::from(dist);
    }
    if let Ok(resource) = handle.path().resolve("dist", BaseDirectory::Resource) {
        if resource.is_dir() {
            return resource;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dist")
}

/// Point ONNX Runtime at the bundled copy when the user has not chosen one.
/// `shotcoach-core` also searches well-known locations on its own; the env
/// var removes ambiguity inside installed layouts (Phase 4 resources).
fn set_ort_from_resources(handle: &tauri::AppHandle) {
    if std::env::var_os("ORT_DYLIB_PATH").is_some() {
        return;
    }
    let name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    let rel = format!("runtime/{name}");
    if let Ok(resource) = handle.path().resolve(&rel, BaseDirectory::Resource) {
        if resource.is_file() {
            std::env::set_var("ORT_DYLIB_PATH", resource);
        }
    }
}

/// Check the update endpoint once and publish the result into the slot
/// the server exposes at `GET /api/update` (which drives the home toast).
async fn refresh_update_info(handle: &tauri::AppHandle, slot: &Arc<Mutex<Option<UpdateInfo>>>) {
    let updater = match handle.updater() {
        Ok(u) => u,
        Err(e) => {
            eprintln!("updater unavailable: {e}");
            return;
        }
    };
    match updater.check().await {
        Ok(Some(update)) => {
            let info = UpdateInfo {
                version: update.version.clone(),
                notes: update.body.clone().unwrap_or_default(),
                date: update.date.map(|d| d.to_string()).unwrap_or_default(),
            };
            if let Ok(mut g) = slot.lock() {
                *g = Some(info);
            }
        }
        Ok(None) => {
            if let Ok(mut g) = slot.lock() {
                *g = None;
            }
        }
        Err(e) => eprintln!("update check failed: {e}"),
    }
}

/// Download and install whatever the endpoint currently offers, then
/// restart into the new version. Triggered by `POST /api/update/install`.
async fn install_pending_update(handle: tauri::AppHandle) {
    let updater = match handle.updater() {
        Ok(u) => u,
        Err(e) => {
            eprintln!("updater unavailable: {e}");
            return;
        }
    };
    match updater.check().await {
        Ok(Some(update)) => {
            eprintln!("installing ShotCoach {}", update.version);
            match update.download_and_install(|_, _| {}, || {}).await {
                Ok(()) => handle.restart(),
                Err(e) => eprintln!("update install failed: {e}"),
            }
        }
        Ok(None) => eprintln!("no update available at install time"),
        Err(e) => eprintln!("update check failed: {e}"),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            // Data lives under the OS app-data dir, never the process
            // working directory (an installed app does not control it).
            let data_dir = app.path().app_data_dir()?;
            let dist_dir = resolve_dist(app.handle());
            set_ort_from_resources(app.handle());

            // Bind 127.0.0.1:0 so the OS picks a free ephemeral port; the
            // listening socket queues connections until the server polls.
            let listener = tauri::async_runtime::block_on(async {
                tokio::net::TcpListener::bind("127.0.0.1:0").await
            })?;
            let port = listener.local_addr()?.port();
            let mut state = AppState::new(data_dir, dist_dir);
            let update_info = state.update_info.clone();
            {
                let handle = app.handle().clone();
                state.update_installer = Some(Arc::new(move || {
                    let handle = handle.clone();
                    tauri::async_runtime::spawn(async move {
                        install_pending_update(handle).await;
                    });
                }));
            }
            tauri::async_runtime::spawn(async move {
                if let Err(e) = serve_listener(state, listener).await {
                    eprintln!("shotcoach server stopped: {e}");
                }
            });
            // Availability check at startup, then every six hours; the
            // home screen turns a filled slot into a toast (see the
            // /api/update endpoints in shotcoach-server).
            {
                let handle = app.handle().clone();
                let slot = update_info.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        refresh_update_info(&handle, &slot).await;
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 60 * 60)).await;
                    }
                });
            }

            let url = format!("http://127.0.0.1:{port}/")
                .parse()
                .expect("loopback url is valid");
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("ShotCoach")
                .inner_size(1280.0, 800.0)
                .min_inner_size(1024.0, 640.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
