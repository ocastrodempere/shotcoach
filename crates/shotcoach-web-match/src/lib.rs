//! ShotCoach match analysis web app (Rust + Leptos CSR, compiled to WebAssembly).

pub mod logic;

#[cfg(target_arch = "wasm32")]
mod app;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start_match() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::MatchApp);
}
