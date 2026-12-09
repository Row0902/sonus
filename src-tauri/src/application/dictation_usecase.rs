//! The dictation flow: begin capture, collect frames, transcribe, inject, announce.
//!
//! Frames are buffered between `begin` and `finish` instead of being pushed from the audio thread,
//! so the flow has no shared mutable state and can be tested with fakes. Live partial hypotheses
//! need the asynchronous pump described at the end of this module; `finish` already feeds the
//! engine in order, which is what produces the final text.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex as StdMutex};

use tokio::sync::Mutex;

use crate::domain::audio::{AudioFrame, Transcript};
use crate::domain::dictation::{Announcement, DictationState};
use crate::domain::listening::SpeakingMoment;
use crate::domain::model::RepoId;
use crate::domain::ports::{
    AsrEngine, AudioCapture, CaptureEvent, PlatformNotifier, PortError, TextInjector,
};

/// Receives what the flow wants announced and shown.
///
/// `on_level` is called from the capture callback, so an implementation must return quickly.
pub trait DictationObserver: Send + Sync {
    /// A state transition happened.
    fn on_state(&self, state: DictationState);
    /// A captured frame arrived, reduced to its level.
    fn on_level(&self, level: f32);
}

/// Runs one dictation session at a time.
pub struct DictationUseCase {
    capture: Box<dyn AudioCapture>,
    engine: Arc<Mutex<Box<dyn AsrEngine>>>,
    injector: Arc<dyn TextInjector>,
    notifier: Arc<dyn PlatformNotifier>,
    observer: Arc<dyn DictationObserver>,
    frames: Arc<StdMutex<VecDeque<AudioFrame>>>,
    speaking: Arc<StdMutex<VecDeque<SpeakingMoment>>>,
    state: DictationState,
}

impl DictationUseCase {
    /// Wires the flow to its adapters. Nothing is opened until [`Self::begin`].
    #[must_use]
    pub fn new(
        capture: Box<dyn AudioCapture>,
        engine: Arc<Mutex<Box<dyn AsrEngine>>>,
        injector: Arc<dyn TextInjector>,
        notifier: Arc<dyn PlatformNotifier>,
        observer: Arc<dyn DictationObserver>,
    ) -> Self {
        Self {
            capture,
            engine,
            injector,
            notifier,
            observer,
            frames: Arc::new(StdMutex::new(VecDeque::new())),
            speaking: Arc::new(StdMutex::new(VecDeque::new())),
            state: DictationState::Idle,
        }
    }

    /// Returns the current state.
    #[must_use]
    pub const fn state(&self) -> DictationState {
        self.state
    }

    /// Returns how many frames are buffered for the next transcription.
    #[must_use]
    pub fn buffered_frames(&self) -> usize {
        self.frames.lock().map(|frames| frames.len()).unwrap_or(0)
    }

    /// Loads a model into the engine.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Engine`] when the repository is not on disk or cannot be loaded.
    pub async fn load_model(&mut self, repo: RepoId) -> Result<(), PortError> {
        let mut engine = self.engine.lock().await;
        engine.load(&repo).await
    }

    /// Opens the microphone for the first time and starts a turn.
    ///
    /// The device stays open while the app lives: that is what makes the pre-roll possible, because
    /// the audio from before the key went down is already in the pipeline. When the device is
    /// already open the pre-roll is drained into the turn instead.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device cannot be opened. The state only advances when
    /// the device actually opened.
    pub fn begin(&mut self) -> Result<(), PortError> {
        if self.state.is_capturing() {
            return Ok(());
        }
        self.discard_buffered_frames();
        self.open_capture()?;
        self.capture.begin_turn()?;
        self.state = DictationState::Listening;
        self.announce(DictationState::Listening);
        Ok(())
    }

    /// Takes the openings and closings the voice detector reported since the last call.
    ///
    /// Active listening uses them to open and close turns on its own; push-to-talk ignores them,
    /// because the key already says when the turn starts and ends.
    pub fn take_speech_moments(&mut self) -> Vec<SpeakingMoment> {
        match self.speaking.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Closes the turn, transcribes what was captured and injects the result.
    ///
    /// Closing asks the pipeline to flush before anything else, so the last words are inside the
    /// transcript rather than in the resampler; only then does the state reach `inserted` and fall
    /// back to `idle`.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the tail cannot be drained, [`PortError::Engine`] when the
    /// engine produces no words, and [`PortError::Injection`] when the text cannot be delivered.
    pub async fn finish(&mut self) -> Result<Transcript, PortError> {
        if let Err(error) = self.capture.end_turn() {
            self.announce(DictationState::Error);
            return Err(error);
        }
        self.announce(DictationState::Transcribing);

        let transcript = self.transcribe_collected_frames().await?;
        if let Err(error) = self.injector.insert(transcript.as_str()) {
            self.announce(DictationState::Error);
            return Err(error);
        }

        self.state = DictationState::Inserted;
        self.announce(DictationState::Inserted);
        self.state = DictationState::Idle;
        self.announce(DictationState::Idle);
        Ok(transcript)
    }

    /// Opens the microphone and leaves it ready, without starting a turn.
    ///
    /// The pipeline keeps a pre-roll while it waits, so the turn that follows begins with the audio
    /// from just before the key went down. Opening the device is also what pays its start-up cost,
    /// which is why this runs as soon as a model is ready rather than on the first press.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device cannot be opened.
    pub fn open_capture(&mut self) -> Result<(), PortError> {
        if self.capture.is_capturing() {
            return Ok(());
        }
        self.discard_buffered_frames();

        let observer = Arc::clone(&self.observer);
        let buffer = Arc::clone(&self.frames);
        let moments = Arc::clone(&self.speaking);
        self.capture.start(Box::new(move |event| match event {
            CaptureEvent::Frame(frame) => {
                observer.on_level(frame.rms_level());
                if let Ok(mut frames) = buffer.lock() {
                    frames.push_back(frame);
                }
            }
            CaptureEvent::SpeechStarted => {
                if let Ok(mut queue) = moments.lock() {
                    queue.push_back(SpeakingMoment::Started);
                }
            }
            CaptureEvent::SpeechEnded => {
                if let Ok(mut queue) = moments.lock() {
                    queue.push_back(SpeakingMoment::Ended);
                }
            }
        }))
    }

    /// Closes the microphone for good, discarding whatever was buffered.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device refuses to close.
    pub fn close_capture(&mut self) -> Result<(), PortError> {
        self.discard_buffered_frames();
        let closed = self.capture.stop();
        self.state = DictationState::Idle;
        closed
    }

    /// Reports whether the microphone is open.
    #[must_use]
    pub fn is_capturing(&self) -> bool {
        self.capture.is_capturing()
    }

    /// Stops the microphone and discards what was captured.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the device refuses to close.
    pub fn cancel(&mut self) -> Result<(), PortError> {
        let stopped = self.capture.stop();
        self.discard_buffered_frames();
        self.state = DictationState::Idle;
        self.announce(DictationState::Idle);
        stopped
    }

    /// Feeds every buffered frame to the engine and asks for the stable result.
    async fn transcribe_collected_frames(&mut self) -> Result<Transcript, PortError> {
        // Take the frames before awaiting, so no lock is held across an await point.
        let collected: Vec<AudioFrame> = match self.frames.lock() {
            Ok(mut frames) => frames.drain(..).collect(),
            Err(_) => Vec::new(),
        };

        let mut engine = self.engine.lock().await;
        let observer = Arc::clone(&self.observer);

        for frame in collected {
            if let Some(event) = engine.push_audio(frame).await? {
                observer.on_state(DictationState::Transcribing);
                if event.is_final() {
                    break;
                }
            }
        }

        let final_event = match engine.finish().await {
            Ok(event) => event,
            Err(error) => {
                drop(engine);
                self.announce(DictationState::Error);
                return Err(error);
            }
        };
        let text = final_event.text().to_owned();
        // Release the engine before announcing, so the borrow of `self` ends here.
        drop(engine);

        match Transcript::parse(text) {
            Ok(transcript) => Ok(transcript),
            Err(_) => {
                self.announce(DictationState::Error);
                Err(PortError::Engine("the engine produced no words".to_owned()))
            }
        }
    }

    /// Empties the buffer of captured frames.
    fn discard_buffered_frames(&self) {
        if let Ok(mut frames) = self.frames.lock() {
            frames.clear();
        }
    }

    /// Records a state and asks the platform to announce it.
    ///
    /// An announcement failure never aborts dictation; `CONTRACT.md` §5 states that rule.
    fn announce(&mut self, state: DictationState) {
        self.state = state;
        self.observer.on_state(state);
        if let Err(error) = self.notifier.announce(&Announcement::for_state(state)) {
            tracing::warn!(%error, "the state could not be announced");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::audio::TranscriptionEvent;
    use crate::domain::model::RepoId;
    use crate::domain::ports::CaptureSink;

    /// A capture device that hands the sink back, so a test can feed frames itself.
    struct StubCapture {
        sink: Option<CaptureSink>,
        started: u32,
        stopped: u32,
    }

    impl AudioCapture for StubCapture {
        fn start(&mut self, sink: CaptureSink) -> Result<(), PortError> {
            self.started += 1;
            self.sink = Some(sink);
            Ok(())
        }

        fn stop(&mut self) -> Result<(), PortError> {
            self.stopped += 1;
            self.sink = None;
            Ok(())
        }

        fn is_capturing(&self) -> bool {
            self.sink.is_some()
        }
    }

    /// An engine that answers with a fixed transcript and counts what it received.
    struct StubEngine {
        words: Option<String>,
        frames: Vec<usize>,
    }

    #[async_trait::async_trait]
    impl AsrEngine for StubEngine {
        async fn load(&mut self, _repo: &RepoId) -> Result<(), PortError> {
            Ok(())
        }

        async fn push_audio(
            &mut self,
            frame: AudioFrame,
        ) -> Result<Option<TranscriptionEvent>, PortError> {
            self.frames.push(frame.len());
            Ok(None)
        }

        async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
            match self.words.take() {
                Some(text) => Ok(TranscriptionEvent::Final(
                    Transcript::parse(text).expect("non-empty in tests"),
                )),
                None => Err(PortError::Engine("no words".to_owned())),
            }
        }

        async fn unload(&mut self) -> Result<(), PortError> {
            Ok(())
        }

        fn is_loaded(&self) -> bool {
            true
        }
    }

    /// Records what the flow injected.
    #[derive(Default)]
    struct StubInjector {
        inserted: StdMutex<Vec<String>>,
    }

    impl TextInjector for StubInjector {
        fn insert(&self, text: &str) -> Result<(), PortError> {
            self.inserted
                .lock()
                .expect("test mutex")
                .push(text.to_owned());
            Ok(())
        }
    }

    /// Accepts every announcement and counts them.
    #[derive(Default)]
    struct StubNotifier {
        announcements: StdMutex<Vec<String>>,
    }

    impl PlatformNotifier for StubNotifier {
        fn announce(&self, announcement: &Announcement) -> Result<(), PortError> {
            self.announcements
                .lock()
                .expect("test mutex")
                .push(announcement.message().to_owned());
            Ok(())
        }
    }

    /// Records the states the flow passed through.
    #[derive(Default)]
    struct StubObserver {
        states: StdMutex<Vec<DictationState>>,
        levels: StdMutex<Vec<f32>>,
    }

    impl DictationObserver for StubObserver {
        fn on_state(&self, state: DictationState) {
            self.states.lock().expect("test mutex").push(state);
        }

        fn on_level(&self, level: f32) {
            self.levels.lock().expect("test mutex").push(level);
        }
    }

    fn session(
        words: Option<&str>,
    ) -> (
        DictationUseCase,
        Arc<StubInjector>,
        Arc<StubObserver>,
        Arc<StubNotifier>,
    ) {
        let injector = Arc::new(StubInjector::default());
        let observer = Arc::new(StubObserver::default());
        let notifier = Arc::new(StubNotifier::default());
        let engine = Arc::new(Mutex::new(Box::new(StubEngine {
            words: words.map(str::to_owned),
            frames: Vec::new(),
        }) as Box<dyn AsrEngine>));

        let use_case = DictationUseCase::new(
            Box::new(StubCapture {
                sink: None,
                started: 0,
                stopped: 0,
            }),
            engine,
            injector.clone(),
            notifier.clone(),
            observer.clone(),
        );
        (use_case, injector, observer, notifier)
    }

    #[tokio::test]
    async fn a_full_session_injects_the_transcript_and_returns_to_idle() {
        let (mut use_case, injector, observer, notifier) = session(Some("hola mundo"));

        use_case.begin().expect("capture opens");
        assert_eq!(use_case.state(), DictationState::Listening);
        assert!(use_case.state().is_capturing());

        let injected = use_case.finish().await.expect("the session completes");

        assert_eq!(injected.as_str(), "hola mundo");
        assert_eq!(
            injector.inserted.lock().expect("test mutex").as_slice(),
            ["hola mundo"]
        );
        // Inserted is reported and then released: a dictation ends at rest, not in a state that
        // claims a window is still holding the text.
        assert_eq!(use_case.state(), DictationState::Idle);
        assert_eq!(
            observer.states.lock().expect("test mutex").as_slice(),
            [
                DictationState::Listening,
                DictationState::Transcribing,
                DictationState::Inserted,
                DictationState::Idle
            ]
        );
        assert_eq!(
            notifier.announcements.lock().expect("test mutex").len(),
            4,
            "listening, transcribing, inserted and idle are announced"
        );
    }

    #[tokio::test]
    async fn an_engine_that_hears_nothing_injects_nothing_and_reports_an_error() {
        let (mut use_case, injector, _, _) = session(None);

        use_case.begin().expect("capture opens");
        let outcome = use_case.finish().await;

        assert!(outcome.is_err());
        assert!(injector.inserted.lock().expect("test mutex").is_empty());
        assert_eq!(use_case.state(), DictationState::Error);
    }

    #[tokio::test]
    async fn cancelling_returns_to_idle_without_injecting() {
        let (mut use_case, injector, _, _) = session(Some("nunca"));

        use_case.begin().expect("capture opens");
        use_case.cancel().expect("capture closes");

        assert_eq!(use_case.state(), DictationState::Idle);
        assert!(injector.inserted.lock().expect("test mutex").is_empty());
        assert_eq!(use_case.buffered_frames(), 0);
    }

    #[tokio::test]
    async fn beginning_twice_does_not_open_a_second_capture() {
        let (mut use_case, _, _, _) = session(Some("hola"));

        use_case.begin().expect("capture opens");
        use_case.begin().expect("the second begin is a no-op");

        assert_eq!(use_case.state(), DictationState::Listening);
        use_case.cancel().expect("capture closes");
    }
}
