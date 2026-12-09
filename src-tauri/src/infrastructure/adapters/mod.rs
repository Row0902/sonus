//! Speech engines. The ONNX adapters land here behind the `asr-onnx` feature; until then the
//! application runs with [`NoModelEngine`], which refuses to pretend it transcribed anything.

use crate::domain::audio::{AudioFrame, TranscriptionEvent};
use crate::domain::model::ModelManifest;
use crate::domain::ports::{AsrEngine, PortError};

/// An engine that is honest about not being an engine.
///
/// Dictation still works end to end with it: the microphone opens, levels reach the HUD, and
/// closing the session reports that no model is loaded instead of injecting invented text.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoModelEngine;

#[async_trait::async_trait]
impl AsrEngine for NoModelEngine {
    async fn load(&mut self, _manifest: &ModelManifest) -> Result<(), PortError> {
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
