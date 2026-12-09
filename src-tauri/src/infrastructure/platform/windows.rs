//! Windows adapters: a DXGI graphics probe and UI Automation announcements.
//!
//! The probe answers what the machine is, once per session; it never re-reads the hardware to
//! justify a later decision (`CONTRACT.md` §5).

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::UI::Accessibility::{
    NotificationKind, NotificationKind_Other, NotificationProcessing,
    NotificationProcessing_ImportantMostRecent, NotificationProcessing_MostRecent,
    UiaHostProviderFromHwnd, UiaRaiseNotificationEvent,
};
use windows::core::BSTR;

use crate::domain::dictation::{Announcement, Urgency};
use crate::domain::hardware::{
    ComputeBackend, GpuClass, HardwareProfile, LogicalCores, PhysicalCores, RamMb, VramMb,
};
use crate::domain::ports::{HardwareProbe, PlatformNotifier, PortError};

/// Bytes in one mebibyte.
const MEBIBYTE: u64 = 1024 * 1024;

/// What one DXGI adapter reports, reduced to the fields the domain cares about.
struct GraphicsReadings {
    dedicated_video_bytes: u64,
    shared_system_bytes: u64,
    is_software: bool,
}

/// Reads the machine's CPU, memory and graphics information through `sysinfo` and DXGI.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsHardwareProbe;

impl WindowsHardwareProbe {
    /// Builds a probe. The value is stateless; probing happens on each call.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

#[async_trait::async_trait]
impl HardwareProbe for WindowsHardwareProbe {
    async fn probe(&self) -> Result<HardwareProfile, PortError> {
        let (physical, logical, ram) = read_processor_and_memory()?;
        let readings = read_graphics_readings();
        let primary = pick_primary_adapter(&readings);
        let gpu_class = classify_graphics_adapter_from(primary);
        let vram =
            vram_from_dedicated_bytes(primary.map_or(0, |adapter| adapter.dedicated_video_bytes));

        Ok(HardwareProfile::new(
            physical,
            logical,
            ram,
            gpu_class,
            vram,
            backend_for(gpu_class),
        ))
    }
}

/// Announces dictation state to NVDA and Narrator through UI Automation.
///
/// Holds the raw window handle rather than `HWND` so the type stays `Send + Sync`, which the
/// port requires: `HWND` wraps a raw pointer.
pub struct WindowsNotifier {
    raw_hwnd: isize,
}

impl WindowsNotifier {
    /// Builds a notifier bound to the window whose accessibility tree will carry the message.
    #[must_use]
    pub fn new(hwnd: HWND) -> Self {
        Self {
            raw_hwnd: hwnd.0 as isize,
        }
    }

    /// Builds a notifier from a raw handle value, which is how a host framework hands one over.
    #[must_use]
    pub const fn from_raw(raw_hwnd: isize) -> Self {
        Self { raw_hwnd }
    }
}

impl PlatformNotifier for WindowsNotifier {
    fn announce(&self, announcement: &Announcement) -> Result<(), PortError> {
        raise_uia_notification(self.raw_hwnd, announcement)
    }
}

/// Reads physical cores, logical cores and installed memory.
fn read_processor_and_memory() -> Result<(PhysicalCores, LogicalCores, RamMb), PortError> {
    let physical = sysinfo::System::physical_core_count()
        .map_err(|error| PortError::Hardware(format!("cannot count physical cores: {error}")))?;
    let system = sysinfo::System::new_all()
        .map_err(|error| PortError::Hardware(format!("cannot read the machine: {error}")))?;
    let logical = system.cpus().len();
    let total_bytes = system.total_memory();

    let physical = u32::try_from(physical).map_err(|error| {
        PortError::Hardware(format!("implausible physical core count: {error}"))
    })?;
    let logical = u32::try_from(logical)
        .map_err(|error| PortError::Hardware(format!("implausible logical core count: {error}")))?;

    Ok((
        PhysicalCores::new(physical),
        LogicalCores::new(logical),
        RamMb::new(mebibytes_from(total_bytes)),
    ))
}

/// Enumerates the DXGI adapters, stopping when DXGI reports no further adapter.
///
/// A machine with no usable adapter yields an empty list rather than an error: "no graphics
/// device" is a supported state, not a probe failure.
#[expect(
    unsafe_code,
    reason = "DXGI adapter enumeration is a Win32 API whose results only the driver can provide"
)]
fn read_graphics_readings() -> Vec<GraphicsReadings> {
    let mut readings = Vec::new();

    // SAFETY: CreateDXGIFactory1 writes only into the out-parameter it owns and hands back a COM
    // interface; that interface is released when `factory` drops at the end of this function.
    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        Ok(factory) => factory,
        Err(error) => {
            tracing::warn!(%error, "dxgi factory unavailable; reporting no dedicated graphics");
            return readings;
        }
    };

    let mut index = 0_u32;
    loop {
        // SAFETY: EnumAdapters1 reports DXGI_ERROR_NOT_FOUND past the last adapter, which the
        // Result surfaces as Err; the returned interface lives as long as `adapter`.
        let adapter = match unsafe { factory.EnumAdapters1(index) } {
            Ok(adapter) => adapter,
            Err(_) => break,
        };
        // SAFETY: GetDesc1 fills a plain descriptor for an interface that is still alive here.
        if let Ok(descriptor) = unsafe { adapter.GetDesc1() } {
            readings.push(GraphicsReadings {
                dedicated_video_bytes: descriptor.DedicatedVideoMemory as u64,
                shared_system_bytes: descriptor.SharedSystemMemory as u64,
                is_software: descriptor.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
            });
        }
        index = index.saturating_add(1);
    }

    readings
}

/// Chooses the adapter with the most dedicated memory, which is the one inference would use.
fn pick_primary_adapter(readings: &[GraphicsReadings]) -> Option<&GraphicsReadings> {
    readings
        .iter()
        .max_by_key(|adapter| adapter.dedicated_video_bytes)
}

/// Classifies the chosen adapter the way the domain model describes it.
fn classify_graphics_adapter_from(primary: Option<&GraphicsReadings>) -> GpuClass {
    match primary {
        Some(adapter) if adapter.is_software => GpuClass::None,
        Some(adapter) if adapter.dedicated_video_bytes > 0 => GpuClass::Dedicated,
        Some(adapter) if adapter.shared_system_bytes > 0 => GpuClass::Integrated,
        Some(_) | None => GpuClass::None,
    }
}

/// Chooses the execution provider the probe will ask for.
///
/// DirectML is requested whenever a hardware adapter exists. Whether the DirectML provider
/// actually loads is proven in the inference phase, never here.
fn backend_for(gpu_class: GpuClass) -> ComputeBackend {
    match gpu_class {
        GpuClass::Dedicated | GpuClass::Integrated => ComputeBackend::DirectMl,
        GpuClass::None => ComputeBackend::Cpu,
    }
}

/// Converts a byte count to whole mebibytes.
fn mebibytes_from(bytes: u64) -> u64 {
    bytes / MEBIBYTE
}

/// Converts dedicated video memory to the domain's `VramMb`, saturating instead of wrapping.
fn vram_from_dedicated_bytes(bytes: u64) -> VramMb {
    VramMb::new(u32::try_from(mebibytes_from(bytes)).unwrap_or(u32::MAX))
}

/// Maps announcement urgency to the UI Automation processing hint.
fn processing_for(urgency: Urgency) -> NotificationProcessing {
    match urgency {
        Urgency::Polite => NotificationProcessing_MostRecent,
        Urgency::Assertive => NotificationProcessing_ImportantMostRecent,
    }
}

/// Raises one UI Automation notification for the window.
#[expect(
    unsafe_code,
    reason = "UIA notification and host-provider calls are Win32 exports that require unsafe"
)]
fn raise_uia_notification(raw_hwnd: isize, announcement: &Announcement) -> Result<(), PortError> {
    let hwnd = HWND(raw_hwnd as *mut core::ffi::c_void);

    // SAFETY: the handle is a live top-level window handle supplied by the caller at
    // construction, and the returned provider is owned by `provider` for the call below.
    let provider = unsafe { UiaHostProviderFromHwnd(hwnd) }.map_err(|error| {
        PortError::Notification(format!("uia host provider unavailable: {error}"))
    })?;

    let kind: NotificationKind = NotificationKind_Other;
    let text = BSTR::from(announcement.message());
    let activity = BSTR::from("sonus.dictation");

    // SAFETY: the provider outlives the call, and both BSTR arguments are alive for its duration.
    unsafe {
        UiaRaiseNotificationEvent(
            &provider,
            kind,
            processing_for(announcement.urgency()),
            &text,
            &activity,
        )
    }
    .map_err(|error| PortError::Notification(format!("uia notification rejected: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probing_this_machine_reports_a_usable_profile() {
        let profile = WindowsHardwareProbe::new()
            .probe()
            .await
            .expect("a Windows 11 machine must answer the probe");

        assert!(profile.cpu_physical().get() >= 1);
        assert!(profile.cpu_logical().get() >= 1);
        assert!(profile.total_ram().get() > 0);
        assert!(profile.inference_thread_budget().get() >= 1);
    }

    fn adapter(dedicated: u64, shared: u64, is_software: bool) -> GraphicsReadings {
        GraphicsReadings {
            dedicated_video_bytes: dedicated,
            shared_system_bytes: shared,
            is_software,
        }
    }

    #[test]
    fn mebibytes_are_whole_units_of_one_mebibyte() {
        assert_eq!(mebibytes_from(0), 0);
        assert_eq!(mebibytes_from(MEBIBYTE - 1), 0);
        assert_eq!(mebibytes_from(MEBIBYTE), 1);
        assert_eq!(mebibytes_from(8 * 1024 * MEBIBYTE), 8_192);
    }

    #[test]
    fn dedicated_video_memory_above_four_gibibytes_saturates_instead_of_wrapping() {
        let vram = vram_from_dedicated_bytes(u32::MAX as u64 * MEBIBYTE + MEBIBYTE);
        assert_eq!(vram.get(), u32::MAX);
    }

    #[test]
    fn a_software_adapter_is_never_treated_as_a_graphics_device() {
        let software = adapter(8 * 1024 * MEBIBYTE, 0, true);
        assert_eq!(
            classify_graphics_adapter_from(Some(&software)),
            GpuClass::None
        );
    }

    #[test]
    fn dedicated_memory_marks_a_discrete_device() {
        let discrete = adapter(8 * 1024 * MEBIBYTE, 512 * MEBIBYTE, false);
        assert_eq!(
            classify_graphics_adapter_from(Some(&discrete)),
            GpuClass::Dedicated
        );
    }

    #[test]
    fn shared_memory_only_marks_an_integrated_device() {
        let integrated = adapter(0, 4 * 1024 * MEBIBYTE, false);
        assert_eq!(
            classify_graphics_adapter_from(Some(&integrated)),
            GpuClass::Integrated
        );
    }

    #[test]
    fn no_adapter_is_reported_as_none() {
        assert_eq!(classify_graphics_adapter_from(None), GpuClass::None);
        let empty = adapter(0, 0, false);
        assert_eq!(classify_graphics_adapter_from(Some(&empty)), GpuClass::None);
    }

    #[test]
    fn the_adapter_with_the_most_dedicated_memory_wins() {
        let readings = vec![
            adapter(2 * 1024 * MEBIBYTE, 0, false),
            adapter(16 * 1024 * MEBIBYTE, 0, false),
            adapter(0, 4 * 1024 * MEBIBYTE, false),
        ];
        let primary = pick_primary_adapter(&readings);
        assert_eq!(
            primary.map(|it| it.dedicated_video_bytes),
            Some(16 * 1024 * MEBIBYTE)
        );
    }

    #[test]
    fn an_absent_graphics_device_falls_back_to_the_cpu() {
        assert_eq!(backend_for(GpuClass::None), ComputeBackend::Cpu);
        assert_eq!(backend_for(GpuClass::Dedicated), ComputeBackend::DirectMl);
        assert_eq!(backend_for(GpuClass::Integrated), ComputeBackend::DirectMl);
    }

    #[test]
    fn an_assertive_announcement_asks_uia_to_interrupt() {
        assert_eq!(
            processing_for(Urgency::Assertive),
            NotificationProcessing_ImportantMostRecent
        );
        assert_eq!(
            processing_for(Urgency::Polite),
            NotificationProcessing_MostRecent
        );
    }
}
