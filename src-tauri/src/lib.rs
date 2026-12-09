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
pub mod commands;
pub mod dictation_runtime;
pub mod domain;
pub mod infrastructure;

use tauri::{Emitter as _, Listener as _, Manager as _};
use tauri_plugin_global_shortcut::GlobalShortcutExt as _;

use std::sync::OnceLock;

use crate::commands::ModelCommands;
use crate::dictation_runtime::{DictationHandle, command_for_state, spawn};
use crate::domain::dictation::DictationState;
use crate::domain::hardware::HardwareProfile;
use crate::domain::ports::{HardwareProbe as _, models_directory};
use crate::infrastructure::hud_window::{HudPolicy, HudWindow};
use crate::infrastructure::platform::{
    ActiveHardwareProbe, notifier_for_window, unavailable_notifier,
};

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
        .invoke_handler(tauri::generate_handler![
            commands::inspect_repository,
            commands::download_model,
            commands::installed_models,
            commands::activate_model,
            commands::set_listening_mode,
        ])
        .setup(|app| {
            // The HUD starts hidden and follows every later state change.
            let hud = HudWindow::new(app.handle().clone(), HudPolicy::hides_at_rest());
            hud.apply_state(DictationState::Idle);
            hud.follow_dictation_state();

            // Probed once, synchronously: the dictation thread needs the profile before it starts,
            // and `CONTRACT.md` §5 forbids probing twice to justify a later decision.
            match tauri::async_runtime::block_on(ActiveHardwareProbe::new().probe()) {
                Ok(profile) => {
                    tracing::info!(?profile, "hardware probe completed");
                    let _ = PROBED_HARDWARE.set(profile.clone());
                    if let Err(error) = app.handle().emit("hardware://profile", &profile) {
                        tracing::warn!(%error, "no window received the hardware profile");
                    }
                }
                Err(error) => tracing::error!(%error, "hardware probe failed"),
            }

            // Dictation runs on its own thread; the shortcut and the interface only hold a handle.
            let notifier = match app.get_webview_window("main") {
                Some(window) => notifier_for_window(&window),
                None => {
                    tracing::warn!("the main window is missing; announcements are disabled");
                    unavailable_notifier()
                }
            };
            let models_root = app
                .path()
                .app_data_dir()
                .map(|directory| models_directory(&directory))
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "no application data directory; models stay unloaded");
                    std::path::PathBuf::from("models")
                });
            app.manage(
                ModelCommands::new(models_root.clone())
                    .map_err(|error| format!("the model commands are unavailable: {error}"))?,
            );
            app.manage(spawn(
                app.handle().clone(),
                notifier,
                models_root,
                PROBED_HARDWARE.get().cloned(),
            ));

            if let Err(error) = app.global_shortcut().on_shortcut(
                "Control+Shift+Space",
                move |app, _shortcut, event| {
                    let command = command_for_state(event.state);
                    if let Some(dictation) = app.try_state::<DictationHandle>() {
                        match command {
                            crate::dictation_runtime::DictationCommand::Begin => dictation.begin(),
                            crate::dictation_runtime::DictationCommand::Finish => {
                                dictation.finish()
                            }
                            crate::dictation_runtime::DictationCommand::Cancel => {
                                dictation.cancel()
                            }
                            crate::dictation_runtime::DictationCommand::Shutdown
                            | crate::dictation_runtime::DictationCommand::SetMode(_)
                            | crate::dictation_runtime::DictationCommand::Load(_) => {}
                        }
                    }
                },
            ) {
                tracing::error!(%error, "the global shortcut was rejected");
            } else {
                tracing::info!("the dictation shortcut is armed");
            }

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

            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(error) = built {
        tracing::error!(%error, "the Sonus runtime stopped");
    }
}
