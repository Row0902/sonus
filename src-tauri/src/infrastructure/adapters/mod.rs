//! Speech engines.
//!
//! The ONNX adapter lands here behind the `asr-onnx` feature; without the feature the application
//! runs with [`NoModelEngine`], which refuses to pretend it transcribed anything.

#[cfg(feature = "asr-onnx")]
pub mod genai_speech;
#[cfg(feature = "asr-onnx")]
pub mod onnx_engine;
#[cfg(feature = "asr-onnx")]
pub mod parakeet_onnx;

#[cfg(feature = "asr-onnx")]
pub use onnx_engine::OnnxEngine;
#[cfg(feature = "asr-onnx")]
pub use parakeet_onnx::ParakeetEngine;

use std::path::PathBuf;

use crate::domain::audio::{AudioFrame, TranscriptionEvent};
use crate::domain::hardware::HardwareProfile;
use crate::domain::model::RepoId;
use crate::domain::ports::{AsrEngine, PortError};

/// An engine that is honest about not being an engine.
///
/// Dictation still works end to end with it: the microphone opens, levels reach the HUD, and
/// closing the session reports that no model is loaded instead of injecting invented text.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoModelEngine;

#[async_trait::async_trait]
impl AsrEngine for NoModelEngine {
    async fn load(&mut self, _repo: &RepoId) -> Result<(), PortError> {
        Err(PortError::Engine(
            "no inference backend is wired into this build".to_owned(),
        ))
    }

    async fn push_audio(
        &mut self,
        _frame: AudioFrame,
    ) -> Result<Option<TranscriptionEvent>, PortError> {
        Ok(None)
    }

    async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
        Err(PortError::Engine("no model is loaded".to_owned()))
    }

    async fn unload(&mut self) -> Result<(), PortError> {
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        false
    }
}

/// Builds the engine this build carries.
///
/// The feature decides which implementation exists, so no other module branches on it.
#[must_use]
pub fn active_engine(
    models_root: PathBuf,
    hardware: Option<&HardwareProfile>,
) -> Box<dyn AsrEngine> {
    #[cfg(feature = "asr-onnx")]
    {
        Box::new(OnnxEngine::new(models_root, hardware))
    }

    #[cfg(not(feature = "asr-onnx"))]
    {
        let _ = (models_root, hardware);
        Box::new(NoModelEngine)
    }
}
