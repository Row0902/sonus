//! Text injection: paste through the clipboard, then put the previous contents back.
//!
//! The clipboard is the only route that preserves the transcript exactly, whatever characters it
//! contains. `CONTRACT.md` §5 requires the previous contents to be restored on every exit path,
//! including failures, which is why the restore is attempted even when the paste fails.

use std::thread::sleep;
use std::time::Duration;

use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard as _, Settings};

use crate::domain::ports::{PortError, TextInjector};

/// Pause between writing the clipboard and pasting, and before restoring it.
///
/// Target applications read the clipboard asynchronously; pasting too early pastes the old text,
/// and restoring too early pastes the restored text.
const CLIPBOARD_SETTLE: Duration = Duration::from_millis(40);

/// What to leave on the clipboard once the paste has been sent.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RestorePlan {
    /// Put back what the user had, when it was readable.
    PutBack(String),
    /// Leave the clipboard empty rather than keeping the transcript in it.
    Clear,
}

/// Decides how to restore the clipboard from what was read before the injection.
fn restore_plan_for(previous: Option<String>) -> RestorePlan {
    match previous {
        Some(text) => RestorePlan::PutBack(text),
        None => RestorePlan::Clear,
    }
}

/// Answers whether the transcript is worth injecting at all.
fn is_injectable(text: &str) -> bool {
    !text.trim().is_empty()
}

/// Pastes text into the focused window through the clipboard.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClipboardInjector;

impl ClipboardInjector {
    /// Builds the injector. It holds no device handle: each dictation opens its own.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl TextInjector for ClipboardInjector {
    fn insert(&self, text: &str) -> Result<(), PortError> {
        if !is_injectable(text) {
            return Err(PortError::Injection(
                "the transcript holds no words".to_owned(),
            ));
        }

        let mut clipboard = Clipboard::new().map_err(|error| {
            PortError::Injection(format!("the clipboard is unavailable: {error}"))
        })?;
        let previous = clipboard.get_text().ok();
        let plan = restore_plan_for(previous);

        // A failed write leaves the clipboard untouched, so there is nothing to put back.
        clipboard.set_text(text).map_err(|error| {
            PortError::Injection(format!("cannot write the clipboard: {error}"))
        })?;

        sleep(CLIPBOARD_SETTLE);
        let pasted = paste_with_keystroke();
        sleep(CLIPBOARD_SETTLE);
        apply_restore(&mut clipboard, plan);

        pasted
    }
}

/// Sends the paste chord, releasing Control even when the chord fails halfway.
fn paste_with_keystroke() -> Result<(), PortError> {
    let mut keyboard = Enigo::new(&Settings::default()).map_err(|error| {
        PortError::Injection(format!("no keyboard backend is available: {error}"))
    })?;

    keyboard
        .key(Key::Control, Direction::Press)
        .map_err(|error| PortError::Injection(format!("cannot press Control: {error}")))?;
    let pasted = keyboard.key(Key::Unicode('v'), Direction::Click);
    let released = keyboard.key(Key::Control, Direction::Release);

    if let Err(error) = released {
        return Err(PortError::Injection(format!(
            "cannot release Control: {error}"
        )));
    }
    pasted.map_err(|error| PortError::Injection(format!("cannot send the paste chord: {error}")))
}

/// Restores the clipboard, logging rather than failing: the text is already in the target window.
fn apply_restore(clipboard: &mut Clipboard, plan: RestorePlan) {
    let outcome = match &plan {
        RestorePlan::PutBack(text) => clipboard.set_text(text.clone()),
        RestorePlan::Clear => clipboard.clear(),
    };
    if let Err(error) = outcome {
        tracing::warn!(%error, "the clipboard was left with the transcript");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_transcript_is_never_injected() {
        assert!(!is_injectable(""));
        assert!(!is_injectable("   \n\t "));
        assert!(is_injectable("hola"));
    }

    #[test]
    fn readable_clipboard_contents_are_put_back() {
        assert_eq!(
            restore_plan_for(Some("lo que había".to_owned())),
            RestorePlan::PutBack("lo que había".to_owned())
        );
    }

    #[test]
    fn an_unreadable_clipboard_is_cleared_instead_of_keeping_the_transcript() {
        assert_eq!(restore_plan_for(None), RestorePlan::Clear);
    }

    #[test]
    fn an_empty_injection_is_rejected_before_touching_the_clipboard() {
        let error = ClipboardInjector::new().insert("   ");
        assert!(matches!(error, Err(PortError::Injection(_))));
    }
}
