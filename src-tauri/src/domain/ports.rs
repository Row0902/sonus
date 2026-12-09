//! The hexagonal ports. Every adapter in `infrastructure` implements one of these.
//!
//! A trait lives here only when a second implementation exists or is scheduled; see
//! `CONTRACT.md` §5 for the invariant each one carries.

use std::path::{Path, PathBuf};

use crate::domain::audio::{AudioFrame, TranscriptionEvent};
use crate::domain::dictation::Announcement;
use crate::domain::hardware::HardwareProfile;
use crate::domain::model::{ByteCount, ModelFile, RepoId};

/// The single error type crossing a port boundary.
///
/// Adapters translate their own failures into one of these variants so the application layer
/// never matches on a platform error type.
#[derive(Debug, thiserror::Error)]
pub enum PortError {
    /// The hardware probe could not read the machine.
    #[error("hardware probe failed: {0}")]
    Hardware(String),
    /// The model hub could not list or fetch a repository.
    #[error("model hub failed: {0}")]
    Hub(String),
    /// The inference engine could not load, run or unload a session.
    #[error("inference engine failed: {0}")]
    Engine(String),
    /// The audio device could not open, read or close.
    #[error("audio device failed: {0}")]
    Audio(String),
    /// Text could not be injected into the focused window.
    #[error("text injection failed: {0}")]
    Injection(String),
    /// The platform accessibility layer rejected the announcement.
    #[error("notification failed: {0}")]
    Notification(String),
}

/// Reads what the machine offers, once per session.
#[async_trait::async_trait]
pub trait HardwareProbe: Send + Sync {
    /// Probes the machine.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Hardware`] when the platform probe cannot read CPU, memory or the
    /// graphics device.
    async fn probe(&self) -> Result<HardwareProfile, PortError>;
}

/// Where a download is headed and what it must fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    /// The repository to fetch from.
    pub repo: RepoId,
    /// The files to fetch, as listed by [`ModelHub::list_files`].
    pub files: Vec<ModelFile>,
    /// The directory that receives the files; always inside the models directory.
    pub destination: PathBuf,
}

/// Receives download progress.
///
/// Implementations must be cheap and must not block: the adapter calls this from a transfer
/// loop that also has to keep the UI responsive.
pub trait ProgressReporter: Send + Sync {
    /// Records the bytes transferred so far for one file.
    fn report(&self, file: &str, bytes_done: ByteCount, bytes_total: ByteCount);
}

/// Lists repositories and fetches their files.
#[async_trait::async_trait]
pub trait ModelHub: Send + Sync {
    /// Lists the files a repository exposes.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Hub`] when the repository is unknown or the catalogue is
    /// unreachable.
    async fn list_files(&self, repo: &RepoId) -> Result<Vec<ModelFile>, PortError>;

    /// Downloads the requested files into their destination.
    ///
    /// Partial files are written under a temporary name and only moved into place once the
    /// transfer completes and validates, so a partial download is never visible as complete.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Hub`] when the transfer fails, is interrupted, or cannot be moved
    /// into place.
    async fn download(
        &self,
        request: &DownloadRequest,
        progress: &dyn ProgressReporter,
    ) -> Result<PathBuf, PortError>;
}

/// Receives audio frames from the capture device.
/// What the capture pipeline reports while the microphone is open.
#[derive(Debug, Clone)]
pub enum CaptureEvent {
    /// Audio that belongs to the open turn.
    Frame(AudioFrame),
    /// Speech began, so a turn can start on its own.
    SpeechStarted,
    /// The speaker stopped for longer than the hangover, so the turn can close on its own.
    SpeechEnded,
}

/// Receives what the capture pipeline produces.
pub type CaptureSink = Box<dyn FnMut(CaptureEvent) + Send + 'static>;

/// Opens and closes the microphone.
///
/// Not `Send`: a device stream is bound to the thread and COM apartment that opened it, so the
/// implementation is created, started and stopped on one thread. `CONTRACT.md` §5 records that.
pub trait AudioCapture {
    /// Opens the device and starts delivering frames to the sink.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device cannot be opened or already has a session.
    fn start(&mut self, sink: CaptureSink) -> Result<(), PortError>;

    /// Closes the device.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device refuses to close; the implementation must
    /// still release its handles.
    fn stop(&mut self) -> Result<(), PortError>;

    /// Reports whether a session is open.
    fn is_capturing(&self) -> bool;

    /// Opens a turn: what was said just before it is delivered first.
    ///
    /// Push-to-talk opens a turn when the key goes down, and the pre-roll is what keeps the first
    /// syllable, which is spoken before the press is noticed.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the pipeline is not open.
    fn begin_turn(&mut self) -> Result<(), PortError> {
        Ok(())
    }

    /// Closes the turn, delivering whatever the resampler still holds.
    ///
    /// Push-to-talk needs the turn closed on release without waiting for silence, which is what keeps
    /// the closing latency inside the limit `CONTRACT.md` sets; the acknowledgement means the tail has
    /// already reached the sink when this returns.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the pipeline does not confirm the close.
    fn end_turn(&mut self) -> Result<(), PortError> {
        Ok(())
    }

    /// Opens and closes the device once, paying the operating system's start-up cost up front.
    ///
    /// Opening a microphone takes hundreds of milliseconds the first time, and everything spoken
    /// meanwhile is lost. Doing it while the user is not dictating removes that loss from the first
    /// dictation of a session. Warming is an optimisation, so a device that cannot be warmed is
    /// reported to the caller and never treated as a failed session.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device cannot be opened or closed at all.
    fn warm_up(&mut self) -> Result<(), PortError> {
        Ok(())
    }
}

/// Writes text into the window that currently has focus.
pub trait TextInjector: Send + Sync {
    /// Inserts the text.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Injection`] when neither the clipboard route nor the synthetic
    /// keystroke route could deliver the text.
    fn insert(&self, text: &str) -> Result<(), PortError>;
}

/// Announces a state change to the operating system's accessibility layer.
pub trait PlatformNotifier: Send + Sync {
    /// Raises the announcement.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Notification`] when the platform rejects it. Callers must treat this
    /// as non-fatal: a failed announcement never aborts a dictation.
    fn announce(&self, announcement: &Announcement) -> Result<(), PortError>;
}

/// Runs speech recognition for one loaded model.
#[async_trait::async_trait]
pub trait AsrEngine: Send + Sync {
    /// Loads the sessions for one repository.
    ///
    /// The manifest is not passed: the adapter resolves the repository's own directory, so the
    /// caller cannot describe a model that is not on disk.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when the graph or its vocabulary cannot be loaded.
    async fn load(&mut self, repo: &RepoId) -> Result<(), PortError>;

    /// Feeds one frame and returns a hypothesis when the model emits one.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when inference fails. The implementation must not block the
    /// caller's thread for the whole utterance.
    async fn push_audio(
        &mut self,
        frame: AudioFrame,
    ) -> Result<Option<TranscriptionEvent>, PortError>;

    /// Closes the current segment and returns its stable text.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when the final decode fails, including when the segment
    /// holds no speech.
    async fn finish(&mut self) -> Result<TranscriptionEvent, PortError>;

    /// Releases the sessions.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when the runtime refuses to drop a session. The
    /// implementation must still free what it can.
    async fn unload(&mut self) -> Result<(), PortError>;

    /// Reports whether sessions are resident.
    fn is_loaded(&self) -> bool;
}

/// Resolves the directory a repository occupies under the models root.
///
/// The layout is `models/<owner>/<name>`, two plain segments, so an installed directory maps back to
/// exactly one repository id; a flattened `owner-name` cannot be reversed when either segment
/// contains a hyphen. The id is validated when parsed, so neither join can escape the root.
#[must_use]
pub fn model_directory_for(models_root: &Path, repo: &RepoId) -> PathBuf {
    let mut directory = models_root.join(repo.owner()).join(repo.name());
    if let Some(subpath) = repo.subpath() {
        for segment in subpath.split('/') {
            directory.push(segment);
        }
    }
    directory
}

/// Returns the models directory inside the application data directory.
///
/// Kept as a free function because both the hub and the runtime need it and neither owns it.
#[must_use]
pub fn models_directory(app_data: &Path) -> PathBuf {
    app_data.join("models")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_directory_has_its_owner_and_name_as_segments() {
        let repo = RepoId::parse("owner-a/model-b").expect("valid id");
        let directory = model_directory_for(Path::new("models"), &repo);
        assert_eq!(
            directory,
            Path::new("models").join("owner-a").join("model-b")
        );
    }

    #[test]
    fn a_repository_directory_inside_a_repository_keeps_its_path() {
        let repo = RepoId::parse("altunenes/parakeet-rs/cohere-transcribe-2.0").expect("valid id");
        let directory = model_directory_for(Path::new("models"), &repo);

        assert_eq!(
            directory,
            Path::new("models")
                .join("altunenes")
                .join("parakeet-rs")
                .join("cohere-transcribe-2.0")
        );
    }

    #[test]
    fn two_owners_with_the_same_model_name_do_not_collide() {
        let first = model_directory_for(
            Path::new("models"),
            &RepoId::parse("owner-a/parakeet").expect("valid id"),
        );
        let second = model_directory_for(
            Path::new("models"),
            &RepoId::parse("owner-b/parakeet").expect("valid id"),
        );
        assert_ne!(first, second);
    }

    #[test]
    fn models_live_under_the_application_data_directory() {
        let path = models_directory(Path::new("C:/Data/dev.rowellurbaezreyes.sonus"));
        assert_eq!(
            path,
            PathBuf::from("C:/Data/dev.rowellurbaezreyes.sonus/models")
        );
    }
}
