use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

use super::state::{json_error, AppState};

/// Desktop update status for the in-app toast. The shell fills the slot
/// after its updater check; in browser mode it always stays empty.
pub(crate) async fn get_update(State(state): State<AppState>) -> Json<Value> {
    let info = state.update_info.lock().map(|g| g.clone()).ok().flatten();
    match info {
        Some(info) => Json(json!({
            "available": true,
            "version": info.version,
            "notes": info.notes,
            "date": info.date,
        })),
        None => Json(json!({"available": false})),
    }
}

/// Ask the desktop shell to download and install the available update.
/// The shell owns the installer closure; the server only triggers it.
pub(crate) async fn install_update(State(state): State<AppState>) -> Response {
    let available = matches!(state.update_info.lock(), Ok(g) if g.is_some());
    if !available {
        return json_error(StatusCode::CONFLICT, "no update available");
    }
    match &state.update_installer {
        Some(install) => {
            install();
            Json(json!({"ok": true, "installing": true})).into_response()
        }
        None => json_error(
            StatusCode::CONFLICT,
            "update installer is only available in the desktop app",
        ),
    }
}
