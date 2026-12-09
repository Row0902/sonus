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
use crate::domain::listening::{PRE_ROLL_SPAN, PreRoll, SpeakingMoment, VoiceActivity};
use crate::domain::ports::{AudioCapture, CaptureEvent, CaptureSink, PortError};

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
    let mut mono = Vec::with_capacity(interleaved.len() / channels.max(1) + 1);
    mixdown_into(interleaved, channels, &mut mono);
    mono
}

/// Mixes interleaved samples into mono, reusing the destination buffer.
///
/// The pipeline calls this once per block on its own thread, so it allocates nothing after the first
/// block has sized the buffer.
fn mixdown_into(interleaved: &[f32], channels: usize, destination: &mut Vec<f32>) {
    let channels = channels.max(1);
    for frame in interleaved.chunks(channels) {
        let sum: f32 = frame.iter().sum();
        destination.push(sum / frame.len() as f32);
    }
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

/// What the device callback and the application send to the capture pipeline.
enum PipelineCommand {
    /// Interleaved samples straight from the device.
    Block(Vec<f32>),
    /// Open a turn: the pre-roll goes first, so the first syllable is kept.
    BeginTurn,
    /// Close the turn and acknowledge once the resampler has been flushed.
    EndTurn(std::sync::mpsc::SyncSender<()>),
    /// Leave the pipeline for good.
    Shutdown(std::sync::mpsc::SyncSender<()>),
}

/// Buffers kept in flight between the callback and the worker.
///
/// The callback takes one, fills it and sends it; the worker sends it back. With no buffer free the
/// callback drops the block instead of blocking the audio thread, which is the only acceptable
/// failure when the alternative is a glitch in every other application on the machine.
const PIPELINE_BUFFERS: usize = 32;

/// Room for one device block; a longer block is dropped rather than grown in the callback.
const BLOCK_CAPACITY: usize = 16_384;

/// Opens the default microphone and delivers 16 kHz mono frames.
///
/// The audio callback does no work beyond copying samples into a recycled buffer: mixing to mono,
/// resampling, the voice decision and the chunking all happen on the pipeline thread. That is what
/// keeps the device callback short enough to never miss a period, which would drop audio.
///
/// The stream is bound to the thread that opened it, which is why [`AudioCapture`] does not require
/// `Send`.
#[derive(Default)]
pub struct CpalMicrophone {
    stream: Option<cpal::Stream>,
    commands: Option<std::sync::mpsc::SyncSender<PipelineCommand>>,
    worker: Option<std::thread::JoinHandle<()>>,
    dropped_blocks: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl CpalMicrophone {
    /// Builds an idle microphone. Nothing is opened until [`AudioCapture::start`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns how many blocks the callback had to drop because the pipeline was behind.
    #[must_use]
    pub fn dropped_blocks(&self) -> u64 {
        self.dropped_blocks
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sends one command, reporting a closed pipeline instead of panicking on it.
    fn send(&self, command: PipelineCommand) -> Result<(), PortError> {
        self.commands
            .as_ref()
            .ok_or_else(|| PortError::Audio("the microphone is not open".to_owned()))?
            .send(command)
            .map_err(|_| PortError::Audio("the capture pipeline stopped".to_owned()))
    }
}

impl AudioCapture for CpalMicrophone {
    fn start(&mut self, sink: CaptureSink) -> Result<(), PortError> {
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
        let converter = SixteenKilohertzResampler::for_source_rate(rate)?;

        let (send_command, commands) = std::sync::mpsc::sync_channel(PIPELINE_BUFFERS);
        let (send_buffer, buffers) = std::sync::mpsc::sync_channel::<Vec<f32>>(PIPELINE_BUFFERS);
        for _ in 0..PIPELINE_BUFFERS {
            send_buffer
                .try_send(Vec::with_capacity(BLOCK_CAPACITY))
                .map_err(|_| {
                    PortError::Audio("the capture buffers cannot be created".to_owned())
                })?;
        }

        let dropped = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let worker_dropped = std::sync::Arc::clone(&dropped);
        self.dropped_blocks = std::sync::Arc::clone(&dropped);
        self.worker = Some(
            std::thread::Builder::new()
                .name("sonus-capture".to_owned())
                .spawn(move || {
                    run_pipeline(
                        converter,
                        sink,
                        commands,
                        send_buffer,
                        channels,
                        worker_dropped,
                    );
                })
                .map_err(|error| {
                    PortError::Audio(format!("the capture thread did not start: {error}"))
                })?,
        );

        let send_blocks = send_command.clone();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => device.build_input_stream::<f32, _, _>(
                config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    hand_over(data.iter().copied(), &send_blocks, &buffers, &dropped);
                },
                report_device_error,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream::<i16, _, _>(
                config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    hand_over(
                        data.iter().map(|sample| f32::from(*sample) / 32_768.0),
                        &send_blocks,
                        &buffers,
                        &dropped,
                    );
                },
                report_device_error,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream::<u16, _, _>(
                config,
                move |data: &[u16], _: &cpal::InputCallbackInfo| {
                    hand_over(
                        data.iter()
                            .map(|sample| (f32::from(*sample) - 32_768.0) / 32_768.0),
                        &send_blocks,
                        &buffers,
                        &dropped,
                    );
                },
                report_device_error,
                None,
            ),
            other => {
                return Err(PortError::Audio(format!(
                    "the microphone uses an unsupported sample format: {other:?}"
                )));
            }
        }
        .map_err(|error| PortError::Audio(format!("cannot open the microphone: {error}")))?;

        stream
            .play()
            .map_err(|error| PortError::Audio(format!("cannot start the microphone: {error}")))?;

        self.stream = Some(stream);
        self.commands = Some(send_command);
        Ok(())
    }

    fn begin_turn(&mut self) -> Result<(), PortError> {
        self.send(PipelineCommand::BeginTurn)
    }

    fn end_turn(&mut self) -> Result<(), PortError> {
        let (acknowledge, acknowledged) = std::sync::mpsc::sync_channel(1);
        self.send(PipelineCommand::EndTurn(acknowledge))?;
        acknowledged
            .recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| PortError::Audio("the capture pipeline did not close the turn".to_owned()))
    }

    fn stop(&mut self) -> Result<(), PortError> {
        if let Some(stream) = self.stream.take() {
            stream.pause().map_err(|error| {
                PortError::Audio(format!("cannot stop the microphone: {error}"))
            })?;
        }
        if let Some(commands) = self.commands.take() {
            let (acknowledge, acknowledged) = std::sync::mpsc::sync_channel(1);
            let _ = commands.send(PipelineCommand::Shutdown(acknowledge));
            let _ = acknowledged.recv_timeout(std::time::Duration::from_secs(2));
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        Ok(())
    }

    fn is_capturing(&self) -> bool {
        self.stream.is_some()
    }

    fn warm_up(&mut self) -> Result<(), PortError> {
        if self.is_capturing() {
            return Ok(());
        }
        self.start(Box::new(|_event| {}))?;
        self.stop()
    }
}

/// Moves one device block into a recycled buffer and hands it over without blocking or allocating.
///
/// This runs on the audio thread: no locks, no heap growth, no waiting. A block that finds no free
/// buffer is counted and dropped, because blocking here would glitch every other application that
/// shares the device.
fn hand_over<I>(
    samples: I,
    blocks: &std::sync::mpsc::SyncSender<PipelineCommand>,
    recycled: &std::sync::mpsc::Receiver<Vec<f32>>,
    dropped: &std::sync::Arc<std::sync::atomic::AtomicU64>,
) where
    I: Iterator<Item = f32>,
{
    let Some(mut buffer) = recycled.try_recv().ok() else {
        dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return;
    };
    buffer.clear();
    for sample in samples {
        if buffer.len() == buffer.capacity() {
            dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            break;
        }
        buffer.push(sample);
    }

    if blocks.try_send(PipelineCommand::Block(buffer)).is_err() {
        // The pipeline is behind: the block is lost rather than the audio thread stalled.
        dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Owns the resampler, the pre-roll and the voice detector, on its own thread.
fn run_pipeline(
    mut converter: SixteenKilohertzResampler,
    mut sink: CaptureSink,
    commands: std::sync::mpsc::Receiver<PipelineCommand>,
    recycle: std::sync::mpsc::SyncSender<Vec<f32>>,
    channels: usize,
    dropped: std::sync::Arc<std::sync::atomic::AtomicU64>,
) {
    let mut pre_roll = PreRoll::for_span(PRE_ROLL_SPAN, SampleRateHz::new(16_000));
    let mut activity = VoiceActivity::with_margin(
        std::time::Duration::from_millis(800),
        std::time::Duration::from_millis(16),
    );
    let mut turn_open = false;
    let mut mono: Vec<f32> = Vec::with_capacity(BLOCK_CAPACITY);

    while let Ok(command) = commands.recv() {
        match command {
            PipelineCommand::Block(interleaved) => {
                mono.clear();
                mixdown_into(&interleaved, channels, &mut mono);
                let _ = recycle.try_send(interleaved);

                match converter.push(&mono) {
                    Ok(frames) => {
                        for frame in frames {
                            observe_frame(
                                &frame,
                                &mut pre_roll,
                                &mut activity,
                                &mut turn_open,
                                &mut sink,
                            );
                        }
                    }
                    Err(error) => tracing::warn!(%error, "a captured block was dropped"),
                }
            }
            PipelineCommand::BeginTurn => {
                turn_open = true;
                let mut carried = Vec::new();
                pre_roll.drain_into(&mut carried);
                if !carried.is_empty() {
                    sink(CaptureEvent::Frame(AudioFrame::new(carried)));
                }
            }
            PipelineCommand::EndTurn(acknowledge) => {
                // Everything still inside the resampler belongs to this turn.
                if let Ok(frames) = converter.flush() {
                    for frame in frames {
                        sink(CaptureEvent::Frame(frame));
                    }
                }
                turn_open = false;
                activity.close_now();
                pre_roll.clear();
                let _ = acknowledge.try_send(());
            }
            PipelineCommand::Shutdown(acknowledge) => {
                let _ = dropped;
                let _ = acknowledge.try_send(());
                break;
            }
        }
    }
}

/// Feeds one 16 kHz frame through the pre-roll, the detector and the sink.
fn observe_frame(
    frame: &AudioFrame,
    pre_roll: &mut PreRoll,
    activity: &mut VoiceActivity,
    turn_open: &mut bool,
    sink: &mut CaptureSink,
) {
    let moment = activity.observe(frame.samples());

    if !*turn_open {
        if moment != SpeakingMoment::Started {
            pre_roll.push(frame.samples());
            return;
        }
        // Speech began on its own: the turn starts with what was said before it was detected, and
        // this frame follows once, not twice, which is why it never enters the pre-roll.
        *turn_open = true;
        let mut carried = Vec::new();
        pre_roll.drain_into(&mut carried);
        if !carried.is_empty() {
            sink(CaptureEvent::Frame(AudioFrame::new(carried)));
        }
        sink(CaptureEvent::SpeechStarted);
        sink(CaptureEvent::Frame(frame.clone()));
        return;
    }

    sink(CaptureEvent::Frame(frame.clone()));
    if moment == SpeakingMoment::Ended {
        sink(CaptureEvent::SpeechEnded);
        *turn_open = false;
        pre_roll.clear();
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
    fn a_turn_opens_with_the_audio_captured_before_speech_was_detected() {
        let mut pre_roll = PreRoll::for_span(PRE_ROLL_SPAN, SampleRateHz::new(16_000));
        let mut activity = VoiceActivity::with_margin(
            std::time::Duration::from_millis(800),
            std::time::Duration::from_millis(16),
        );
        let mut turn_open = false;
        let recorded: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, usize)>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink_log = std::sync::Arc::clone(&recorded);
        let mut sink: CaptureSink = Box::new(move |event| {
            if let Ok(mut log) = sink_log.lock() {
                match event {
                    CaptureEvent::Frame(frame) => log.push(("frame", frame.samples().len())),
                    CaptureEvent::SpeechStarted => log.push(("started", 0)),
                    CaptureEvent::SpeechEnded => log.push(("ended", 0)),
                }
            }
        });
        let quiet = AudioFrame::new(vec![0.0; 256]);

        for _ in 0..3 {
            observe_frame(
                &quiet,
                &mut pre_roll,
                &mut activity,
                &mut turn_open,
                &mut sink,
            );
        }
        assert!(!turn_open, "silence alone does not open a turn");
        assert_eq!(pre_roll.len(), 3 * 256, "the pre-roll keeps what it heard");

        observe_frame(
            &AudioFrame::new(vec![0.2; 256]),
            &mut pre_roll,
            &mut activity,
            &mut turn_open,
            &mut sink,
        );

        let log = recorded.lock().expect("test mutex").clone();
        assert!(turn_open);
        assert_eq!(
            log[0],
            ("frame", 3 * 256),
            "the pre-roll is delivered first"
        );
        assert_eq!(log[1], ("started", 0));
        assert_eq!(
            log[2],
            ("frame", 256),
            "then the frame that crossed the threshold"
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
