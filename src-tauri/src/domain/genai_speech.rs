//! The typed contract a multi-graph speech checkpoint publishes.
//!
//! `onnx-community` exports declare their own interface in `genai_config.json`: which graph does
//! what, the names of its inputs and outputs, and the frontend parameters. Reading that file instead
//! of hardcoding the numbers is what lets one adapter run any checkpoint of this family, and makes a
//! missing or renamed tensor a reported error rather than a silent wrong shape.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Name of the contract file inside a model directory.
pub const CONFIG_FILE: &str = "genai_config.json";

/// A speech checkpoint described by its own manifest.
#[derive(Debug, Clone, Deserialize)]
pub struct GenaiSpeechConfig {
    /// The model section.
    pub model: GenaiSpeechModel,
}

/// The model section of the manifest.
#[derive(Debug, Clone, Deserialize)]
pub struct GenaiSpeechModel {
    /// Family name, such as `nemotron_speech`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Size of the output vocabulary, blank included.
    #[serde(default)]
    pub vocab_size: u32,
    /// Mel channels the frontend must produce.
    #[serde(default)]
    pub num_mels: u32,
    /// FFT length of the frontend.
    #[serde(default)]
    pub fft_size: u32,
    /// Hop between analysis frames, in samples.
    #[serde(default)]
    pub hop_length: u32,
    /// Analysis window, in samples.
    #[serde(default)]
    pub win_length: u32,
    /// Pre-emphasis coefficient applied before the transform.
    pub preemph: f32,
    /// Floor added before the logarithm.
    pub log_eps: f32,
    /// Samples collapsed into one encoded frame.
    #[serde(default)]
    pub subsampling_factor: u32,
    /// Encoded frames the encoder keeps as left context.
    pub left_context: u32,
    /// Frames of convolution context the encoder keeps.
    pub conv_context: u32,
    /// Mel frames of look-back the encoder wants prepended to every chunk.
    pub pre_encode_cache_size: u32,
    /// Sample rate the frontend expects.
    #[serde(default)]
    pub sample_rate: u32,
    /// Samples per streaming chunk.
    #[serde(default)]
    pub chunk_samples: u32,
    /// Identifier of the blank symbol.
    pub blank_id: u32,
    /// Cap on symbols emitted without advancing the encoder.
    pub max_symbols_per_step: u32,
    /// The acoustic encoder.
    pub encoder: GenaiGraph,
    /// The prediction network.
    pub decoder: GenaiGraph,
    /// The joint network.
    pub joiner: GenaiGraph,
}

/// One graph of the checkpoint and the names it uses.
#[derive(Debug, Clone, Deserialize)]
pub struct GenaiGraph {
    /// File name inside the model directory.
    pub filename: String,
    /// Hidden width, when the manifest states it.
    #[serde(default)]
    pub hidden_size: Option<u32>,
    /// Layer count, when the manifest states it.
    #[serde(default)]
    pub num_hidden_layers: Option<u32>,
    /// Logical input name to tensor name.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    /// Logical output name to tensor name.
    #[serde(default)]
    pub outputs: BTreeMap<String, String>,
}

impl GenaiGraph {
    /// Returns the tensor name declared for one logical input.
    #[must_use]
    pub fn input(&self, logical: &str) -> Option<&str> {
        self.inputs.get(logical).map(String::as_str)
    }

    /// Returns the tensor name declared for one logical output.
    #[must_use]
    pub fn output(&self, logical: &str) -> Option<&str> {
        self.outputs.get(logical).map(String::as_str)
    }
}

impl GenaiSpeechModel {
    /// Reads the manifest a model directory carries.
    ///
    /// # Errors
    ///
    /// Returns the reason the text cannot describe a streaming checkpoints, so the caller can show
    /// it instead of loading half a model.
    pub fn from_json(text: &str) -> Result<Self, SpeechManifestError> {
        let config: GenaiSpeechConfig =
            serde_json::from_str(text).map_err(|error| SpeechManifestError::Malformed {
                reason: error.to_string(),
            })?;
        let model = config.model;
        model.validate()?;
        Ok(model)
    }

    /// Rejects a manifest this adapter cannot honour.
    ///
    /// # Errors
    ///
    /// Returns the first missing or unsupported field.
    fn validate(&self) -> Result<(), SpeechManifestError> {
        if self.kind != "nemotron_speech" {
            return Err(SpeechManifestError::Unsupported {
                kind: self.kind.clone(),
            });
        }
        let zeroed = [
            ("num_mels", self.num_mels),
            ("fft_size", self.fft_size),
            ("hop_length", self.hop_length),
            ("win_length", self.win_length),
            ("chunk_samples", self.chunk_samples),
            ("sample_rate", self.sample_rate),
        ];
        for (field, value) in zeroed {
            if value == 0 {
                return Err(SpeechManifestError::Missing { field });
            }
        }
        for (field, graph) in [
            ("encoder", &self.encoder),
            ("decoder", &self.decoder),
            ("joiner", &self.joiner),
        ] {
            if graph.filename.is_empty() || graph.inputs.is_empty() {
                return Err(SpeechManifestError::Missing { field });
            }
        }
        Ok(())
    }

    /// Returns how many mel frames one chunk contributes.
    ///
    /// The manifest states samples per chunk, and the frontend turns them into `hop`-spaced frames.
    #[must_use]
    pub fn frames_per_chunk(&self) -> usize {
        (self.chunk_samples / self.hop_length) as usize
    }

    /// Returns how many mel frames the encoder consumes per chunk, context included.
    #[must_use]
    pub fn features_per_chunk(&self) -> usize {
        self.frames_per_chunk() + self.pre_encode_cache_size as usize
    }

    /// Returns the shape of the channel cache, as the encoder declares it.
    #[must_use]
    pub fn channel_cache_shape(&self) -> Vec<i64> {
        vec![
            1,
            i64::from(self.encoder.num_hidden_layers.unwrap_or_default()),
            i64::from(self.left_context),
            i64::from(self.encoder.hidden_size.unwrap_or_default()),
        ]
    }

    /// Returns the shape of the convolution cache, as the encoder declares it.
    #[must_use]
    pub fn time_cache_shape(&self) -> Vec<i64> {
        vec![
            1,
            i64::from(self.encoder.num_hidden_layers.unwrap_or_default()),
            i64::from(self.encoder.hidden_size.unwrap_or_default()),
            i64::from(self.conv_context),
        ]
    }

    /// Returns the width of the prediction network.
    #[must_use]
    pub fn decoder_hidden(&self) -> usize {
        self.decoder.hidden_size.unwrap_or_default() as usize
    }

    /// Returns the shape of the prediction network's recurrent state.
    #[must_use]
    pub fn decoder_state_shape(&self) -> Vec<i64> {
        vec![
            i64::from(self.decoder.num_hidden_layers.unwrap_or_default()),
            1,
            i64::from(self.decoder.hidden_size.unwrap_or_default()),
        ]
    }
}

/// Why a manifest cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpeechManifestError {
    /// The file is not the JSON this adapter expects.
    #[error("the model manifest is not valid JSON: {reason}")]
    Malformed {
        /// Parser message.
        reason: String,
    },
    /// The manifest describes a family this adapter does not implement.
    #[error("this checkpoint declares the `{kind}` family, which has no adapter yet")]
    Unsupported {
        /// Declared family.
        kind: String,
    },
    /// A required field is absent or zero.
    #[error("the model manifest does not state `{field}`")]
    Missing {
        /// Offending field.
        field: &'static str,
    },
}

/// Turns the model's own token identifiers into text.
///
/// The checkpoint ships a `tokenizer.json` written for a JavaScript library, with a field name the
/// strict parser rejects, so only the vocabulary is read from it. SentencePiece marks word starts with
/// `▁`, and control tokens are wrapped in angle brackets and never spoken.
#[derive(Debug, Clone, Default)]
pub struct Detokenizer {
    vocabulary: Vec<String>,
}

impl Detokenizer {
    /// Reads the vocabulary out of a `tokenizer.json`.
    ///
    /// # Errors
    ///
    /// Returns the reason the file carries no usable vocabulary.
    pub fn from_tokenizer_json(text: &str) -> Result<Self, SpeechManifestError> {
        let parsed: serde_json::Value =
            serde_json::from_str(text).map_err(|error| SpeechManifestError::Malformed {
                reason: error.to_string(),
            })?;
        let pieces = parsed
            .get("model")
            .and_then(|model| model.get("vocab"))
            .and_then(serde_json::Value::as_array)
            .ok_or(SpeechManifestError::Missing {
                field: "tokenizer vocabulary",
            })?;

        // The vocabulary is a list of `[piece, score]` pairs, ordered by identifier.
        let vocabulary = pieces
            .iter()
            .map(|entry| {
                entry
                    .get(0)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        Ok(Self { vocabulary })
    }

    /// Returns how many identifiers the vocabulary holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.vocabulary.len()
    }

    /// Returns whether the vocabulary is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vocabulary.is_empty()
    }

    /// Turns identifiers into the words they spell.
    #[must_use]
    pub fn decode(&self, tokens: &[u32]) -> String {
        let mut text = String::new();
        for token in tokens {
            let Some(piece) = self.vocabulary.get(*token as usize) else {
                continue;
            };
            if Self::is_control(piece) {
                continue;
            }
            text.push_str(&piece.replace('\u{2581}', " "));
        }
        Self::tidy(&text)
    }

    /// Reports whether a piece is a control token rather than speech.
    fn is_control(piece: &str) -> bool {
        piece.starts_with('<') && piece.ends_with('>')
    }

    /// Collapses the whitespace the pieces introduce.
    fn tidy(text: &str) -> String {
        let mut tidy = String::with_capacity(text.len());
        let mut previous_was_space = true;
        for character in text.chars() {
            if character.is_whitespace() {
                if !previous_was_space {
                    tidy.push(' ');
                }
                previous_was_space = true;
                continue;
            }
            tidy.push(character);
            previous_was_space = false;
        }
        tidy.trim_end().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest of `onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4`, verbatim.
    const NEMOTRON_MANIFEST: &str = r#"{
      "model": {
        "type": "nemotron_speech",
        "vocab_size": 13088,
        "num_mels": 128,
        "fft_size": 512,
        "hop_length": 160,
        "win_length": 400,
        "preemph": 0.97,
        "log_eps": 5.96046448e-08,
        "subsampling_factor": 8,
        "left_context": 56,
        "conv_context": 8,
        "pre_encode_cache_size": 9,
        "sample_rate": 16000,
        "chunk_samples": 8960,
        "blank_id": 13087,
        "max_symbols_per_step": 10,
        "encoder": {
          "filename": "encoder.onnx",
          "hidden_size": 1024,
          "num_hidden_layers": 24,
          "inputs": {
            "audio_features": "audio_signal",
            "input_lengths": "length",
            "cache_last_channel": "cache_last_channel",
            "cache_last_time": "cache_last_time",
            "cache_last_channel_len": "cache_last_channel_len",
            "lang_id": "lang_id"
          },
          "outputs": {
            "encoder_outputs": "outputs",
            "output_lengths": "encoded_lengths",
            "cache_last_channel_next": "cache_last_channel_next",
            "cache_last_time_next": "cache_last_time_next",
            "cache_last_channel_len_next": "cache_last_channel_len_next"
          }
        },
        "decoder": {
          "filename": "decoder.onnx",
          "hidden_size": 640,
          "num_hidden_layers": 2,
          "inputs": {
            "targets": "targets",
            "lstm_hidden_state": "h_in",
            "lstm_cell_state": "c_in"
          },
          "outputs": {
            "outputs": "decoder_output",
            "lstm_hidden_state": "h_out",
            "lstm_cell_state": "c_out"
          }
        },
        "joiner": {
          "filename": "joint.onnx",
          "inputs": {
            "encoder_outputs": "encoder_output",
            "decoder_outputs": "decoder_output"
          },
          "outputs": {
            "logits": "joint_output"
          }
        }
      }
    }"#;

    #[test]
    fn the_manifest_states_the_chunking_the_encoder_expects() {
        let model =
            GenaiSpeechModel::from_json(NEMOTRON_MANIFEST).expect("the real manifest parses");

        assert_eq!(model.frames_per_chunk(), 56);
        assert_eq!(model.features_per_chunk(), 65);
        assert_eq!(model.decoder_hidden(), 640);
        assert_eq!(model.blank_id, 13_087);
        assert_eq!(model.max_symbols_per_step, 10);
        assert_eq!(model.channel_cache_shape(), vec![1, 24, 56, 1_024]);
        assert_eq!(model.time_cache_shape(), vec![1, 24, 1_024, 8]);
        assert_eq!(model.decoder_state_shape(), vec![2, 1, 640]);
    }

    #[test]
    fn the_manifest_names_every_tensor_the_engine_has_to_feed() {
        let model =
            GenaiSpeechModel::from_json(NEMOTRON_MANIFEST).expect("the real manifest parses");

        assert_eq!(model.encoder.input("audio_features"), Some("audio_signal"));
        assert_eq!(model.encoder.output("encoder_outputs"), Some("outputs"));
        assert_eq!(model.decoder.input("lstm_hidden_state"), Some("h_in"));
        assert_eq!(model.joiner.output("logits"), Some("joint_output"));
    }

    #[test]
    fn a_manifest_of_another_family_is_refused_with_its_name() {
        let other = NEMOTRON_MANIFEST.replace("nemotron_speech", "whisper");

        let outcome = GenaiSpeechModel::from_json(&other).unwrap_err();

        assert_eq!(
            outcome,
            SpeechManifestError::Unsupported {
                kind: "whisper".to_owned()
            }
        );
    }

    #[test]
    fn a_manifest_without_a_frontend_is_refused_instead_of_guessed() {
        let broken = NEMOTRON_MANIFEST.replace("\"num_mels\": 128,", "");

        let outcome = GenaiSpeechModel::from_json(&broken).unwrap_err();

        assert_eq!(outcome, SpeechManifestError::Missing { field: "num_mels" });
    }

    const TOKENIZER_SHAPE: &str = r#"{
      "version": "1.0",
      "model": {
        "type": "Unigram",
        "vocab": [["<unk>", 0.0], ["\u2581And", -1.0], ["\u2581", -2.0], ["so", -3.0],
                  ["<en-US>", -4.0], ["\u2581my", -5.0]]
      }
    }"#;

    #[test]
    fn pieces_are_joined_into_words_and_control_tokens_are_dropped() {
        let detokenizer =
            Detokenizer::from_tokenizer_json(TOKENIZER_SHAPE).expect("the vocabulary is readable");

        assert_eq!(detokenizer.decode(&[1, 2, 3]), "And so");
        assert_eq!(detokenizer.decode(&[4, 1, 2, 5]), "And my");
    }

    #[test]
    fn decoding_ignores_identifiers_the_vocabulary_does_not_hold() {
        let detokenizer =
            Detokenizer::from_tokenizer_json(TOKENIZER_SHAPE).expect("the vocabulary is readable");

        // An identifier the vocabulary does not hold contributes nothing, and the pieces it sat
        // between still join, which is all an out-of-range logit can be allowed to do.
        assert_eq!(detokenizer.decode(&[99]), "");
        assert_eq!(detokenizer.decode(&[1, 99]), "And");
    }

    #[test]
    fn a_file_without_a_vocabulary_is_refused() {
        let outcome = Detokenizer::from_tokenizer_json(r#"{"model": {"type": "Unigram"}}"#);

        assert_eq!(
            outcome.err(),
            Some(SpeechManifestError::Missing {
                field: "tokenizer vocabulary"
            })
        );
    }
}
