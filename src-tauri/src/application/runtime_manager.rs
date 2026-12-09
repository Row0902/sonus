//! Keeps inference resident only while the user is actually dictating.
//!
//! The decision is a pure function of how long the engine has been idle, so the policy is
//! testable without a clock, a model or a GPU. `CONTRACT.md` §7 and limit L11 govern it.

use std::time::Duration;

use crate::domain::ports::{AsrEngine, PortError};

/// Minutes of inactivity before the engine releases its sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleUnloadAfter(Duration);

impl IdleUnloadAfter {
    /// The default window, and the `L11` limit in `CONTRACT.md` §9.
    pub const DEFAULT: Self = Self(Duration::from_secs(10 * 60));

    /// Builds a window from whole minutes, refusing zero because an engine that unloads
    /// immediately would reload on every dictation and defeat the purpose.
    #[must_use]
    pub fn from_minutes(minutes: u64) -> Self {
        Self(Duration::from_secs(minutes.max(1) * 60))
    }

    /// Returns the window.
    #[must_use]
    pub const fn duration(self) -> Duration {
        self.0
    }
}

impl Default for IdleUnloadAfter {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Decides when a resident engine has stopped earning its memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdlePolicy {
    window: IdleUnloadAfter,
}

impl IdlePolicy {
    /// Builds a policy with an explicit window.
    #[must_use]
    pub const fn new(window: IdleUnloadAfter) -> Self {
        Self { window }
    }

    /// Returns the configured window.
    #[must_use]
    pub const fn window(&self) -> IdleUnloadAfter {
        self.window
    }

    /// Answers whether an engine idle for this long should release its sessions.
    #[must_use]
    pub fn should_unload_now(&self, idle_for: Duration) -> bool {
        idle_for >= self.window.duration()
    }
}

/// Owns the engine and keeps it in step with the idle policy.
///
/// Named for what it holds rather than for "managing" something: it owns one engine and one
/// policy, and its job is to release the engine once the idle window elapses.
pub struct ResidentEngine<E: AsrEngine> {
    engine: E,
    policy: IdlePolicy,
}

impl<E: AsrEngine> ResidentEngine<E> {
    /// Wraps an engine with a policy.
    #[must_use]
    pub const fn new(engine: E, policy: IdlePolicy) -> Self {
        Self { engine, policy }
    }

    /// Returns the policy in force.
    #[must_use]
    pub const fn policy(&self) -> IdlePolicy {
        self.policy
    }

    /// Returns the engine without releasing it, for a caller that needs to query it.
    #[must_use]
    pub const fn engine(&self) -> &E {
        &self.engine
    }

    /// Answers whether sessions are currently resident.
    #[must_use]
    pub fn holds_sessions(&self) -> bool {
        self.engine.is_loaded()
    }

    /// Releases the sessions when the idle window has elapsed.
    ///
    /// Returns whether anything was released, so the caller can tell "nothing to do" from
    /// "the engine just went cold".
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when the runtime refuses to drop a session.
    pub async fn release_sessions_if_idle_for(
        &mut self,
        idle_for: Duration,
    ) -> Result<bool, PortError> {
        if !self.engine.is_loaded() || !self.policy.should_unload_now(idle_for) {
            return Ok(false);
        }
        self.engine.unload().await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::audio::{AudioFrame, Transcript, TranscriptionEvent};
    use crate::domain::model::ModelManifest;

    /// An engine that records what the caller asked it to do.
    #[derive(Default)]
    struct RecordingEngine {
        loaded: bool,
        unloads: u32,
    }

    #[async_trait::async_trait]
    impl AsrEngine for RecordingEngine {
        async fn load(&mut self, _manifest: &ModelManifest) -> Result<(), PortError> {
            self.loaded = true;
            Ok(())
        }

        async fn push_audio(
            &mut self,
            _frame: AudioFrame,
        ) -> Result<Option<TranscriptionEvent>, PortError> {
            Ok(None)
        }

        async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
            Ok(TranscriptionEvent::Final(
                Transcript::parse("hola").expect("non-empty in tests"),
            ))
        }

        async fn unload(&mut self) -> Result<(), PortError> {
            self.loaded = false;
            self.unloads += 1;
            Ok(())
        }

        fn is_loaded(&self) -> bool {
            self.loaded
        }
    }

    #[test]
    fn the_default_window_is_ten_minutes() {
        assert_eq!(
            IdlePolicy::default().window().duration(),
            Duration::from_secs(600)
        );
        assert_eq!(
            IdleUnloadAfter::from_minutes(0).duration(),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn a_policy_unloads_at_the_window_and_not_before() {
        let policy = IdlePolicy::default();
        assert!(!policy.should_unload_now(Duration::from_secs(599)));
        assert!(policy.should_unload_now(Duration::from_secs(600)));
        assert!(policy.should_unload_now(Duration::from_secs(3_600)));
    }

    #[tokio::test]
    async fn a_cold_engine_is_not_asked_to_unload_again() {
        let mut resident = ResidentEngine::new(RecordingEngine::default(), IdlePolicy::default());

        let released = resident
            .release_sessions_if_idle_for(Duration::from_secs(3_600))
            .await
            .expect("a cold engine cannot fail to unload");

        assert!(!released);
        assert_eq!(resident.engine().unloads, 0);
    }

    #[tokio::test]
    async fn a_resident_engine_is_released_once_the_window_elapses() {
        let recording = RecordingEngine {
            loaded: true,
            unloads: 0,
        };
        let mut resident = ResidentEngine::new(recording, IdlePolicy::default());

        let released_early = resident
            .release_sessions_if_idle_for(Duration::from_secs(60))
            .await
            .expect("a short idle must not fail");
        assert!(!released_early);
        assert!(resident.holds_sessions());

        let released_late = resident
            .release_sessions_if_idle_for(Duration::from_secs(900))
            .await
            .expect("an unload must succeed");
        assert!(released_late);
        assert!(!resident.holds_sessions());
        assert_eq!(resident.engine().unloads, 1);
    }
}
