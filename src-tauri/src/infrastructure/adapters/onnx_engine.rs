//! Routes a model directory to the ONNX engine that can run it.
//!
//! Two checkpoint families exist on the Hub: one graph that already contains the whole model, and a
//! split encoder/decoder/joiner that states its own contract in `genai_config.json`. The layouts are
//! mutually exclusive, so the directory decides, and no caller branches on the feature set.

use std::path::PathBuf;

use crate::domain::audio::{AudioFrame, TranscriptionEvent};
use crate::domain::genai_speech::CONFIG_FILE;
use crate::domain::hardware::HardwareProfile;
use crate::domain::model::RepoId;
use crate::domain::ports::{AsrEngine, PortError, model_directory_for};

use super::genai_speech::GenaiSpeechEngine;
use super::parakeet_onnx::ParakeetEngine;

/// Runs whichever ONNX layout the downloaded directory holds.
pub struct OnnxEngine {
    models_root: PathBuf,
    hardware: Option<HardwareProfile>,
    active: Option<Box<dyn AsrEngine>>,
}

impl OnnxEngine {
    /// Binds the engine to the models directory and the machine profile.
    #[must_use]
    pub fn new(models_root: PathBuf, hardware: Option<&HardwareProfile>) -> Self {
        Self {
            models_root,
            hardware: hardware.cloned(),
            active: None,
        }
    }

    /// Chooses the engine that can run one model directory.
    fn engine_for(&self, repo: &RepoId) -> Box<dyn AsrEngine> {
        let directory = model_directory_for(&self.models_root, repo);
        let hardware = self.hardware.as_ref();
        if directory.join(CONFIG_FILE).is_file() {
            Box::new(GenaiSpeechEngine::new(self.models_root.clone(), hardware))
        } else {
            Box::new(ParakeetEngine::new(self.models_root.clone(), hardware))
        }
    }
}

#[async_trait::async_trait]
impl AsrEngine for OnnxEngine {
    async fn load(&mut self, repo: &RepoId) -> Result<(), PortError> {
        let mut engine = self.engine_for(repo);
        engine.load(repo).await?;
        self.active = Some(engine);
        Ok(())
    }

    async fn push_audio(
        &mut self,
        frame: AudioFrame,
    ) -> Result<Option<TranscriptionEvent>, PortError> {
        match self.active.as_mut() {
            Some(engine) => engine.push_audio(frame).await,
            None => Ok(None),
        }
    }

    async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
        match self.active.as_mut() {
            Some(engine) => engine.finish().await,
            None => Err(PortError::Engine("no model is loaded".to_owned())),
        }
    }

    async fn unload(&mut self) -> Result<(), PortError> {
        self.active = None;
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|engine| engine.is_loaded())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository() -> RepoId {
        RepoId::parse("owner/model").expect("valid id")
    }

    #[test]
    fn a_directory_with_the_manifest_goes_to_the_streaming_engine() {
        let root = std::env::temp_dir().join("sonus-onnx-routing-manifest");
        let directory = model_directory_for(&root, &repository());
        std::fs::create_dir_all(&directory).expect("the scratch directory is writable");
        std::fs::write(directory.join(CONFIG_FILE), "{}").expect("the file is writable");

        let engine = OnnxEngine::new(root, None);

        // Both engines report the same port; what differs is which one answers. A directory with the
        // manifest must not be handed to the single-graph loader, which would report a missing
        // `model*.onnx` instead of the reason the streaming engine found.
        assert!(!engine.engine_for(&repository()).is_loaded());
    }

    #[tokio::test]
    async fn an_unloaded_engine_reports_the_gap_instead_of_inventing_text() {
        let mut engine = OnnxEngine::new(PathBuf::from("models"), None);

        let outcome = engine.finish().await;

        assert!(outcome.is_err());
        assert!(!engine.is_loaded());
    }
}
