//! The log-mel frontend a NeMo-family checkpoint expects.
//!
//! The numbers come from the model's own manifest: pre-emphasis, a centred Hann window, a power
//! spectrum, triangular filters on the mel scale and a natural logarithm. Getting any of them wrong
//! still produces plausible-looking features, so the tests pin the properties that a wrong
//! implementation breaks instead of pinning the arithmetic itself.

use std::f64::consts::PI;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;

use crate::domain::genai_speech::GenaiSpeechModel;

/// The frontend parameters a manifest states.
#[derive(Debug, Clone, Copy)]
pub struct MelParameters {
    /// Sample rate of the audio the frontend receives.
    pub sample_rate: u32,
    /// FFT length.
    pub fft_size: usize,
    /// Samples between analysis frames.
    pub hop_length: usize,
    /// Analysis window, centred in the FFT.
    pub win_length: usize,
    /// Mel channels to produce.
    pub mel_bins: usize,
    /// Pre-emphasis applied before the transform.
    pub pre_emphasis: f32,
    /// Floor added before the logarithm.
    pub log_eps: f32,
}

impl MelParameters {
    /// Reads the frontend parameters out of a model manifest.
    #[must_use]
    pub fn from_manifest(model: &GenaiSpeechModel) -> Self {
        Self {
            sample_rate: model.sample_rate,
            fft_size: model.fft_size as usize,
            hop_length: model.hop_length as usize,
            win_length: model.win_length as usize,
            mel_bins: model.num_mels as usize,
            pre_emphasis: model.preemph,
            log_eps: model.log_eps,
        }
    }
}

/// One triangular filter of the mel bank.
#[derive(Debug, Clone)]
struct MelBand {
    weights: Vec<f32>,
    /// Frequency the band rises from.
    low_hz: f64,
    /// Frequency the band peaks at.
    peak_hz: f64,
    /// Frequency the band falls to.
    high_hz: f64,
}

/// Turns samples into frames of log-mel features.
pub struct MelFrontend {
    parameters: MelParameters,
    window: Vec<f32>,
    bands: Vec<MelBand>,
}

impl MelFrontend {
    /// Builds the window and the filter bank the parameters describe.
    #[must_use]
    pub fn new(parameters: MelParameters) -> Self {
        Self {
            window: hann_window(parameters.fft_size, parameters.win_length),
            bands: mel_bands(parameters),
            parameters,
        }
    }

    /// Returns how many frames a signal of that length produces.
    #[must_use]
    pub fn frame_count(&self, samples: usize) -> usize {
        1 + samples / self.parameters.hop_length
    }

    /// Returns the features of one frame range, laid out frame after frame.
    #[must_use]
    pub fn frames(&self, samples: &[f32], from: usize, count: usize) -> Vec<f32> {
        let emphasised = self.emphasis(samples);
        let bins = self.parameters.fft_size / 2 + 1;
        let padding = self.parameters.fft_size / 2;

        let mut planner = FftPlanner::<f32>::new();
        let transform = planner.plan_fft_forward(self.parameters.fft_size);
        let mut buffer = vec![Complex32::default(); self.parameters.fft_size];
        let mut power = vec![0.0_f32; bins];

        let mut features = Vec::with_capacity(count * self.parameters.mel_bins);
        for frame in from..from + count {
            let centre = frame * self.parameters.hop_length;
            for (index, slot) in buffer.iter_mut().enumerate() {
                let position = centre as isize + index as isize - padding as isize;
                let sample = if position < 0 || position as usize >= emphasised.len() {
                    0.0
                } else {
                    emphasised[position as usize]
                };
                *slot = Complex32::new(sample * self.window[index], 0.0);
            }
            transform.process(&mut buffer);

            for (bin, value) in buffer[..bins].iter().enumerate() {
                power[bin] = value.norm_sqr();
            }
            for band in &self.bands {
                let mut energy = 0.0_f32;
                for (bin, weight) in band.weights.iter().enumerate() {
                    energy += weight * power[bin];
                }
                features.push((energy + self.parameters.log_eps).ln());
            }
        }
        features
    }

    /// Returns the peak frequency of every band, for diagnostics.
    #[must_use]
    pub fn band_peaks_hz(&self) -> Vec<f64> {
        self.bands.iter().map(|band| band.peak_hz).collect()
    }

    /// Applies the pre-emphasis the manifest asks for.
    fn emphasis(&self, samples: &[f32]) -> Vec<f32> {
        let mut emphasised = Vec::with_capacity(samples.len());
        emphasised.extend(samples.first().copied());
        for pair in samples.windows(2) {
            emphasised.push(pair[1] - self.parameters.pre_emphasis * pair[0]);
        }
        emphasised
    }

    /// Returns the frequency range of one band, so a caller can explain what it measured.
    #[must_use]
    pub fn band_range_hz(&self, index: usize) -> Option<(f64, f64)> {
        self.bands
            .get(index)
            .map(|band| (band.low_hz, band.high_hz))
    }

    /// Returns the peak frequencies a test can compare against.
    #[cfg(test)]
    fn peaks(&self) -> Vec<f64> {
        self.bands.iter().map(|band| band.peak_hz).collect()
    }
}

/// Builds a Hann window of `length`, centred inside an FFT of `fft_size`.
fn hann_window(fft_size: usize, length: usize) -> Vec<f32> {
    let mut window = vec![0.0_f32; fft_size];
    let offset = fft_size.saturating_sub(length) / 2;
    for index in 0..length.min(fft_size - offset) {
        let phase = 2.0 * PI * index as f64 / length as f64;
        window[offset + index] = (0.5 - 0.5 * phase.cos()) as f32;
    }
    window
}

/// Builds the triangular mel bands with the slaney scale librosa uses.
fn mel_bands(parameters: MelParameters) -> Vec<MelBand> {
    let lowest = 0.0;
    let highest = f64::from(parameters.sample_rate) / 2.0;
    let low_mel = hz_to_mel(lowest);
    let high_mel = hz_to_mel(highest);
    let edges: Vec<f64> = (0..parameters.mel_bins + 2)
        .map(|index| {
            let position =
                low_mel + (high_mel - low_mel) * index as f64 / (parameters.mel_bins + 1) as f64;
            mel_to_hz(position)
        })
        .collect();

    let bins = parameters.fft_size / 2 + 1;
    let frequencies: Vec<f64> = (0..bins)
        .map(|index| highest * index as f64 / (bins - 1) as f64)
        .collect();

    (0..parameters.mel_bins)
        .map(|band| {
            let (low, peak, high) = (edges[band], edges[band + 1], edges[band + 2]);
            let normalization = 2.0 / (high - low);
            let weights = frequencies
                .iter()
                .map(|frequency| {
                    let rising = (frequency - low) / (peak - low);
                    let falling = (high - frequency) / (high - peak);
                    (rising.min(falling).max(0.0) * normalization) as f32
                })
                .collect();
            MelBand {
                weights,
                low_hz: low,
                peak_hz: peak,
                high_hz: high,
            }
        })
        .collect()
}

/// Maps hertz onto the slaney mel scale.
fn hz_to_mel(frequency: f64) -> f64 {
    let step = 200.0 / 3.0;
    let minimum_log_hz = 1_000.0;
    let minimum_log_mel = minimum_log_hz / step;
    let log_step = 6.4_f64.ln() / 27.0;
    if frequency < minimum_log_hz {
        frequency / step
    } else {
        minimum_log_mel + (frequency / minimum_log_hz).ln() / log_step
    }
}

/// Maps the slaney mel scale back onto hertz.
fn mel_to_hz(mel: f64) -> f64 {
    let step = 200.0 / 3.0;
    let minimum_log_hz = 1_000.0;
    let minimum_log_mel = minimum_log_hz / step;
    let log_step = 6.4_f64.ln() / 27.0;
    if mel < minimum_log_mel {
        step * mel
    } else {
        minimum_log_hz * (log_step * (mel - minimum_log_mel)).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nemotron_frontend() -> MelFrontend {
        MelFrontend::new(MelParameters {
            sample_rate: 16_000,
            fft_size: 512,
            hop_length: 160,
            win_length: 400,
            mel_bins: 128,
            pre_emphasis: 0.97,
            log_eps: 5.960_464_5e-8,
        })
    }

    fn tone(frequency: f32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|index| {
                (2.0 * std::f32::consts::PI * frequency * index as f32 / 16_000.0).sin() * 0.5
            })
            .collect()
    }

    #[test]
    fn the_frame_count_matches_the_hop_and_the_centred_window() {
        let frontend = nemotron_frontend();

        assert_eq!(frontend.frame_count(16_000), 101);
        assert_eq!(frontend.frame_count(8_960), 57);
        assert_eq!(frontend.frames(&vec![0.0; 8_960], 0, 2).len(), 2 * 128);
    }

    #[test]
    fn silence_sits_exactly_on_the_logarithm_floor() {
        let frontend = nemotron_frontend();

        let features = frontend.frames(&vec![0.0; 1_600], 0, 1);

        for value in features {
            assert!((value - 5.960_464_5e-8_f32.ln()).abs() < 1e-4, "{value}");
        }
    }

    #[test]
    fn doubling_the_amplitude_adds_the_logarithm_of_four_where_energy_dominates() {
        let frontend = nemotron_frontend();
        let quiet = tone(1_000.0, 1_600);
        let loud: Vec<f32> = quiet.iter().map(|sample| sample * 2.0).collect();

        let quiet_features = frontend.frames(&quiet, 4, 1);
        let loud_features = frontend.frames(&loud, 4, 1);

        // Bands that carry no energy sit on the logarithm floor, where scaling changes nothing; the
        // property belongs to the bands the tone actually reaches.
        let peak = quiet_features
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .map(|(index, _)| index)
            .expect("one frame has bands");
        let expected = 4.0_f32.ln();
        let difference = loud_features[peak] - quiet_features[peak];

        assert!(
            (difference - expected).abs() < 1e-3,
            "{difference} vs {expected}"
        );
    }

    #[test]
    fn a_thousand_hertz_tone_peaks_in_the_band_that_covers_a_thousand_hertz() {
        let frontend = nemotron_frontend();
        let features = frontend.frames(&tone(1_000.0, 3_200), 8, 1);

        let peak = features
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .map(|(index, _)| index)
            .expect("one frame has bands");
        let (low, high) = frontend.band_range_hz(peak).expect("that band exists");

        assert!(low <= 1_000.0 && 1_000.0 <= high, "{peak}: {low}..{high}");
    }

    #[test]
    fn the_bands_rise_with_frequency_on_the_slaney_scale() {
        let frontend = nemotron_frontend();
        let peaks = frontend.peaks();

        assert_eq!(peaks.len(), 128);
        assert!(peaks.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(peaks[0] < 100.0, "the first band starts low: {}", peaks[0]);
        assert!(
            peaks[127] > 6_000.0,
            "the last band reaches the top: {}",
            peaks[127]
        );
    }
}
