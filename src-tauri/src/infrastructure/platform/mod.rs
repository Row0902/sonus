//! Platform adapters, chosen at compile time.
//!
//! This module is the single place allowed to branch on the target operating system
//! (`CONTRACT.md` §3, limit L1). Adding a platform means adding one module and one re-export;
//! `domain` and `application` stay untouched.

use crate::domain::ports::PlatformNotifier;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{LinuxHardwareProbe, LinuxNotifier};
#[cfg(target_os = "macos")]
pub use macos::{MacosHardwareProbe, MacosNotifier};
#[cfg(target_os = "windows")]
pub use windows::{WindowsHardwareProbe, WindowsNotifier};

/// The hardware probe this target uses, so callers never branch on the operating system.
#[cfg(target_os = "linux")]
pub type ActiveHardwareProbe = LinuxHardwareProbe;
/// The hardware probe this target uses, so callers never branch on the operating system.
#[cfg(target_os = "macos")]
pub type ActiveHardwareProbe = MacosHardwareProbe;
/// The hardware probe this target uses, so callers never branch on the operating system.
#[cfg(target_os = "windows")]
pub type ActiveHardwareProbe = WindowsHardwareProbe;

/// Builds the accessibility notifier bound to the window that carries the interface.
///
/// Window handles are platform data, so the branch lives here and `lib.rs` asks for a trait
/// object. A platform without a notifier yet returns one that reports the gap instead of
/// pretending the announcement happened.
#[must_use]
pub fn notifier_for_window(window: &tauri::WebviewWindow) -> std::sync::Arc<dyn PlatformNotifier> {
    #[cfg(target_os = "windows")]
    {
        match window.hwnd() {
            Ok(hwnd) => std::sync::Arc::new(WindowsNotifier::from_raw(hwnd.0 as isize)),
            Err(error) => {
                tracing::warn!(%error, "the window exposes no handle; announcements are disabled");
                std::sync::Arc::new(UnavailableNotifier)
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        let _ = window;
        std::sync::Arc::new(LinuxNotifier)
    }

    #[cfg(target_os = "macos")]
    {
        let _ = window;
        std::sync::Arc::new(MacosNotifier)
    }
}

/// Returns a notifier that reports the gap, for a window that could not be resolved.
#[must_use]
pub fn unavailable_notifier() -> std::sync::Arc<dyn PlatformNotifier> {
    std::sync::Arc::new(UnavailableNotifier)
}

/// Stands in when the platform cannot bind a notifier.
struct UnavailableNotifier;

impl PlatformNotifier for UnavailableNotifier {
    fn announce(
        &self,
        _announcement: &crate::domain::dictation::Announcement,
    ) -> Result<(), crate::domain::ports::PortError> {
        Err(crate::domain::ports::PortError::Notification(
            "no accessibility notifier is bound to this window".to_owned(),
        ))
    }
}
