//! Composition root for dictation: one thread owns the microphone, the app talks to it by command.
//!
//! `AudioCapture` is not `Send` (a WASAPI stream belongs to the thread and COM apartment that
//! opened it), while Tauri state must be `Send + Sync`. The two are reconciled here: the flow runs
//! on its own thread with a current-thread Tokio runtime, and the rest of the program only holds
//! [`DictationHandle`], which is just a channel sender.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter as _};
use tauri_plugin_global_shortcut::ShortcutState;
use tokio::sync::Mutex;

use crate::application::dictation_usecase::{DictationObserver, DictationUseCase};
use crate::domain::dictation::{DictationState, ListeningMode};
use crate::domain::hardware::HardwareProfile;
use crate::domain::listening::SpeakingMoment;
use crate::domain::model::RepoId;
use crate::domain::ports::{AsrEngine, PlatformNotifier};
use crate::infrastructure::adapters::active_engine;
use crate::infrastructure::cpal_mic::CpalMicrophone;
use crate::infrastructure::enigo_typing::TypingInjector;

/// How often a level frame may reach the interface, in milliseconds.
pub const LEVEL_EMIT_INTERVAL_MS: u64 = 33;

/// What the shortcut, or the interface, asks the dictation thread to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationCommand {
    /// Open the microphone.
    Begin,
    /// Close the microphone, transcribe and inject.
    Finish,
    /// Close the microphone and discard.
    Cancel,
    /// Load a model into the engine.
    Load(RepoId),
    /// Choose how turns are opened and closed.
    SetMode(ListeningMode),
    /// Stop the thread.
    Shutdown,
}

/// Translates a shortcut edge into a command.
#[must_use]
pub const fn command_for_state(state: ShortcutState) -> DictationCommand {
    match state {
        ShortcutState::Pressed => DictationCommand::Begin,
        ShortcutState::Released => DictationCommand::Finish,
    }
}

/// Throttles level events so a reader is never flooded by audio frames.
#[derive(Debug, Default)]
pub struct LevelThrottle {
    last_emit_ms: AtomicU64,
}

impl LevelThrottle {
    /// Records the moment and reports whether this frame may be emitted.
    pub fn admits(&self, now_ms: u64) -> bool {
        let previous = self.last_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(previous) < LEVEL_EMIT_INTERVAL_MS {
            return false;
        }
        self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        true
    }
}

/// Milliseconds since the Unix epoch, used only for throttling.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

/// Emits dictation state and level events to both windows.
struct WindowObserver {
    app: AppHandle,
    throttle: LevelThrottle,
}

impl DictationObserver for WindowObserver {
    fn on_state(&self, state: DictationState) {
        let payload = serde_json::json!({
            "state": state,
            "message": state.announcement(),
        });
        if let Err(error) = self.app.emit("dictation://state", payload) {
            tracing::warn!(%error, "no window received the dictation state");
        }
    }

    fn on_level(&self, level: f32) {
        if !self.throttle.admits(now_ms()) {
            return;
        }
        if let Err(error) = self
            .app
            .emit("dictation://level", serde_json::json!({ "rms": level }))
        {
            tracing::warn!(%error, "no window received the audio level");
        }
    }
}

/// The only handle the rest of the program keeps; it is `Send + Sync` by construction.
#[derive(Debug, Clone)]
pub struct DictationHandle {
    sender: std::sync::mpsc::Sender<DictationCommand>,
}

// Compile-time guard: Tauri state requires `Send + Sync`, so a change that breaks it must fail here
// rather than in the caller.
const fn assert_send_sync<T: Send + Sync>() {}
const _: () = assert_send_sync::<DictationHandle>();
const _: () = assert_send_sync::<DictationCommand>();

impl DictationHandle {
    /// Asks the dictation thread to open the microphone.
    pub fn begin(&self) {
        self.send(DictationCommand::Begin);
    }

    /// Asks the dictation thread to close the microphone and transcribe.
    pub fn finish(&self) {
        self.send(DictationCommand::Finish);
    }

    /// Asks the dictation thread how turns should open and close.
    pub fn set_mode(&self, mode: ListeningMode) {
        self.send(DictationCommand::SetMode(mode));
    }

    /// Asks the dictation thread to discard the session.
    pub fn cancel(&self) {
        self.send(DictationCommand::Cancel);
    }

    /// Asks the dictation thread to load a model.
    pub fn load(&self, repo: RepoId) {
        self.send(DictationCommand::Load(repo));
    }

    /// Stops the dictation thread.
    pub fn shutdown(&self) {
        self.send(DictationCommand::Shutdown);
    }

    /// Sends one command, reporting a dead thread instead of panicking on it.
    fn send(&self, command: DictationCommand) {
        if self.sender.send(command).is_err() {
            tracing::warn!("the dictation thread is gone");
        }
    }
}

/// Starts the dictation thread and returns the handle that drives it.
///
/// The models directory and the machine profile are captured here, so the thread never re-probes
/// the hardware (`CONTRACT.md` §5).
#[must_use]
pub fn spawn(
    app: AppHandle,
    notifier: Arc<dyn PlatformNotifier>,
    models_root: std::path::PathBuf,
    hardware: Option<HardwareProfile>,
) -> DictationHandle {
    let (sender, receiver) = std::sync::mpsc::channel();

    std::thread::Builder::new()
        .name("sonus-dictation".to_owned())
        .spawn(move || run_dictation_thread(app, notifier, models_root, hardware, &receiver))
        .map_or_else(
            |error| {
                tracing::error!(%error, "the dictation thread could not start");
            },
            |_| {},
        );

    DictationHandle { sender }
}

/// Owns the flow for the thread's whole life.
fn run_dictation_thread(
    app: AppHandle,
    notifier: Arc<dyn PlatformNotifier>,
    models_root: std::path::PathBuf,
    hardware: Option<HardwareProfile>,
    receiver: &std::sync::mpsc::Receiver<DictationCommand>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "the dictation runtime could not start");
            return;
        }
    };

    let emitter = app.clone();
    let engine: Arc<Mutex<Box<dyn AsrEngine>>> =
        Arc::new(Mutex::new(active_engine(models_root, hardware.as_ref())));
    let observer = Arc::new(WindowObserver {
        app,
        throttle: LevelThrottle::default(),
    });
    let mut listening_mode = ListeningMode::PushToTalk;
    let mut session = DictationUseCase::new(
        Box::new(CpalMicrophone::new()),
        engine,
        Arc::new(TypingInjector::new()),
        notifier,
        observer,
    );

    loop {
        let command = match receiver.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(command) => command,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Active listening closes and opens turns on the voice detector's word, which is
                // what lets a pause longer than the hangover end a phrase on its own.
                follow_speech(&mut session, listening_mode, &runtime);
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };

        match command {
            DictationCommand::Begin => {
                if let Err(error) = session.begin() {
                    tracing::error!(%error, "the microphone did not open");
                }
            }
            DictationCommand::Finish => {
                if let Err(error) = runtime.block_on(session.finish()) {
                    tracing::warn!(%error, "the dictation session did not complete");
                }
            }
            DictationCommand::Cancel => {
                if let Err(error) = session.cancel() {
                    tracing::warn!(%error, "the microphone did not close cleanly");
                }
            }
            DictationCommand::SetMode(mode) => {
                listening_mode = mode;
                tracing::info!(?mode, "the listening mode changed");
                if mode == ListeningMode::PushToTalk {
                    // Push-to-talk owns the turn; a leftover detection must not close it.
                    let _ = session.take_speech_moments();
                }
            }
            DictationCommand::Load(repo) => {
                let outcome = runtime.block_on(session.load_model(repo.clone()));
                match &outcome {
                    Ok(()) => tracing::info!(%repo, "a model is loaded and ready"),
                    Err(error) => tracing::warn!(%error, %repo, "the model could not be loaded"),
                }
                if outcome.is_ok()
                    && let Err(error) = session.open_capture()
                {
                    // The device stays open so the next turn starts with its first syllable; failing
                    // to open it costs that syllable, not the session.
                    tracing::warn!(%error, "the microphone could not be opened ahead of time");
                }
                // The interface cannot know whether a session came up; it is told.
                let payload = serde_json::json!({
                    "repoId": repo.as_str(),
                    "ok": outcome.is_ok(),
                    "error": outcome.as_ref().err().map(ToString::to_string),
                });
                if let Err(error) = emitter.emit("models://loaded", payload) {
                    tracing::warn!(%error, "no window received the load result");
                }
            }
            DictationCommand::Shutdown => {
                if let Err(error) = session.close_capture() {
                    tracing::warn!(%error, "the microphone did not close");
                }
                break;
            }
        }
    }

    /// Opens and closes turns while the voice detector reports them.
    fn follow_speech(
        session: &mut DictationUseCase,
        listening_mode: ListeningMode,
        runtime: &tokio::runtime::Runtime,
    ) {
        let moments: Vec<SpeakingMoment> = session.take_speech_moments();
        if listening_mode != ListeningMode::ActiveListening {
            return;
        }
        for moment in moments {
            match moment {
                SpeakingMoment::Started => {
                    if let Err(error) = session.begin() {
                        tracing::warn!(%error, "a detected turn did not start");
                    }
                }
                SpeakingMoment::Ended => {
                    if session.state() == DictationState::Listening
                        && let Err(error) = runtime.block_on(session.finish())
                    {
                        tracing::warn!(%error, "a detected turn did not complete");
                    }
                }
                SpeakingMoment::Quiet | SpeakingMoment::Continuing => {}
            }
        }
    }

    tracing::info!("the dictation thread stopped");
}

/// Interval used by the throttle, exposed so the tests and the docs state one number.
pub const fn level_interval() -> Duration {
    Duration::from_millis(LEVEL_EMIT_INTERVAL_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressing_the_shortcut_opens_the_microphone() {
        assert_eq!(
            command_for_state(ShortcutState::Pressed),
            DictationCommand::Begin
        );
    }

    #[test]
    fn releasing_the_shortcut_finishes_the_session() {
        assert_eq!(
            command_for_state(ShortcutState::Released),
            DictationCommand::Finish
        );
    }

    #[test]
    fn the_first_frame_is_always_emitted() {
        let throttle = LevelThrottle::default();
        assert!(throttle.admits(1_000));
    }

    #[test]
    fn frames_inside_the_interval_are_dropped() {
        let throttle = LevelThrottle::default();
        assert!(throttle.admits(1_000));
        assert!(!throttle.admits(1_000 + LEVEL_EMIT_INTERVAL_MS - 1));
    }

    #[test]
    fn a_frame_after_the_interval_is_emitted_again() {
        let throttle = LevelThrottle::default();
        assert!(throttle.admits(1_000));
        assert!(throttle.admits(1_000 + LEVEL_EMIT_INTERVAL_MS));
    }

    #[test]
    fn the_throttle_interval_is_under_a_screen_readers_attention_span() {
        assert_eq!(
            level_interval(),
            Duration::from_millis(LEVEL_EMIT_INTERVAL_MS)
        );
        assert!(level_interval() <= Duration::from_millis(50));
    }
}
