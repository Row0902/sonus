//! Pre-roll and voice-activity rules: the part of the capture pipeline that is pure arithmetic.
//!
//! Everything here is deterministic and free of devices, threads and clocks, so the rules that decide
//! whether a word is kept can be tested without a microphone: how much audio a turn carries over from
//! before it started, and when a pause counts as the end of an idea rather than the end of the turn.

use std::collections::VecDeque;
use std::time::Duration;

use crate::domain::audio::SampleRateHz;

/// Default span of audio kept from before a turn starts.
///
/// A speaker begins as soon as they press, so the audio from before the press is what holds the
/// first syllable: at 16 kHz, 300 ms is 4 800 samples.
pub const PRE_ROLL_SPAN: Duration = Duration::from_millis(300);

/// Keeps the audio from just before a turn starts.
///
/// The buffer is allocated once, when the pipeline opens, and never grows: pushing is a bounded
/// operation, which is what lets the capture callback hand audio over without allocating.
#[derive(Debug)]
pub struct PreRoll {
    capacity: usize,
    samples: VecDeque<f32>,
}

impl PreRoll {
    /// Allocates a buffer long enough for one span of audio.
    #[must_use]
    pub fn for_span(span: Duration, rate: SampleRateHz) -> Self {
        let capacity = (span.as_secs_f64() * f64::from(rate.get())).round() as usize;
        Self {
            capacity: capacity.max(1),
            samples: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    /// Appends audio, dropping the oldest samples once the span is full.
    pub fn push(&mut self, samples: &[f32]) {
        // A block longer than the span keeps only its tail: the newest audio is the relevant one.
        let kept = samples.len().min(self.capacity);
        for sample in &samples[samples.len() - kept..] {
            if self.samples.len() == self.capacity {
                self.samples.pop_front();
            }
            self.samples.push_back(*sample);
        }
    }

    /// Moves the kept audio into the destination and empties the buffer.
    pub fn drain_into(&mut self, destination: &mut Vec<f32>) {
        destination.extend(self.samples.drain(..));
    }

    /// Returns how many samples are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Reports whether the buffer holds no audio.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Returns how many samples the buffer can hold.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Empties the buffer without handing the audio over.
    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

/// What one block of audio says about the speaker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakingMoment {
    /// Nothing is being said.
    Quiet,
    /// Speech began in this block.
    Started,
    /// Speech continues.
    Continuing,
    /// Speech stopped long enough to close a turn.
    Ended,
}

/// Decides when a block of audio is speech and when a pause closes a turn.
///
/// Two thresholds rather than one: speech has to reach `speech_threshold` to open a turn and stay
/// below `release_threshold` to be considered quiet, so a signal hovering at the boundary does not
/// open and close a turn on every block. A closing turn needs the silence to last the whole hangover,
/// which is what keeps a breath in the middle of a sentence from becoming two dictations.
#[derive(Debug, Clone, Copy)]
pub struct VoiceActivity {
    speech_threshold: f32,
    release_threshold: f32,
    blocks_to_close: usize,
    quiet_blocks: usize,
    speaking: bool,
}

impl VoiceActivity {
    /// Builds the detector for a machine and a closing margin.
    ///
    /// Thresholds are root-mean-square amplitudes: -45 dBFS opens a turn and -50 dBFS counts as
    /// quiet, which sits above the noise floor of a typical headset and below normal speech.
    #[must_use]
    pub fn with_margin(margin: Duration, block: Duration) -> Self {
        let block_seconds = block.as_secs_f64().max(f64::MIN_POSITIVE);
        let blocks_to_close = (margin.as_secs_f64() / block_seconds).ceil() as usize;
        Self {
            speech_threshold: 0.005_623_413,  // 10^(-45/20)
            release_threshold: 0.003_162_278, // 10^(-50/20)
            blocks_to_close: blocks_to_close.max(1),
            quiet_blocks: 0,
            speaking: false,
        }
    }

    /// Observes one block of 16 kHz audio and reports what it means.
    pub fn observe(&mut self, block: &[f32]) -> SpeakingMoment {
        let level = root_mean_square(block);

        if !self.speaking {
            if level >= self.speech_threshold {
                self.speaking = true;
                self.quiet_blocks = 0;
                return SpeakingMoment::Started;
            }
            return SpeakingMoment::Quiet;
        }

        if level >= self.release_threshold {
            self.quiet_blocks = 0;
            return SpeakingMoment::Continuing;
        }

        self.quiet_blocks += 1;
        if self.quiet_blocks >= self.blocks_to_close {
            self.speaking = false;
            self.quiet_blocks = 0;
            return SpeakingMoment::Ended;
        }
        SpeakingMoment::Continuing
    }

    /// Reports whether a turn is currently open.
    #[must_use]
    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    /// Closes the turn without waiting for silence, which is what releasing the key means.
    pub fn close_now(&mut self) {
        self.speaking = false;
        self.quiet_blocks = 0;
    }
}

/// Returns the root-mean-square amplitude of a block.
fn root_mean_square(block: &[f32]) -> f32 {
    if block.is_empty() {
        return 0.0;
    }
    let sum: f32 = block.iter().map(|sample| sample * sample).sum();
    (sum / block.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate() -> SampleRateHz {
        SampleRateHz::new(16_000)
    }

    fn speech(blocks: usize, samples: usize) -> Vec<f32> {
        let mut audio = Vec::with_capacity(blocks * samples);
        for index in 0..blocks * samples {
            audio.push(0.25 * (index as f32 * 0.05).sin());
        }
        audio
    }

    #[test]
    fn the_pre_roll_keeps_exactly_the_span_it_promises() {
        let mut pre_roll = PreRoll::for_span(PRE_ROLL_SPAN, rate());

        assert_eq!(pre_roll.capacity(), 4_800);
        pre_roll.push(&speech(1, 4_000));
        assert_eq!(pre_roll.len(), 4_000);

        pre_roll.push(&speech(1, 4_000));
        assert_eq!(
            pre_roll.len(),
            4_800,
            "the oldest audio makes room for the newest"
        );
    }

    #[test]
    fn the_pre_roll_keeps_the_newest_audio_of_a_long_block() {
        let mut pre_roll = PreRoll::for_span(PRE_ROLL_SPAN, rate());
        let mut audio: Vec<f32> = (0..10_000).map(|index| index as f32).collect();
        audio.push(9_999.0);

        pre_roll.push(&audio);

        let mut drained = Vec::new();
        pre_roll.drain_into(&mut drained);
        assert_eq!(drained.len(), 4_800);
        assert_eq!(
            drained.last().copied(),
            Some(9_999.0),
            "the newest sample survives"
        );
    }

    #[test]
    fn draining_the_pre_roll_hands_the_turn_its_first_syllable() {
        let mut pre_roll = PreRoll::for_span(PRE_ROLL_SPAN, rate());
        pre_roll.push(&speech(1, 1_000));

        let mut turn = Vec::new();
        pre_roll.drain_into(&mut turn);

        assert_eq!(turn.len(), 1_000);
        assert!(pre_roll.is_empty(), "a turn takes the pre-roll once");
    }

    #[test]
    fn speech_opens_a_turn_and_a_long_silence_closes_it() {
        let block = Duration::from_millis(20);
        let mut activity = VoiceActivity::with_margin(Duration::from_millis(800), block);
        let loud = speech(1, 320);
        let quiet = vec![0.0_f32; 320];

        assert_eq!(activity.observe(&quiet), SpeakingMoment::Quiet);
        assert_eq!(activity.observe(&loud), SpeakingMoment::Started);
        assert_eq!(activity.observe(&loud), SpeakingMoment::Continuing);

        // 800 ms of 20 ms blocks is forty blocks: a short pause must not close the turn.
        for _ in 0..39 {
            assert_eq!(activity.observe(&quiet), SpeakingMoment::Continuing);
        }
        assert_eq!(activity.observe(&quiet), SpeakingMoment::Ended);
        assert!(!activity.is_speaking());
    }

    #[test]
    fn a_breath_inside_a_sentence_does_not_split_the_turn() {
        let block = Duration::from_millis(20);
        let mut activity = VoiceActivity::with_margin(Duration::from_millis(800), block);
        let loud = speech(1, 320);
        let quiet = vec![0.0_f32; 320];

        activity.observe(&loud);
        for _ in 0..20 {
            activity.observe(&quiet);
        }
        assert_eq!(
            activity.observe(&loud),
            SpeakingMoment::Continuing,
            "the speaker resumes before the hangover expires"
        );
    }

    #[test]
    fn releasing_the_key_closes_the_turn_without_waiting_for_silence() {
        let mut activity =
            VoiceActivity::with_margin(Duration::from_millis(800), Duration::from_millis(20));
        activity.observe(&speech(1, 320));

        activity.close_now();

        assert!(!activity.is_speaking());
    }
}
