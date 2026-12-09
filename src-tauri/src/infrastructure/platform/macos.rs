//! macOS adapters: structural only, until the Metal/Core ML and NSAccessibility work lands.
//!
//! Every call reports the gap with the concrete next step instead of returning a fabricated
//! reading, so a future implementation replaces one function body and nothing else moves.

use crate::domain::dictation::Announcement;
use crate::domain::hardware::HardwareProfile;
use crate::domain::ports::{HardwareProbe, PlatformNotifier, PortError};

/// Reads CPU, memory and graphics information on macOS.
///
/// The real implementation asks Metal for the device's recommended working set size and
/// `sysinfo` for the rest.
pub struct MacosHardwareProbe;

#[async_trait::async_trait]
impl HardwareProbe for MacosHardwareProbe {
    async fn probe(&self) -> Result<HardwareProfile, PortError> {
        Err(PortError::Hardware(
            "the macOS hardware probe is not implemented yet; read the Metal device next"
                .to_owned(),
        ))
    }
}

/// Announces dictation state to VoiceOver through NSAccessibility.
///
/// The real implementation posts an `NSAccessibilityAnnouncementRequested` notification on the
/// application element.
pub struct MacosNotifier;

impl PlatformNotifier for MacosNotifier {
    fn announce(&self, _announcement: &Announcement) -> Result<(), PortError> {
        Err(PortError::Notification(
            "the macOS notifier is not implemented yet; post NSAccessibilityAnnouncementRequested next"
                .to_owned(),
        ))
    }
}
