//! Parakeet / Nemotron ONNX adapter, compiled only with the `asr-onnx` feature.
//!
//! The transcription itself is synchronous and CPU-bound, so [`AsrEngine::finish`] hands it to
//! `spawn_blocking` instead of occupying a runtime thread; that is what keeps the interface and a
//! screen reader responsive while a model decodes.

use std::path::{Path, PathBuf};

use parakeet_rs::{ExecutionConfig, ExecutionProvider, Parakeet, TimestampMode, Transcriber as _};

use crate::domain::audio::{AudioFrame, SAMPLE_RATE_HZ, Transcript, TranscriptionEvent};
use crate::domain::hardware::{ComputeBackend, HardwareProfile, PhysicalCoreBudget};
use crate::domain::model::{ModelManifest, RepoId};
use crate::domain::ports::{AsrEngine, PortError};

/// Recognizes speech with a local ONNX checkpoint.
pub struct ParakeetEngine {
    models_root: PathBuf,
    budget: PhysicalCoreBudget,
    backend: ComputeBackend,
    transcriber: Option<Parakeet>,
    buffered: Vec<f32>,
}

impl ParakeetEngine {
    /// Binds the engine to the models directory and the machine's inference budget.
    ///
    /// Nothing is loaded until [`AsrEngine::load`], so constructing the engine costs nothing.
    #[must_use]
    pub fn new(models_root: PathBuf, hardware: Option<&HardwareProfile>) -> Self {
        Self {
            models_root,
            budget: hardware.map_or_else(
                || PhysicalCoreBudget::new(1),
                HardwareProfile::inference_thread_budget,
            ),
            backend: hardware.map_or(ComputeBackend::Cpu, HardwareProfile::backend),
            transcriber: None,
            buffered: Vec::new(),
        }
    }

    /// Returns how many samples are waiting to be transcribed.
    #[must_use]
    pub fn buffered_samples(&self) -> usize {
        self.buffered.len()
    }

    /// Builds the runtime configuration for this machine.
    ///
    /// `ModelConfig` is non-exhaustive, so the builder is the only way to fill it from outside the
    /// crate; the thread budget is the `L10` limit in `CONTRACT.md` §9.
    fn execution_config(&self) -> ExecutionConfig {
        ExecutionConfig::default()
            .with_execution_provider(provider_for(self.backend))
            .with_intra_threads(self.budget.get())
            .with_inter_threads(1)
    }
}

/// Maps the domain backend to the provider this build can actually create.
///
/// The crate only exposes `Cuda` and `CoreML` when its own `cuda` or `coreml` feature is on, so a
/// Windows build without them falls back to the CPU provider rather than naming a variant that
/// does not exist. Enabling those features on their platforms is what makes the branch live.
fn provider_for(backend: ComputeBackend) -> ExecutionProvider {
    match backend {
        ComputeBackend::DirectMl => ExecutionProvider::DirectML,
        ComputeBackend::CoreMl
        | ComputeBackend::Cuda
        | ComputeBackend::Rocm
        | ComputeBackend::Cpu => ExecutionProvider::Cpu,
    }
}

/// Resolves the directory a downloaded repository occupies under the models root.
///
/// The repository id is validated when it is parsed, so this join cannot escape the models
/// directory; the owner segment keeps two repositories with the same name apart.
#[must_use]
pub fn model_directory_for(models_root: &Path, repo: &RepoId) -> PathBuf {
    models_root.join(repo.as_str().replace('/', "-"))
}

#[async_trait::async_trait]
impl AsrEngine for ParakeetEngine {
    async fn load(&mut self, manifest: &ModelManifest) -> Result<(), PortError> {
        let directory = model_directory_for(&self.models_root, manifest.repo_id());
        let config = self.execution_config();

        let transcriber = tauri_blocking(move || {
            Parakeet::from_pretrained(&directory, Some(config))
                .map_err(|error| format!("cannot load {}: {error}", directory.display()))
        })
        .await?;

        self.transcriber = Some(transcriber);
        Ok(())
    }

    async fn push_audio(
        &mut self,
        frame: AudioFrame,
    ) -> Result<Option<TranscriptionEvent>, PortError> {
        // This adapter transcribes a closed segment, so it buffers instead of guessing partials.
        self.buffered.extend_from_slice(frame.samples());
        Ok(None)
    }

    async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
        let mut transcriber = self.transcriber.take().ok_or_else(|| {
            PortError::Engine("no model is loaded; download one before dictating".to_owned())
        })?;
        let samples = std::mem::take(&mut self.buffered);
        if samples.is_empty() {
            self.transcriber = Some(transcriber);
            return Err(PortError::Engine(
                "the session captured no audio".to_owned(),
            ));
        }

        let rate = SAMPLE_RATE_HZ.get();
        let transcribed = tauri_blocking(move || {
            let outcome = transcriber
                .transcribe_samples(samples, rate, 1, Some(TimestampMode::Words))
                .map(|result| result.text)
                .map_err(|error| format!("transcription failed: {error}"));
            Ok((transcriber, outcome))
        })
        .await;

        match transcribed {
            Ok((transcriber, outcome)) => {
                self.transcriber = Some(transcriber);
                let text = outcome.map_err(PortError::Engine)?;
                Transcript::parse(text)
                    .map(TranscriptionEvent::Final)
                    .map_err(|_| PortError::Engine("the model produced no words".to_owned()))
            }
            Err(error) => Err(error),
        }
    }

    async fn unload(&mut self) -> Result<(), PortError> {
        self.transcriber = None;
        self.buffered.clear();
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.transcriber.is_some()
    }
}

/// Runs blocking, CPU-bound work off the runtime threads and reports a panic as an engine error.
async fn tauri_blocking<T, F>(work: F) -> Result<T, PortError>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(message)) => Err(PortError::Engine(message)),
        Err(error) => Err(PortError::Engine(format!(
            "the inference task did not finish: {error}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(raw: &str) -> RepoId {
        RepoId::parse(raw).expect("valid repository id")
    }

    #[test]
    fn a_repository_gets_its_own_directory_inside_the_models_root() {
        let directory = model_directory_for(Path::new("models"), &repo("istupakov/parakeet-v3"));
        assert_eq!(directory, Path::new("models").join("istupakov-parakeet-v3"));
    }

    #[test]
    fn two_owners_with_the_same_model_name_do_not_collide() {
        let first = model_directory_for(Path::new("models"), &repo("owner-a/parakeet"));
        let second = model_directory_for(Path::new("models"), &repo("owner-b/parakeet"));
        assert_ne!(first, second);
    }

    #[test]
    fn every_backend_maps_to_a_provider() {
        assert_eq!(provider_for(ComputeBackend::Cpu), ExecutionProvider::Cpu);
        assert_eq!(provider_for(ComputeBackend::Rocm), ExecutionProvider::Cpu);
        assert_eq!(
            provider_for(ComputeBackend::DirectMl),
            ExecutionProvider::DirectML
        );
    }

    #[test]
    fn the_thread_budget_comes_from_the_machine_profile() {
        use crate::domain::hardware::{GpuClass, LogicalCores, PhysicalCores, RamMb, VramMb};

        let profile = HardwareProfile::new(
            PhysicalCores::new(8),
            LogicalCores::new(16),
            RamMb::new(16_384),
            GpuClass::Integrated,
            VramMb::new(0),
            ComputeBackend::Cpu,
        );
        let engine = ParakeetEngine::new(PathBuf::from("models"), Some(&profile));

        assert_eq!(engine.execution_config().intra_threads, 4);
        assert!(!engine.is_loaded());
        assert_eq!(engine.buffered_samples(), 0);
    }

    #[tokio::test]
    async fn finishing_without_a_model_reports_the_gap_instead_of_inventing_text() {
        let mut engine = ParakeetEngine::new(PathBuf::from("models"), None);

        let outcome = engine.finish().await;

        assert!(outcome.is_err());
        assert!(!engine.is_loaded());
    }

    #[tokio::test]
    async fn audio_is_buffered_until_the_segment_closes() {
        let mut engine = ParakeetEngine::new(PathBuf::from("models"), None);

        engine
            .push_audio(AudioFrame::new(vec![0.1; 160]))
            .await
            .expect("buffering cannot fail");

        assert_eq!(engine.buffered_samples(), 160);
    }
}
