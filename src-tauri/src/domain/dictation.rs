//! The dictation state machine's vocabulary and the announcements it drives.
//!
//! Kept separate from [`crate::domain::ports`] because the notifier port and the HUD both speak
//! this vocabulary; nothing here knows how an announcement travels.

use serde::{Deserialize, Serialize};

/// How a dictation turn opens and closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListeningMode {
    /// The turn lasts while the shortcut is held: closing happens on release, without waiting for
    /// silence, which keeps closing inside the latency limit `CONTRACT.md` sets.
    #[default]
    PushToTalk,
    /// The turn opens and closes on the voice detector's word, with a silence margin so a pause
    /// inside one idea does not split it.
    ActiveListening,
}

/// Where a dictation session currently stands.
///
/// The variants serialize to the exact strings the UI and the live region consume; see
/// `CONTRACT.md` §6 and §8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationState {
    /// No session is active.
    Idle,
    /// The microphone is open and audio is being captured.
    Listening,
    /// Capture stopped and the engine is producing the final text.
    Transcribing,
    /// The transcript was injected into the focused window.
    Inserted,
    /// The session ended without injecting text.
    Error,
}

impl DictationState {
    /// Returns the message the live region must speak for this state.
    ///
    /// Three of these strings are fixed by `CONTRACT.md` §8 and are asserted in the tests.
    #[must_use]
    pub const fn announcement(self) -> &'static str {
        match self {
            Self::Idle => "Sonus en espera",
            Self::Listening => "Sonus escuchando",
            Self::Transcribing => "Transcribiendo",
            Self::Inserted => "Texto insertado",
            Self::Error => "Sonus no pudo completar el dictado",
        }
    }

    /// Reports whether the microphone is open in this state.
    #[must_use]
    pub const fn is_capturing(self) -> bool {
        matches!(self, Self::Listening)
    }
}

/// How urgently a screen reader should deliver an announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    /// Announced after the reader finishes its current sentence.
    Polite,
    /// Interrupts the reader.
    Assertive,
}

impl Urgency {
    /// Returns the matching `aria-live` value, so the UI and the native notifier agree.
    #[must_use]
    pub const fn aria_live(self) -> &'static str {
        match self {
            Self::Polite => "polite",
            Self::Assertive => "assertive",
        }
    }
}

/// One thing the user must hear, with its urgency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    message: String,
    urgency: Urgency,
}

impl Announcement {
    /// Builds an announcement.
    #[must_use]
    pub fn new(message: impl Into<String>, urgency: Urgency) -> Self {
        Self {
            message: message.into(),
            urgency,
        }
    }

    /// Builds the announcement for a state transition.
    #[must_use]
    pub fn for_state(state: DictationState) -> Self {
        let urgency = match state {
            DictationState::Error => Urgency::Assertive,
            _ => Urgency::Polite,
        };
        Self::new(state.announcement(), urgency)
    }

    /// Returns the message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the urgency.
    #[must_use]
    pub const fn urgency(&self) -> Urgency {
        self.urgency
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_state_strings_are_exact() {
        assert_eq!(DictationState::Listening.announcement(), "Sonus escuchando");
        assert_eq!(
            DictationState::Transcribing.announcement(),
            "Transcribiendo"
        );
        assert_eq!(DictationState::Inserted.announcement(), "Texto insertado");
    }

    #[test]
    fn only_listening_holds_the_microphone() {
        assert!(DictationState::Listening.is_capturing());
        assert!(!DictationState::Transcribing.is_capturing());
        assert!(!DictationState::Idle.is_capturing());
    }

    #[test]
    fn errors_are_assertive_everything_else_is_polite() {
        assert_eq!(
            Announcement::for_state(DictationState::Error).urgency(),
            Urgency::Assertive
        );
        assert_eq!(
            Announcement::for_state(DictationState::Inserted).urgency(),
            Urgency::Polite
        );
        assert_eq!(Urgency::Assertive.aria_live(), "assertive");
        assert_eq!(Urgency::Polite.aria_live(), "polite");
    }
}
