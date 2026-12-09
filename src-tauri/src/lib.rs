//! Sonus — global, offline voice dictation.
//!
//! The crate is split into a pure core (`domain`, `application`) and a replaceable edge
//! (`infrastructure`, `commands`). See `CONTRACT.md` §3 for the layering rules that
//! `scripts/contract-check.sh` enforces.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod application;
pub mod domain;
pub mod infrastructure;

use tauri::{Emitter as _, Listener as _};

use std::sync::OnceLock;

use crate::domain::dictation::DictationState;
use crate::domain::hardware::HardwareProfile;
use crate::domain::ports::HardwareProbe as _;
use crate::infrastructure::hud_window::{HudPolicy, HudWindow};
use crate::infrastructure::platform::ActiveHardwareProbe;

/// The profile the probe produced, kept so a window that loads late can still ask for it.
static PROBED_HARDWARE: OnceLock<HardwareProfile> = OnceLock::new();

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
            // The HUD starts hidden and follows every later state change.
            let hud = HudWindow::new(app.handle().clone(), HudPolicy::hides_at_rest());
            hud.apply_state(DictationState::Idle);
            hud.follow_dictation_state();

            // A window that mounts after the probe finished asks for the cached result instead of
            // waiting for an event it was never listening to.
            let handle = app.handle().clone();
            app.listen("sonus://frontend-ready", move |_event| {
                if let Some(profile) = PROBED_HARDWARE.get()
                    && let Err(error) = handle.emit("hardware://profile", profile)
                {
                    tracing::warn!(%error, "no window received the cached hardware profile");
                }
            });

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match ActiveHardwareProbe::new().probe().await {
                    Ok(profile) => {
                        tracing::info!(?profile, "hardware probe completed");
                        let _ = PROBED_HARDWARE.set(profile.clone());
                        if let Err(error) = handle.emit("hardware://profile", &profile) {
                            tracing::warn!(%error, "no window received the hardware profile");
                        }
                    }
                    Err(error) => tracing::error!(%error, "hardware probe failed"),
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(error) = built {
        tracing::error!(%error, "the Sonus runtime stopped");
    }
}
