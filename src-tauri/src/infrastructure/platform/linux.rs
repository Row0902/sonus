//! Linux adapters: structural only, until the Wayland/X11 and AT-SPI work lands.
//!
//! Every call reports the gap with the concrete next step instead of returning a fabricated
//! reading, so a future implementation replaces one function body and nothing else moves.

use crate::domain::dictation::Announcement;
use crate::domain::hardware::HardwareProfile;
use crate::domain::ports::{HardwareProbe, PlatformNotifier, PortError};

/// Reads CPU, memory and graphics information on Linux.
///
/// The real implementation reads `/sys/class/drm/card*/device/mem_info_vram_total` for video
/// memory and `sysinfo` for the rest.
pub struct LinuxHardwareProbe;

#[async_trait::async_trait]
impl HardwareProbe for LinuxHardwareProbe {
    async fn probe(&self) -> Result<HardwareProfile, PortError> {
        Err(PortError::Hardware(
            "the Linux hardware probe is not implemented yet; read /sys/class/drm next".to_owned(),
        ))
    }
}

/// Announces dictation state to Orca through AT-SPI.
///
/// The real implementation connects to the accessibility bus and emits an
/// `org.a11y.atspi.Event.Object` property change.
pub struct LinuxNotifier;

impl PlatformNotifier for LinuxNotifier {
    fn announce(&self, _announcement: &Announcement) -> Result<(), PortError> {
        Err(PortError::Notification(
            "the Linux notifier is not implemented yet; emit an AT-SPI event next".to_owned(),
        ))
    }
}
