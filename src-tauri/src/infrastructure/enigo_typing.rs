//! Text injection by typing, for every desktop target.
//!
//! The transcript arrives in the focused window as Unicode key events. The system clipboard is never
//! written: it belongs to the user, and a dictation that left the transcript in it produced an effect
//! nobody asked for.

use enigo::{Enigo, Keyboard, Settings};

use crate::domain::ports::{PortError, TextInjector};

/// Answers whether the transcript is worth injecting at all.
fn is_injectable(text: &str) -> bool {
    !text.trim().is_empty()
}

/// Types text into the focused window.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypingInjector;

impl TypingInjector {
    /// Builds the injector. It holds no device handle: each dictation opens its own.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl TextInjector for TypingInjector {
    fn insert(&self, text: &str) -> Result<(), PortError> {
        if !is_injectable(text) {
            return Err(PortError::Injection(
                "the transcript holds no words".to_owned(),
            ));
        }

        let mut keyboard = Enigo::new(&Settings::default()).map_err(|error| {
            PortError::Injection(format!("no keyboard backend is available: {error}"))
        })?;

        // `text` sends the characters themselves, so accented letters and punctuation reach the
        // window as they were transcribed.
        keyboard
            .text(text)
            .map_err(|error| PortError::Injection(format!("cannot type the transcript: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcript_without_words_is_refused_before_any_keystroke() {
        let injector = TypingInjector::new();

        let outcome = injector.insert("   \n\t ");

        assert!(outcome.is_err());
    }

    #[test]
    fn whitespace_only_text_is_not_injectable_but_punctuation_is() {
        assert!(!is_injectable(""));
        assert!(!is_injectable(" \t\n"));
        assert!(is_injectable("."));
        assert!(is_injectable("Hola, ¿qué tal?"));
    }
}
