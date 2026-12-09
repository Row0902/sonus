//! Microphone capture and the 16 kHz mono conversion every engine expects.
//!
//! `cpal` hands back a stream that is bound to the thread and COM apartment that created it, so a
//! [`CpalMicrophone`] is created, started and stopped on one thread; the port states that instead
//! of pretending a device handle is shareable.
//!
//! Conversion and tone synthesis are pure functions with tests; only the device calls are not.

use std::time::Duration;

use cpal::SampleFormat;
use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler as _};

use crate::domain::audio::{AudioFrame, SAMPLE_RATE_HZ, SampleRateHz};
use crate::domain::ports::{AudioCapture, FrameSink, PortError};

/// Frames buffered before one resampling call.
///
/// About 21 ms at 48 kHz: long enough for rubato's FFT window to be efficient, short enough that
/// the perceived latency stays under the budget in `CONTRACT.md` §9.
const CAPTURE_CHUNK_FRAMES: usize = 256;

/// Length of the fade applied to each end of a cue tone, so it never clicks.
const CUE_FADE: Duration = Duration::from_millis(5);

/// Converts a device stream to 16 kHz mono frames.
pub struct SixteenKilohertzResampler {
    conversion: RateConversion,
    pending: Vec<f32>,
}

/// How this device's rate relates to the rate the engine needs.
enum RateConversion {
    /// The device already delivers 16 kHz, so buffering is the only work left.
    Identical,
    /// The device needs a real resampling stage.
    Resampling(Box<Fft<f32>>),
}

impl SixteenKilohertzResampler {
    /// Builds a converter for a device that reports the given rate.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when the rate is zero or rubato rejects the conversion ratio.
    pub fn for_source_rate(source: SampleRateHz) -> Result<Self, PortError> {
        if source.get() == 0 {
            return Err(PortError::Audio(
                "the device reported a sample rate of zero".to_owned(),
            ));
        }

        let conversion = if source.get() == SAMPLE_RATE_HZ.get() {
            RateConversion::Identical
        } else {
            let resampler = Fft::<f32>::new(
                source.get() as usize,
                SAMPLE_RATE_HZ.get() as usize,
                CAPTURE_CHUNK_FRAMES,
                1,
                FixedSync::Input,
            )
            .map_err(|error| {
                PortError::Audio(format!(
                    "cannot resample {} Hz to {} Hz: {error}",
                    source.get(),
                    SAMPLE_RATE_HZ.get()
                ))
            })?;
            RateConversion::Resampling(Box::new(resampler))
        };

        Ok(Self {
            conversion,
            pending: Vec::with_capacity(CAPTURE_CHUNK_FRAMES),
        })
    }

    /// Appends device samples and returns every complete 16 kHz frame they produced.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when rubato cannot process a full chunk.
    pub fn push(&mut self, mono: &[f32]) -> Result<Vec<AudioFrame>, PortError> {
        self.pending.extend_from_slice(mono);

        let mut frames = Vec::new();
        while self.pending.len() >= CAPTURE_CHUNK_FRAMES {
            let chunk: Vec<f32> = self.pending.drain(..CAPTURE_CHUNK_FRAMES).collect();
            frames.push(self.convert_one_chunk(&chunk)?);
        }
        Ok(frames)
    }

    /// Processes the samples left over at the end of an utterance.
    ///
    /// The tail is padded with silence to a full chunk because the resampler only accepts fixed
    /// input sizes. Without this call the last few milliseconds of speech would be lost.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Audio`] when rubato cannot process the padded tail.
    pub fn flush(&mut self) -> Result<Vec<AudioFrame>, PortError> {
        if self.pending.is_empty() {
            return Ok(Vec::new());
        }
        let mut tail = std::mem::take(&mut self.pending);
        tail.resize(CAPTURE_CHUNK_FRAMES, 0.0);
        Ok(vec![self.convert_one_chunk(&tail)?])
    }

    /// Returns the samples that have not filled a chunk yet.
    #[must_use]
    pub fn pending_samples(&self) -> usize {
        self.pending.len()
    }

    /// Converts exactly one chunk of device samples.
    fn convert_one_chunk(&mut self, chunk: &[f32]) -> Result<AudioFrame, PortError> {
        match &mut self.conversion {
            RateConversion::Identical => Ok(AudioFrame::new(chunk.to_vec())),
            RateConversion::Resampling(resampler) => {
                let mut output = vec![0.0_f32; resampler.output_frames_max()];
                let capacity = output.len();
                let produced = {
                    let input = InterleavedSlice::new(chunk, 1, chunk.len()).map_err(|error| {
                        PortError::Audio(format!("cannot expose the captured chunk: {error}"))
                    })?;
                    let mut destination = InterleavedSlice::new_mut(&mut output, 1, capacity)
                        .map_err(|error| {
                            PortError::Audio(format!("cannot expose the output buffer: {error}"))
                        })?;
                    let (_consumed, produced) = resampler
                        .process_into_buffer(&input, &mut destination, None)
                        .map_err(|error| PortError::Audio(format!("resampling failed: {error}")))?;
                    produced
                };
                output.truncate(produced);
                Ok(AudioFrame::new(output))
            }
        }
    }
}

/// A cue tone played when capture starts or stops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueTone {
    /// Pitch of the tone in hertz.
    pub frequency_hz: u32,
    /// How long it sounds.
    pub duration: Duration,
    /// Peak amplitude in `0.0..=1.0`; the settings keep it low on purpose.
    pub amplitude: f32,
}

impl CueTone {
    /// The tone that marks the start of a capture: a short rise.
    pub const START: Self = Self {
        frequency_hz: 880,
        duration: Duration::from_millis(70),
        amplitude: 0.12,
    };

    /// The tone that marks the end of a capture: a lower note.
    pub const STOP: Self = Self {
        frequency_hz: 528,
        duration: Duration::from_millis(90),
        amplitude: 0.12,
    };
}

/// Synthesizes the tone as mono `f32` samples, with a short fade at both ends.
#[must_use]
pub fn cue_tone_samples(tone: &CueTone, rate: SampleRateHz) -> Vec<f32> {
    let rate_hz = rate.get();
    if rate_hz == 0 {
        return Vec::new();
    }

    let total = (rate_hz as u128 * tone.duration.as_millis() / 1_000) as usize;
    if total == 0 {
        return Vec::new();
    }

    let fade = ((rate_hz as u128 * CUE_FADE.as_millis() / 1_000) as usize).min(total / 2);
    let amplitude = tone.amplitude.clamp(0.0, 1.0);
    let step = std::f64::consts::TAU * f64::from(tone.frequency_hz) / f64::from(rate_hz);

    (0..total)
        .map(|index| {
            let wave = (step * index as f64).sin();
            let envelope = fade_envelope(index, total, fade);
            (wave * envelope * f64::from(amplitude)) as f32
        })
        .collect()
}

/// Returns the fade multiplier for one sample position.
fn fade_envelope(index: usize, total: usize, fade: usize) -> f64 {
    if fade == 0 {
        return 1.0;
    }
    let distance_to_edge = index.min(total.saturating_sub(1) - index);
    if distance_to_edge >= fade {
        1.0
    } else {
        distance_to_edge as f64 / fade as f64
    }
}

/// Averages an interleaved frame block down to mono.
#[must_use]
pub fn mixdown_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Converts signed 16-bit samples to the `-1.0..=1.0` range.
#[must_use]
pub fn from_signed_sixteen_bit(samples: &[i16]) -> Vec<f32> {
    const SCALE: f32 = 32_768.0;
    samples
        .iter()
        .map(|sample| f32::from(*sample) / SCALE)
        .collect()
}

/// Converts unsigned 16-bit samples to the `-1.0..=1.0` range, removing the `32768` bias.
#[must_use]
pub fn from_unsigned_sixteen_bit(samples: &[u16]) -> Vec<f32> {
    const BIAS: f32 = 32_768.0;
    const SCALE: f32 = 32_768.0;
    samples
        .iter()
        .map(|sample| (f32::from(*sample) - BIAS) / SCALE)
        .collect()
}

/// Opens the default microphone and delivers 16 kHz mono frames.
///
/// The stream is bound to the thread that opened it, which is why [`AudioCapture`] does not require
/// `Send`.
#[derive(Default)]
pub struct CpalMicrophone {
    stream: Option<cpal::Stream>,
}

impl CpalMicrophone {
    /// Builds an idle microphone. Nothing is opened until [`AudioCapture::start`].
    #[must_use]
    pub fn new() -> Self {
        Self { stream: None }
    }
}

impl AudioCapture for CpalMicrophone {
    fn start(&mut self, sink: FrameSink) -> Result<(), PortError> {
        if self.stream.is_some() {
            return Err(PortError::Audio(
                "the microphone is already open".to_owned(),
            ));
        }

        let host = cpal::default_host();
        let device = host.default_input_device().ok_or_else(|| {
            PortError::Audio("the system reports no default input device".to_owned())
        })?;
        let supported = device.default_input_config().map_err(|error| {
            PortError::Audio(format!(
                "the microphone exposes no usable configuration: {error}"
            ))
        })?;

        let config = supported.config();
        let channels = usize::from(config.channels);
        let rate = SampleRateHz::new(config.sample_rate);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => {
                let mut converter = SixteenKilohertzResampler::for_source_rate(rate)?;
                let mut sink = sink;
                device.build_input_stream::<f32, _, _>(
                    config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        deliver(&mut converter, mixdown_to_mono(data, channels), &mut sink);
                    },
                    report_device_error,
                    None,
                )
            }
            SampleFormat::I16 => {
                let mut converter = SixteenKilohertzResampler::for_source_rate(rate)?;
                let mut sink = sink;
                device.build_input_stream::<i16, _, _>(
                    config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        let mono = mixdown_to_mono(&from_signed_sixteen_bit(data), channels);
                        deliver(&mut converter, mono, &mut sink);
                    },
                    report_device_error,
                    None,
                )
            }
            SampleFormat::U16 => {
                let mut converter = SixteenKilohertzResampler::for_source_rate(rate)?;
                let mut sink = sink;
                device.build_input_stream::<u16, _, _>(
                    config,
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        let mono = mixdown_to_mono(&from_unsigned_sixteen_bit(data), channels);
                        deliver(&mut converter, mono, &mut sink);
                    },
                    report_device_error,
                    None,
                )
            }
            other => {
                return Err(PortError::Audio(format!(
                    "the microphone delivers {other:?}, which this build does not convert"
                )));
            }
        }
        .map_err(|error| PortError::Audio(format!("cannot open the microphone: {error}")))?;

        stream
            .play()
            .map_err(|error| PortError::Audio(format!("cannot start the microphone: {error}")))?;
        self.stream = Some(stream);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), PortError> {
        match self.stream.take() {
            Some(stream) => stream
                .pause()
                .map_err(|error| PortError::Audio(format!("cannot stop the microphone: {error}"))),
            None => Ok(()),
        }
    }

    fn is_capturing(&self) -> bool {
        self.stream.is_some()
    }

    fn warm_up(&mut self) -> Result<(), PortError> {
        if self.is_capturing() {
            return Ok(());
        }
        self.start(Box::new(|_frame| {}))?;
        self.stop()
    }
}

/// Pushes one block of mono samples through the converter and hands the frames to the sink.
fn deliver(converter: &mut SixteenKilohertzResampler, mono: Vec<f32>, sink: &mut FrameSink) {
    match converter.push(&mono) {
        Ok(frames) => {
            for frame in frames {
                sink(frame);
            }
        }
        Err(error) => tracing::warn!(%error, "a captured block was dropped"),
    }
}

/// Reports a device failure without stopping the process: the callback cannot return an error.
fn report_device_error(error: cpal::Error) {
    tracing::error!(%error, "the microphone reported an error");
}

/// Plays one cue tone on the default output device.
///
/// # Errors
///
/// Returns [`PortError::Audio`] when no output device exists or the stream cannot be built.
pub fn play_cue_tone(tone: &CueTone, rate: SampleRateHz) -> Result<(), PortError> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| {
        PortError::Audio("the system reports no default output device".to_owned())
    })?;
    let supported = device.default_output_config().map_err(|error| {
        PortError::Audio(format!("the speakers expose no configuration: {error}"))
    })?;

    let samples = cue_tone_samples(tone, rate);
    if samples.is_empty() {
        return Ok(());
    }

    let config = supported.config();
    let stream = device
        .build_output_stream::<f32, _, _>(
            config,
            move |output: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for (slot, sample) in output.iter_mut().zip(samples.iter()) {
                    *slot = *sample;
                }
            },
            report_device_error,
            None,
        )
        .map_err(|error| PortError::Audio(format!("cannot open the speakers: {error}")))?;

    stream
        .play()
        .map_err(|error| PortError::Audio(format!("cannot play the cue tone: {error}")))?;
    std::thread::sleep(tone.duration + CUE_FADE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one second sine at the given rate, used as a resampler fixture.
    fn sine(frequency_hz: f64, rate: u32, seconds: f64) -> Vec<f32> {
        let total = (f64::from(rate) * seconds) as usize;
        (0..total)
            .map(|index| {
                let step = std::f64::consts::TAU * frequency_hz / f64::from(rate);
                (step * index as f64).sin() as f32
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        let total: f32 = samples.iter().map(|sample| sample * sample).sum();
        (total / samples.len() as f32).sqrt()
    }

    #[test]
    fn a_sixteen_kilohertz_device_needs_no_resampling() {
        let mut converter = SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(16_000))
            .expect("valid rate");

        let frames = converter
            .push(&vec![0.25_f32; CAPTURE_CHUNK_FRAMES])
            .expect("identity conversion cannot fail");

        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].len(), CAPTURE_CHUNK_FRAMES);
        assert_eq!(frames[0].samples()[0], 0.25);
    }

    #[test]
    fn nothing_is_emitted_until_a_chunk_is_complete() {
        let mut converter = SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(48_000))
            .expect("valid rate");

        let frames = converter
            .push(&vec![0.0_f32; CAPTURE_CHUNK_FRAMES - 1])
            .expect("no error");

        assert!(frames.is_empty());
        assert_eq!(converter.pending_samples(), CAPTURE_CHUNK_FRAMES - 1);
    }

    #[test]
    fn forty_eight_kilohertz_becomes_sixteen_kilohertz_with_the_same_level() {
        let seconds = 1.0;
        let input = sine(1_000.0, 48_000, seconds);
        let mut converter = SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(48_000))
            .expect("valid rate");

        let mut produced = Vec::new();
        for chunk in input.chunks(CAPTURE_CHUNK_FRAMES) {
            for frame in converter.push(chunk).expect("resampling must succeed") {
                produced.extend_from_slice(frame.samples());
            }
        }
        for frame in converter.flush().expect("the tail must flush") {
            produced.extend_from_slice(frame.samples());
        }

        // One padded tail chunk plus the FFT delay is the allowed slack; the rate must not drift.
        let expected = (SAMPLE_RATE_HZ.get() as f64 * seconds) as usize;
        assert!(
            produced.len().abs_diff(expected) <= 500,
            "produced {} samples, expected about {expected}",
            produced.len()
        );
        // A unit sine has an RMS of 1/sqrt(2); a broken resampler changes the level.
        assert!((rms(&produced) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.05);
    }

    #[test]
    fn flushing_an_empty_tail_produces_nothing() {
        let mut converter = SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(48_000))
            .expect("valid rate");
        assert!(
            converter
                .flush()
                .expect("an empty flush cannot fail")
                .is_empty()
        );
    }

    #[test]
    fn the_tail_of_an_utterance_is_flushed_not_dropped() {
        let mut converter = SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(48_000))
            .expect("valid rate");
        let source = vec![0.1_f32; 300];
        let delivered: usize = converter
            .push(&source)
            .expect("no error")
            .iter()
            .map(|frame| frame.samples().len())
            .sum();
        let pending = converter.pending_samples();

        let flushed = converter.flush().expect("the tail must flush");

        // Whatever did not fill a frame at stop is still delivered, zero-padded, rather than lost.
        assert_eq!(converter.pending_samples(), 0);
        assert_eq!(flushed.len(), 1);
        assert!(
            pending > 0 && pending < 256,
            "the tail is smaller than a frame: {pending}"
        );
        let resampled = delivered
            + flushed
                .iter()
                .map(|frame| frame.samples().len())
                .sum::<usize>();
        // A third of the source, within the filter's own delay: the point is that the tail arrives,
        // not the exact length of a resampler this crate owns.
        let expected = source.len() / 3;
        assert!(
            (resampled as i64 - expected as i64).abs() <= 25,
            "{resampled} resampled from {} (expected about {expected})",
            source.len()
        );
    }

    #[test]
    fn a_zero_rate_is_refused_instead_of_dividing_by_zero() {
        assert!(SixteenKilohertzResampler::for_source_rate(SampleRateHz::new(0)).is_err());
    }

    #[test]
    fn stereo_channels_are_averaged_into_one() {
        let interleaved = [0.0, 1.0, 1.0, 0.0, 0.5, 0.5];
        assert_eq!(mixdown_to_mono(&interleaved, 2), vec![0.5, 0.5, 0.5]);
        assert_eq!(mixdown_to_mono(&interleaved, 1), interleaved.to_vec());
    }

    #[test]
    fn sixteen_bit_samples_map_to_the_unit_range() {
        let signed = from_signed_sixteen_bit(&[0, i16::MAX, i16::MIN]);
        assert!(signed[0].abs() < f32::EPSILON);
        assert!((signed[1] - 0.999_969_5).abs() < 1e-6);
        assert!((signed[2] + 1.0).abs() < f32::EPSILON);

        let unsigned = from_unsigned_sixteen_bit(&[32_768, 65_535, 0]);
        assert!(unsigned[0].abs() < f32::EPSILON);
        assert!((unsigned[1] - 0.999_969_5).abs() < 1e-6);
        assert!((unsigned[2] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_cue_tone_has_the_requested_length_and_starts_and_ends_silent() {
        let tone = CueTone::START;
        let samples = cue_tone_samples(&tone, SampleRateHz::new(48_000));

        assert_eq!(samples.len(), 3_360, "70 ms at 48 kHz");
        assert_eq!(samples.first().copied(), Some(0.0));
        assert!(samples.last().copied().unwrap_or(1.0).abs() < 0.02);
        assert!(
            samples
                .iter()
                .all(|sample| sample.abs() <= tone.amplitude + f32::EPSILON)
        );
    }

    #[test]
    fn a_cue_tone_keeps_its_pitch() {
        let tone = CueTone {
            frequency_hz: 1_000,
            duration: Duration::from_millis(500),
            amplitude: 1.0,
        };
        let samples = cue_tone_samples(&tone, SampleRateHz::new(16_000));
        let zero_crossings = samples
            .windows(2)
            .filter(|pair| pair[0].signum() != pair[1].signum())
            .count();

        // A 1 kHz tone over half a second crosses zero about 1000 times.
        assert!(
            zero_crossings.abs_diff(1_000) <= 4,
            "saw {zero_crossings} crossings"
        );
    }

    #[test]
    fn an_idle_microphone_reports_no_capture() {
        let microphone = CpalMicrophone::new();
        assert!(!microphone.is_capturing());
    }
}
