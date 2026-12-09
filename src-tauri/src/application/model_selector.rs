//! Ranks model repositories for real-time dictation on one specific machine.
//!
//! The ranking is a pure function of the manifest and the hardware profile, so it is testable
//! without a GPU, an ONNX runtime or a network. `CONTRACT.md` §7 states the rules; limits L8,
//! L9 and L10 calibrate them.

use crate::domain::hardware::{
    GpuClass, HardwareProfile, INT4_RAM_FLOOR_MB, RamMb, RealtimePriorityScore,
};
use crate::domain::model::{ModelManifest, QuantizationVariant};

/// Points awarded for an architecture that emits partial hypotheses while the user speaks.
const STREAMING_POINTS: u32 = 100;

/// Points awarded when the manifest carries the quantization this machine prefers.
const PREFERRED_QUANTIZATION_POINTS: u32 = 40;

/// Points removed when the preferred quantization is unavailable but a usable one exists.
const FALLBACK_QUANTIZATION_PENALTY: u32 = 25;

/// Points awarded when the manifest ships an ONNX graph at all.
const GRAPH_PRESENT_POINTS: u32 = 30;

/// Points removed when a manifest cannot be executed, which pushes it below every runnable one.
const UNRUNNABLE_PENALTY: u32 = 1_000;

/// One manifest with the score that ranked it, so the UI can explain the order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedModel {
    manifest: ModelManifest,
    score: RealtimePriorityScore,
}

impl RankedModel {
    /// Builds a ranked entry.
    #[must_use]
    pub const fn new(manifest: ModelManifest, score: RealtimePriorityScore) -> Self {
        Self { manifest, score }
    }

    /// Returns the manifest.
    #[must_use]
    pub const fn manifest(&self) -> &ModelManifest {
        &self.manifest
    }

    /// Returns the score that produced this position.
    #[must_use]
    pub const fn score(&self) -> &RealtimePriorityScore {
        &self.score
    }
}

/// Answers which weight variant this machine should run.
///
/// A dedicated device above the `fp16` floor gets half precision; under memory pressure the
/// smallest quantized variant wins (`L9`); every other machine gets 8-bit weights.
#[must_use]
pub fn preferred_quantization_for(
    profile: &HardwareProfile,
    free_ram: RamMb,
) -> QuantizationVariant {
    if profile.prefers_half_precision_weights() {
        return QuantizationVariant::Fp16;
    }
    if free_ram.get() < INT4_RAM_FLOOR_MB {
        return QuantizationVariant::Int4;
    }
    QuantizationVariant::Int8
}

/// Ranks every manifest for this machine and returns the best candidate first.
///
/// Ties break on the repository identifier so the order is stable across runs and two
/// identical machines show the same list.
#[must_use]
pub fn select_lowest_latency_quantization_for(
    profile: &HardwareProfile,
    free_ram: RamMb,
    manifests: &[ModelManifest],
) -> Vec<RankedModel> {
    let preferred = preferred_quantization_for(profile, free_ram);
    let mut ranked: Vec<RankedModel> = manifests
        .iter()
        .map(|manifest| rank_one(manifest, profile, free_ram, preferred))
        .collect();

    ranked.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.manifest.repo_id().cmp(right.manifest.repo_id()))
    });
    ranked
}

/// Scores one manifest, accumulating the reason for every contribution.
fn rank_one(
    manifest: &ModelManifest,
    profile: &HardwareProfile,
    free_ram: RamMb,
    preferred: QuantizationVariant,
) -> RankedModel {
    let mut points = 0_u32;
    let mut reasons = Vec::new();

    award_architecture_points(manifest, &mut points, &mut reasons);
    award_quantization_points(manifest, preferred, &mut points, &mut reasons);
    award_executability_points(manifest, &mut points, &mut reasons);
    record_machine_context(profile, free_ram, &mut reasons);

    RankedModel::new(
        manifest.clone(),
        RealtimePriorityScore::new(points, reasons),
    )
}

/// Rewards partial hypotheses, which is what makes the tail latency feel short.
fn award_architecture_points(
    manifest: &ModelManifest,
    points: &mut u32,
    reasons: &mut Vec<String>,
) {
    if manifest.architecture().is_streaming() {
        *points += STREAMING_POINTS;
        reasons.push(format!("streaming architecture (+{STREAMING_POINTS})"));
    } else {
        reasons.push("batch architecture (+0)".to_owned());
    }
}

/// Rewards the variant this machine can execute fastest.
fn award_quantization_points(
    manifest: &ModelManifest,
    preferred: QuantizationVariant,
    points: &mut u32,
    reasons: &mut Vec<String>,
) {
    let offered = manifest.quantization();
    if offered == preferred {
        *points += PREFERRED_QUANTIZATION_POINTS;
        reasons.push(format!(
            "{} matches this machine (+{PREFERRED_QUANTIZATION_POINTS})",
            offered.as_str()
        ));
    } else if offered == QuantizationVariant::Fp16 {
        *points = points.saturating_sub(FALLBACK_QUANTIZATION_PENALTY);
        reasons.push(format!(
            "fp16 needs a dedicated device above the vram floor (-{FALLBACK_QUANTIZATION_PENALTY})"
        ));
    } else {
        *points = points.saturating_sub(FALLBACK_QUANTIZATION_PENALTY);
        reasons.push(format!(
            "{} is a fallback for {} (-{FALLBACK_QUANTIZATION_PENALTY})",
            offered.as_str(),
            preferred.as_str()
        ));
    }
}

/// Rewards a manifest that actually ships a graph, and buries one that cannot run.
fn award_executability_points(
    manifest: &ModelManifest,
    points: &mut u32,
    reasons: &mut Vec<String>,
) {
    if manifest.has_onnx_graph() {
        *points += GRAPH_PRESENT_POINTS;
        reasons.push(format!("ONNX graph present (+{GRAPH_PRESENT_POINTS})"));
    } else {
        *points = points.saturating_sub(UNRUNNABLE_PENALTY);
        reasons.push(format!("no ONNX graph (-{UNRUNNABLE_PENALTY})"));
    }
}

/// Records why this machine produced the preference, so the list explains itself.
fn record_machine_context(profile: &HardwareProfile, free_ram: RamMb, reasons: &mut Vec<String>) {
    reasons.push(format!(
        "machine: {} graphics, {} MiB vram, {} MiB free ram",
        profile.gpu_class().as_str(),
        profile.vram().get(),
        free_ram.get()
    ));
    if profile.gpu_class() == GpuClass::None {
        reasons.push("no graphics device reported; every variant runs on the cpu".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hardware::{ComputeBackend, LogicalCores, PhysicalCores, VramMb};
    use crate::domain::model::{AsrArchitecture, ByteCount, ModelFile, RepoId};

    fn machine(gpu: GpuClass, vram_mb: u32) -> HardwareProfile {
        HardwareProfile::new(
            PhysicalCores::new(8),
            LogicalCores::new(16),
            RamMb::new(16_384),
            gpu,
            VramMb::new(vram_mb),
            ComputeBackend::Cpu,
        )
    }

    fn manifest(
        repo: &str,
        architecture: AsrArchitecture,
        quantization: QuantizationVariant,
    ) -> ModelManifest {
        ModelManifest::new(
            RepoId::parse(repo).expect("valid repository id"),
            architecture,
            quantization,
            vec![ModelFile::new(
                "encoder-model.int8.onnx".to_owned(),
                ByteCount::new(1_024),
            )],
        )
    }

    #[test]
    fn a_dedicated_device_above_the_floor_prefers_half_precision() {
        let profile = machine(GpuClass::Dedicated, 8_192);
        assert_eq!(
            preferred_quantization_for(&profile, RamMb::new(16_384)),
            QuantizationVariant::Fp16
        );
    }

    #[test]
    fn a_cpu_only_machine_prefers_eight_bit_weights() {
        let profile = machine(GpuClass::Integrated, 512);
        assert_eq!(
            preferred_quantization_for(&profile, RamMb::new(16_384)),
            QuantizationVariant::Int8
        );
    }

    #[test]
    fn memory_pressure_prefers_four_bit_weights() {
        let profile = machine(GpuClass::Integrated, 512);
        assert_eq!(
            preferred_quantization_for(&profile, RamMb::new(4095)),
            QuantizationVariant::Int4
        );
        assert_eq!(
            preferred_quantization_for(&profile, RamMb::new(4096)),
            QuantizationVariant::Int8
        );
    }

    #[test]
    fn a_dedicated_device_below_the_vram_floor_falls_back_to_quantized_weights() {
        let profile = machine(GpuClass::Dedicated, 2_047);
        assert_eq!(
            preferred_quantization_for(&profile, RamMb::new(16_384)),
            QuantizationVariant::Int8
        );
    }

    #[test]
    fn streaming_outranks_batch_on_the_same_machine() {
        let profile = machine(GpuClass::Integrated, 512);
        let candidates = vec![
            manifest(
                "vendor/batch-model",
                AsrArchitecture::Batch,
                QuantizationVariant::Int8,
            ),
            manifest(
                "vendor/streaming-model",
                AsrArchitecture::Streaming,
                QuantizationVariant::Int8,
            ),
        ];

        let ranked =
            select_lowest_latency_quantization_for(&profile, RamMb::new(16_384), &candidates);

        assert_eq!(ranked.len(), 2);
        assert_eq!(
            ranked
                .first()
                .map(|entry| entry.manifest().repo_id().as_str()),
            Some("vendor/streaming-model")
        );
        assert!(
            ranked.first().map(|entry| entry.score().points())
                > ranked.get(1).map(|entry| entry.score().points())
        );
    }

    #[test]
    fn the_preferred_quantization_breaks_a_tie_between_equal_architectures() {
        let profile = machine(GpuClass::Integrated, 512);
        let candidates = vec![
            manifest(
                "vendor/model-int4",
                AsrArchitecture::Streaming,
                QuantizationVariant::Int4,
            ),
            manifest(
                "vendor/model-int8",
                AsrArchitecture::Streaming,
                QuantizationVariant::Int8,
            ),
        ];

        let ranked =
            select_lowest_latency_quantization_for(&profile, RamMb::new(16_384), &candidates);

        assert_eq!(
            ranked.first().map(|entry| entry.manifest().quantization()),
            Some(QuantizationVariant::Int8)
        );
    }

    #[test]
    fn a_manifest_without_a_graph_is_ranked_last_and_says_why() {
        let profile = machine(GpuClass::Integrated, 512);
        let runnable = manifest(
            "vendor/runnable",
            AsrArchitecture::Streaming,
            QuantizationVariant::Int8,
        );
        let empty = ModelManifest::new(
            RepoId::parse("vendor/no-graph").expect("valid repository id"),
            AsrArchitecture::Streaming,
            QuantizationVariant::Int8,
            vec![ModelFile::new("README.md".to_owned(), ByteCount::new(10))],
        );

        let ranked = select_lowest_latency_quantization_for(
            &profile,
            RamMb::new(16_384),
            &[empty, runnable],
        );

        assert_eq!(
            ranked
                .get(1)
                .map(|entry| entry.manifest().repo_id().as_str()),
            Some("vendor/no-graph")
        );
        let reasons = ranked
            .get(1)
            .map(|entry| entry.score().reasons())
            .unwrap_or_default();
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains("no ONNX graph"))
        );
    }

    #[test]
    fn equal_scores_break_on_the_repository_identifier() {
        let profile = machine(GpuClass::Integrated, 512);
        let candidates = vec![
            manifest(
                "vendor/zeta",
                AsrArchitecture::Streaming,
                QuantizationVariant::Int8,
            ),
            manifest(
                "vendor/alpha",
                AsrArchitecture::Streaming,
                QuantizationVariant::Int8,
            ),
        ];

        let ranked =
            select_lowest_latency_quantization_for(&profile, RamMb::new(16_384), &candidates);

        assert_eq!(
            ranked
                .first()
                .map(|entry| entry.manifest().repo_id().as_str()),
            Some("vendor/alpha")
        );
    }
}
