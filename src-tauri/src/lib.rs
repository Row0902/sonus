//! Sonus — global, offline voice dictation.
//!
//! The crate is split into a pure core (`domain`, `application`) and a replaceable edge
//! (`infrastructure`, `commands`). See `CONTRACT.md` §3 for the layering rules that
//! `scripts/contract-check.sh` enforces.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod domain;

use tauri::Manager as _;

/// Runs the Sonus desktop application.
///
/// Builds the Tauri runtime, registers the plugins the application needs and hides the
/// HUD window until a dictation starts, so it never appears over the focused window.
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("sonus=info")),
        )
        .init();

    let built = tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            if let Some(hud) = app.get_webview_window("hud") {
                hud.hide()?;
            }
            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(error) = built {
        tracing::error!(%error, "the Sonus runtime stopped");
    }
}
