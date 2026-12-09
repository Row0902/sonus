//! Audio vocabulary shared by the capture adapter, the VAD and the engine.

/// A sample rate in hertz, so no adapter passes a bare number where a rate belongs.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct SampleRateHz(u32);

impl SampleRateHz {
    /// Builds a rate from a measurement.
    #[must_use]
    pub const fn new(hertz: u32) -> Self {
        Self(hertz)
    }

    /// Returns the rate in hertz.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// The sample rate every adapter must deliver.
///
/// This is the `L7` limit in `CONTRACT.md` §9: ONNX encoders expect 16 kHz mono.
pub const SAMPLE_RATE_HZ: SampleRateHz = SampleRateHz::new(16_000);

/// The channel count every adapter must deliver.
pub const CHANNELS: u16 = 1;

/// A block of mono samples at [`SAMPLE_RATE_HZ`].
#[derive(Debug, Clone, PartialEq)]
pub struct AudioFrame {
    samples: Vec<f32>,
}

impl AudioFrame {
    /// Wraps a block of mono samples.
    ///
    /// Samples are expected in `-1.0..=1.0`; values outside that range are kept as reported so a
    /// faulty device shows up in measurements instead of being silently corrected.
    #[must_use]
    pub fn new(samples: Vec<f32>) -> Self {
        Self { samples }
    }

    /// Returns the samples.
    #[must_use]
    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    /// Returns the sample count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Reports whether the frame carries no samples.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Returns the frame duration in milliseconds.
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        let samples = self.samples.len() as u64;
        samples.saturating_mul(1_000) / u64::from(SAMPLE_RATE_HZ.get())
    }

    /// Returns the root-mean-square level in `0.0..=1.0`, clamped for display.
    ///
    /// An empty frame reports silence rather than a division by zero.
    #[must_use]
    pub fn rms_level(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        let total: f32 = self.samples.iter().map(|sample| sample * sample).sum();
        let mean = total / self.samples.len() as f32;
        mean.sqrt().clamp(0.0, 1.0)
    }
}

/// What the voice-activity detector concluded after looking at a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    /// Speech just started; the engine must open a segment.
    SpeechStart,
    /// Speech is still going.
    Speech,
    /// Silence long enough to close the segment.
    Silence,
}

/// A non-empty transcript.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Transcript(String);

impl Transcript {
    /// Builds a transcript, rejecting text that carries no words.
    ///
    /// # Errors
    ///
    /// Returns [`EmptyTranscript`] when the text is empty or only whitespace, so an empty
    /// recognition result can never be injected into the focused window.
    pub fn parse(text: impl Into<String>) -> Result<Self, EmptyTranscript> {
        let text = text.into();
        if text.trim().is_empty() {
            return Err(EmptyTranscript);
        }
        Ok(Self(text))
    }

    /// Returns the transcript text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a transcript was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the transcription produced no words")]
pub struct EmptyTranscript;

/// What the engine reports while and after it transcribes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptionEvent {
    /// A hypothesis that may still change.
    Partial(Transcript),
    /// The stable result for the closed segment.
    Final(Transcript),
}

impl TranscriptionEvent {
    /// Returns the text carried by the event.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Partial(transcript) | Self::Final(transcript) => transcript.as_str(),
        }
    }

    /// Reports whether the event is stable.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        matches!(self, Self::Final(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_kilohertz_mono_makes_one_millisecond_of_sixteen_samples() {
        // A property, not a restatement of the constant: 16 samples per millisecond at 16 kHz.
        let one_millisecond = AudioFrame::new(vec![0.0; SAMPLE_RATE_HZ.get() as usize / 1_000]);
        assert_eq!(one_millisecond.duration_ms(), 1);
        assert_eq!(CHANNELS, 1);
    }

    #[test]
    fn silence_is_a_zero_level() {
        assert!(AudioFrame::new(vec![0.0; 512]).rms_level() < f32::EPSILON);
    }

    #[test]
    fn a_full_scale_square_wave_is_a_level_of_one() {
        let frame = AudioFrame::new(vec![1.0, -1.0, 1.0, -1.0]);
        assert!((frame.rms_level() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn an_empty_frame_reports_silence_instead_of_dividing_by_zero() {
        let frame = AudioFrame::new(Vec::new());
        assert!(frame.is_empty());
        assert!(frame.rms_level() < f32::EPSILON);
    }

    #[test]
    fn duration_follows_the_sample_rate() {
        let frame = AudioFrame::new(vec![0.0; 16_000]);
        assert_eq!(frame.duration_ms(), 1_000);
    }

    #[test]
    fn an_empty_transcript_is_rejected() {
        assert!(Transcript::parse("   ").is_err());
        assert!(Transcript::parse("hola").is_ok());
    }

    #[test]
    fn only_the_final_event_is_stable() {
        let partial = TranscriptionEvent::Partial(Transcript::parse("hola").expect("non-empty"));
        let final_event = TranscriptionEvent::Final(Transcript::parse("hola").expect("non-empty"));
        assert!(!partial.is_final());
        assert!(final_event.is_final());
        assert_eq!(final_event.text(), "hola");
    }
}
