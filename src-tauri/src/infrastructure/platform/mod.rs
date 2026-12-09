//! Platform adapters, chosen at compile time.
//!
//! This module is the single place allowed to branch on the target operating system
//! (`CONTRACT.md` §3, limit L1). Adding a platform means adding one module and one re-export;
//! `domain` and `application` stay untouched.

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
