//! Hardware description and the real-time priority it implies.

use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};

/// Cores reported by the operating system as physical cores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhysicalCores(NonZeroU32);

impl PhysicalCores {
    /// Builds the value, clamping a zero reading to one core.
    ///
    /// A machine that reports no physical cores is a broken probe, not a 0-core machine.
    #[must_use]
    pub fn new(count: u32) -> Self {
        Self(NonZeroU32::new(count.max(1)).unwrap_or(NonZeroU32::MIN))
    }

    /// Returns the core count.
    #[must_use]
    pub fn get(self) -> u32 {
        self.0.get()
    }
}

/// Cores reported by the operating system as logical cores, with hyper-threading included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LogicalCores(NonZeroU32);

impl LogicalCores {
    /// Builds the value, clamping a zero reading to one core.
    #[must_use]
    pub fn new(count: u32) -> Self {
        Self(NonZeroU32::new(count.max(1)).unwrap_or(NonZeroU32::MIN))
    }

    /// Returns the core count.
    #[must_use]
    pub fn get(self) -> u32 {
        self.0.get()
    }
}

/// Installed memory in mebibytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RamMb(u64);

impl RamMb {
    /// Builds the value from the total installed memory.
    #[must_use]
    pub const fn new(mebibytes: u64) -> Self {
        Self(mebibytes)
    }

    /// Returns the total installed memory.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// How many threads inference may use.
///
/// Never zero, and always fewer than the physical cores, so the accessibility stack keeps a core
/// of its own while a model decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhysicalCoreBudget(usize);

impl PhysicalCoreBudget {
    /// Builds a budget, clamping a zero reading to one thread.
    #[must_use]
    pub fn new(threads: usize) -> Self {
        Self(threads.max(1))
    }

    /// Returns the thread count.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

/// Video memory in mebibytes; zero means "no dedicated memory" or "not reported".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VramMb(u32);

impl VramMb {
    /// Builds the value from a DXGI or sysfs reading.
    #[must_use]
    pub const fn new(mebibytes: u32) -> Self {
        Self(mebibytes)
    }

    /// Returns the video memory size.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Reports whether this is at least the floor required to prefer `fp16`.
    ///
    /// The floor is the `L8` limit in `CONTRACT.md` §9.
    #[must_use]
    pub const fn meets_fp16_floor(self) -> bool {
        self.0 >= FP16_VRAM_FLOOR_MB
    }
}

/// Minimum VRAM, in mebibytes, for a dedicated GPU to be given `fp16` weights.
pub const FP16_VRAM_FLOOR_MB: u32 = 2048;

/// Minimum free memory, in mebibytes, below which `int4` is preferred.
///
/// The floor is the `L9` limit in `CONTRACT.md` §9.
pub const INT4_RAM_FLOOR_MB: u64 = 4096;

/// The class of graphics device the probe found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuClass {
    /// A discrete graphics device with its own memory.
    Dedicated,
    /// Graphics hardware sharing system memory with the CPU.
    Integrated,
    /// No usable graphics device was reported.
    None,
}

impl GpuClass {
    /// Returns the class as a stable lowercase label for logs and IPC payloads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dedicated => "dedicated",
            Self::Integrated => "integrated",
            Self::None => "none",
        }
    }
}

/// The execution provider an inference session will ask the runtime for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComputeBackend {
    /// DirectML, on Windows.
    DirectMl,
    /// Core ML, on macOS.
    CoreMl,
    /// CUDA, on Linux and Windows with an NVIDIA device.
    Cuda,
    /// ROCm, on Linux with an AMD device.
    Rocm,
    /// Plain CPU execution.
    Cpu,
}

impl ComputeBackend {
    /// Reports whether the backend moves work off the CPU.
    #[must_use]
    pub const fn is_accelerated(self) -> bool {
        !matches!(self, Self::Cpu)
    }

    /// Returns the backend as a stable lowercase label for logs and IPC payloads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DirectMl => "directml",
            Self::CoreMl => "coreml",
            Self::Cuda => "cuda",
            Self::Rocm => "rocm",
            Self::Cpu => "cpu",
        }
    }
}

/// What the hardware probe observed, as immutable evidence.
///
/// The value is produced once per session and never re-probed to justify a different
/// decision later; see `CONTRACT.md` §4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    #[serde(rename = "cpuPhysical")]
    cpu_physical: PhysicalCores,
    #[serde(rename = "cpuLogical")]
    cpu_logical: LogicalCores,
    #[serde(rename = "ramTotalMb")]
    total_ram: RamMb,
    #[serde(rename = "gpuClass")]
    gpu_class: GpuClass,
    #[serde(rename = "vramMb")]
    vram: VramMb,
    backend: ComputeBackend,
}

impl HardwareProfile {
    /// Builds a profile from probe readings.
    ///
    /// The backend is derived from the graphics class unless the probe explicitly chose one,
    /// which is why the caller passes it: only the platform adapter knows whether DirectML,
    /// Core ML or CUDA actually loaded.
    #[must_use]
    pub const fn new(
        cpu_physical: PhysicalCores,
        cpu_logical: LogicalCores,
        total_ram: RamMb,
        gpu_class: GpuClass,
        vram: VramMb,
        backend: ComputeBackend,
    ) -> Self {
        Self {
            cpu_physical,
            cpu_logical,
            total_ram,
            gpu_class,
            vram,
            backend,
        }
    }

    /// Returns the physical core count.
    #[must_use]
    pub const fn cpu_physical(&self) -> PhysicalCores {
        self.cpu_physical
    }

    /// Returns the logical core count.
    #[must_use]
    pub const fn cpu_logical(&self) -> LogicalCores {
        self.cpu_logical
    }

    /// Returns the installed memory.
    #[must_use]
    pub const fn total_ram(&self) -> RamMb {
        self.total_ram
    }

    /// Returns the graphics class.
    #[must_use]
    pub const fn gpu_class(&self) -> GpuClass {
        self.gpu_class
    }

    /// Returns the video memory size.
    #[must_use]
    pub const fn vram(&self) -> VramMb {
        self.vram
    }

    /// Returns the execution provider the engine will request.
    #[must_use]
    pub const fn backend(&self) -> ComputeBackend {
        self.backend
    }

    /// Answers whether this machine should be given half-precision weights.
    ///
    /// True only for a dedicated graphics device whose own memory clears the `fp16` floor; an
    /// integrated device sharing system memory is never treated as dedicated.
    #[must_use]
    pub fn prefers_half_precision_weights(&self) -> bool {
        self.gpu_class == GpuClass::Dedicated && self.vram.meets_fp16_floor()
    }

    /// Returns the thread budget inference may use, derived from physical cores.
    ///
    /// Half of the physical cores and never fewer than one, so a screen reader always keeps a
    /// core to itself; this is the `L10` limit in `CONTRACT.md` §9.
    #[must_use]
    pub fn inference_thread_budget(&self) -> PhysicalCoreBudget {
        PhysicalCoreBudget::new(usize::try_from(self.cpu_physical.get() / 2).unwrap_or(1))
    }
}

/// A model's suitability for real-time dictation on a specific machine.
///
/// The score is only ever compared against another score produced for the same
/// [`HardwareProfile`], and it always carries the reasons that produced it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimePriorityScore {
    points: u32,
    reasons: Vec<String>,
}

impl RealtimePriorityScore {
    /// Builds a score from accumulated points and their explanations.
    #[must_use]
    pub fn new(points: u32, reasons: Vec<String>) -> Self {
        Self { points, reasons }
    }

    /// Returns the accumulated points.
    #[must_use]
    pub const fn points(&self) -> u32 {
        self.points
    }

    /// Returns the explanations, in the order they contributed.
    #[must_use]
    pub fn reasons(&self) -> &[String] {
        &self.reasons
    }
}

impl PartialOrd for RealtimePriorityScore {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for RealtimePriorityScore {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.points.cmp(&other.points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(physical: u32, logical: u32) -> HardwareProfile {
        HardwareProfile::new(
            PhysicalCores::new(physical),
            LogicalCores::new(logical),
            RamMb::new(16_384),
            GpuClass::Integrated,
            VramMb::new(512),
            ComputeBackend::Cpu,
        )
    }

    #[test]
    fn inference_budget_uses_half_of_the_physical_cores() {
        assert_eq!(profile(8, 16).inference_thread_budget().get(), 4);
        assert_eq!(profile(16, 32).inference_thread_budget().get(), 8);
    }

    #[test]
    fn inference_budget_never_reaches_zero() {
        assert_eq!(profile(1, 1).inference_thread_budget().get(), 1);
        assert_eq!(profile(2, 4).inference_thread_budget().get(), 1);
        assert_eq!(PhysicalCoreBudget::new(0).get(), 1);
    }

    #[test]
    fn half_precision_needs_a_dedicated_device_above_the_vram_floor() {
        let dedicated = HardwareProfile::new(
            PhysicalCores::new(8),
            LogicalCores::new(16),
            RamMb::new(32_768),
            GpuClass::Dedicated,
            VramMb::new(8192),
            ComputeBackend::DirectMl,
        );
        assert!(dedicated.prefers_half_precision_weights());

        let integrated = HardwareProfile::new(
            PhysicalCores::new(8),
            LogicalCores::new(16),
            RamMb::new(16_384),
            GpuClass::Integrated,
            VramMb::new(8192),
            ComputeBackend::Cpu,
        );
        assert!(!integrated.prefers_half_precision_weights());

        let small = HardwareProfile::new(
            PhysicalCores::new(8),
            LogicalCores::new(16),
            RamMb::new(16_384),
            GpuClass::Dedicated,
            VramMb::new(1024),
            ComputeBackend::DirectMl,
        );
        assert!(!small.prefers_half_precision_weights());
    }

    #[test]
    fn zero_cores_from_a_broken_probe_clamp_to_one() {
        assert_eq!(PhysicalCores::new(0).get(), 1);
        assert_eq!(LogicalCores::new(0).get(), 1);
    }

    #[test]
    fn fp16_floor_is_inclusive() {
        assert!(!VramMb::new(2047).meets_fp16_floor());
        assert!(VramMb::new(2048).meets_fp16_floor());
        assert!(VramMb::new(8192).meets_fp16_floor());
    }

    #[test]
    fn scores_order_by_points() {
        let low = RealtimePriorityScore::new(10, vec!["batch".to_owned()]);
        let high = RealtimePriorityScore::new(30, vec!["streaming".to_owned()]);
        assert!(high > low);
    }
}
