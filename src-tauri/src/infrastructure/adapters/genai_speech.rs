//! Streaming multi-graph ASR adapter, compiled only with the `asr-onnx` feature.
//!
//! This family of checkpoints is published as three separate graphs (encoder, decoder, joiner) plus
//! its own manifest, so it cannot go through a single-graph loader. The engine feeds the encoder one
//! chunk at a time with the caches it left behind, runs the prediction network and the joint network
//! greedily, and turns the emitted identifiers into text.
//!
//! Everything numeric comes from the manifest; anything the manifest does not state is a reported
//! error rather than a guess.

use std::path::{Path, PathBuf};

use ort::session::Session;
use ort::value::{PrimitiveTensorElementType, Tensor};

use crate::domain::audio::{AudioFrame, Transcript, TranscriptionEvent};
use crate::domain::genai_speech::{CONFIG_FILE, Detokenizer, GenaiSpeechModel};
use crate::domain::hardware::{HardwareProfile, PhysicalCoreBudget};
use crate::domain::model::RepoId;
use crate::domain::ports::{AsrEngine, PortError, model_directory_for};
use crate::infrastructure::mel_frontend::{MelFrontend, MelParameters};

/// Stops a runaway decode instead of filling memory with symbols.
const MAX_TOKENS: usize = 8_192;

/// Recognizes speech with a multi-graph ONNX checkpoint.
pub struct GenaiSpeechEngine {
    models_root: PathBuf,
    threads: PhysicalCoreBudget,
    recognizer: Option<StreamingRecognizer>,
    buffered: Vec<f32>,
}

impl GenaiSpeechEngine {
    /// Binds the engine to the models directory and the machine's inference budget.
    ///
    /// Nothing is loaded until [`AsrEngine::load`], so constructing the engine costs nothing.
    #[must_use]
    pub fn new(models_root: PathBuf, hardware: Option<&HardwareProfile>) -> Self {
        Self {
            models_root,
            threads: hardware.map_or_else(
                || PhysicalCoreBudget::new(1),
                HardwareProfile::inference_thread_budget,
            ),
            recognizer: None,
            buffered: Vec::new(),
        }
    }

    /// Returns how many samples are waiting to be transcribed.
    #[must_use]
    pub fn buffered_samples(&self) -> usize {
        self.buffered.len()
    }
}

#[async_trait::async_trait]
impl AsrEngine for GenaiSpeechEngine {
    async fn load(&mut self, repo: &RepoId) -> Result<(), PortError> {
        let directory = model_directory_for(&self.models_root, repo);
        let threads = self.threads.get();

        let recognizer = blocking(move || StreamingRecognizer::load(&directory, threads)).await?;

        self.recognizer = Some(recognizer);
        Ok(())
    }

    async fn push_audio(
        &mut self,
        frame: AudioFrame,
    ) -> Result<Option<TranscriptionEvent>, PortError> {
        // The chunking this model needs happens in `finish`, over the closed segment.
        self.buffered.extend_from_slice(frame.samples());
        Ok(None)
    }

    async fn finish(&mut self) -> Result<TranscriptionEvent, PortError> {
        let mut recognizer = self.recognizer.take().ok_or_else(|| {
            PortError::Engine("no model is loaded; download one before dictating".to_owned())
        })?;
        let samples = std::mem::take(&mut self.buffered);
        if samples.is_empty() {
            self.recognizer = Some(recognizer);
            return Err(PortError::Engine(
                "the session captured no audio".to_owned(),
            ));
        }

        let transcribed = blocking(move || {
            let outcome = recognizer.transcribe(&samples);
            Ok((recognizer, outcome))
        })
        .await;

        let (recognizer, outcome) = transcribed?;
        self.recognizer = Some(recognizer);
        let text = outcome.map_err(PortError::Engine)?;

        Transcript::parse(text)
            .map(TranscriptionEvent::Final)
            .map_err(|_| PortError::Engine("the model produced no words".to_owned()))
    }

    async fn unload(&mut self) -> Result<(), PortError> {
        self.recognizer = None;
        self.buffered.clear();
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.recognizer.is_some()
    }
}

/// Holds the three sessions and the state one utterance needs.
struct StreamingRecognizer {
    model: GenaiSpeechModel,
    frontend: MelFrontend,
    detokenizer: Detokenizer,
    encoder: Session,
    decoder: Session,
    joiner: Session,
    channel_cache: Vec<f32>,
    time_cache: Vec<f32>,
    channel_length: Vec<i64>,
    pre_encode: Vec<f32>,
    hidden: Vec<f32>,
    cell: Vec<f32>,
    last_token: i64,
}

impl StreamingRecognizer {
    /// Opens the checkpoint in one directory.
    ///
    /// # Errors
    ///
    /// Returns the reason the directory does not describe a usable checkpoint, naming the file or
    /// tensor that is missing, so the interface can show it instead of failing silently.
    fn load(directory: &Path, threads: usize) -> Result<Self, String> {
        let manifest_path = directory.join(CONFIG_FILE);
        let manifest = std::fs::read_to_string(&manifest_path)
            .map_err(|error| format!("{} is not readable: {error}", manifest_path.display()))?;
        let model = GenaiSpeechModel::from_json(&manifest).map_err(|error| {
            format!(
                "{} does not describe a usable model: {error}",
                manifest_path.display()
            )
        })?;

        let tokenizer_path = directory.join("tokenizer.json");
        let tokenizer = std::fs::read_to_string(&tokenizer_path)
            .map_err(|error| format!("{} is not readable: {error}", tokenizer_path.display()))?;
        let detokenizer = Detokenizer::from_tokenizer_json(&tokenizer).map_err(|error| {
            format!(
                "{} carries no usable vocabulary: {error}",
                tokenizer_path.display()
            )
        })?;

        let encoder = open_session(directory, &model.encoder.filename, threads)?;
        let decoder = open_session(directory, &model.decoder.filename, threads)?;
        let joiner = open_session(directory, &model.joiner.filename, threads)?;

        let mels = model.num_mels as usize;
        let channel_cache = zeros(&model.channel_cache_shape());
        let time_cache = zeros(&model.time_cache_shape());
        let state = zeros(&model.decoder_state_shape());

        Ok(Self {
            frontend: MelFrontend::new(MelParameters::from_manifest(&model)),
            pre_encode: vec![0.0; model.pre_encode_cache_size as usize * mels],
            channel_cache,
            time_cache,
            channel_length: vec![0],
            hidden: state.clone(),
            cell: state,
            last_token: i64::from(model.blank_id),
            model,
            detokenizer,
            encoder,
            decoder,
            joiner,
        })
    }

    /// Transcribes one closed segment.
    ///
    /// # Errors
    ///
    /// Returns the reason a graph could not run or a declared tensor is missing.
    fn transcribe(&mut self, samples: &[f32]) -> Result<String, String> {
        self.restart();

        let mels = self.model.num_mels as usize;
        let chunk_frames = self.model.frames_per_chunk();
        let feed = self.model.features_per_chunk();
        let total = self.frontend.frame_count(samples.len());

        let mut tokens: Vec<u32> = Vec::new();
        let mut start = 0;
        while start < total {
            let take = chunk_frames.min(total - start);
            let mut features = Vec::with_capacity(feed * mels);
            features.extend_from_slice(&self.pre_encode);
            features.extend_from_slice(&self.frontend.frames(samples, start, take));
            features.resize(feed * mels, 0.0);

            let kept = self.pre_encode.len();
            self.pre_encode = features[features.len() - kept..].to_vec();
            self.advance(&features, feed, &mut tokens)?;
            start += take;
        }

        Ok(self.detokenizer.decode(&tokens))
    }

    /// Returns the state to the beginning of an utterance.
    fn restart(&mut self) {
        self.channel_cache.fill(0.0);
        self.time_cache.fill(0.0);
        self.channel_length.fill(0);
        self.pre_encode.fill(0.0);
        self.hidden.fill(0.0);
        self.cell.fill(0.0);
        self.last_token = i64::from(self.model.blank_id);
    }

    /// Feeds one chunk to the encoder and decodes the frames it returns.
    fn advance(
        &mut self,
        features: &[f32],
        feed: usize,
        tokens: &mut Vec<u32>,
    ) -> Result<(), String> {
        let mels = self.model.num_mels as usize;
        let signal = tensor(
            (vec![1_i64, feed as i64, mels as i64], features.to_vec()),
            "audio_signal",
        )?;
        let signal_length = tensor((vec![1_i64], vec![feed as i64]), "length")?;
        let channel_state = tensor(
            (self.model.channel_cache_shape(), self.channel_cache.clone()),
            "cache_last_channel",
        )?;
        let time_state = tensor(
            (self.model.time_cache_shape(), self.time_cache.clone()),
            "cache_last_time",
        )?;
        let channel_length = tensor(
            (vec![1_i64], self.channel_length.clone()),
            "cache_last_channel_len",
        )?;
        let language = tensor((vec![1_i64], vec![0_i64]), "lang_id")?;

        let encoded = self
            .encoder
            .run(ort::inputs![
                named(&self.model, true, "audio_features")? => signal,
                named(&self.model, true, "input_lengths")? => signal_length,
                named(&self.model, true, "cache_last_channel")? => channel_state,
                named(&self.model, true, "cache_last_time")? => time_state,
                named(&self.model, true, "cache_last_channel_len")? => channel_length,
                named(&self.model, true, "lang_id")? => language,
            ])
            .map_err(|error| format!("the encoder could not run: {error}"))?;

        let frames_name = output(&self.model, "encoder_outputs")?.to_owned();
        let (shape, frames) = encoded[frames_name.as_str()]
            .try_extract_tensor::<f32>()
            .map_err(|error| format!("the encoder returned no frames: {error}"))?;
        let steps = shape[1] as usize;
        let hidden = self.model.encoder.hidden_size.unwrap_or_default() as usize;
        let encoded_frames = frames.to_vec();

        let next_channel = output(&self.model, "cache_last_channel_next")?.to_owned();
        let next_time = output(&self.model, "cache_last_time_next")?.to_owned();
        let next_length = output(&self.model, "cache_last_channel_len_next")?.to_owned();
        self.channel_cache = encoded[next_channel.as_str()]
            .try_extract_tensor::<f32>()
            .map_err(|error| format!("the encoder returned no channel cache: {error}"))?
            .1
            .to_vec();
        self.time_cache = encoded[next_time.as_str()]
            .try_extract_tensor::<f32>()
            .map_err(|error| format!("the encoder returned no time cache: {error}"))?
            .1
            .to_vec();
        self.channel_length = encoded[next_length.as_str()]
            .try_extract_tensor::<i64>()
            .map_err(|error| format!("the encoder returned no cache length: {error}"))?
            .1
            .to_vec();

        // The outputs borrow the session, and the decode loop needs the whole recogniser again.
        drop(encoded);

        for step in 0..steps {
            let from = step * hidden;
            self.decode_step(&encoded_frames[from..from + hidden], tokens)?;
        }
        Ok(())
    }

    /// Emits the symbols one encoded frame is worth, stopping at the blank.
    fn decode_step(&mut self, frame: &[f32], tokens: &mut Vec<u32>) -> Result<(), String> {
        let width = self.model.decoder.hidden_size.unwrap_or_default() as usize;
        let targets_name = input(&self.model, false, "targets")?.to_owned();
        let hidden_name = input(&self.model, false, "lstm_hidden_state")?.to_owned();
        let cell_name = input(&self.model, false, "lstm_cell_state")?.to_owned();
        let prediction_name = output_of(&self.model, false, "outputs")?.to_owned();
        let hidden_out_name = output_of(&self.model, false, "lstm_hidden_state")?.to_owned();
        let cell_out_name = output_of(&self.model, false, "lstm_cell_state")?.to_owned();
        let frame_name = joiner_input(&self.model, "encoder_outputs")?.to_owned();
        let prediction_in_name = joiner_input(&self.model, "decoder_outputs")?.to_owned();
        let scores_name = joiner_output(&self.model, "logits")?.to_owned();

        let mut emitted = 0_u32;
        loop {
            let targets = tensor((vec![1_i64, 1_i64], vec![self.last_token]), "targets")?;
            let hidden_in = tensor(
                (self.model.decoder_state_shape(), self.hidden.clone()),
                "h_in",
            )?;
            let cell_in = tensor(
                (self.model.decoder_state_shape(), self.cell.clone()),
                "c_in",
            )?;

            let prediction = self
                .decoder
                .run(ort::inputs![
                    targets_name.as_str() => targets,
                    hidden_name.as_str() => hidden_in,
                    cell_name.as_str() => cell_in,
                ])
                .map_err(|error| format!("the prediction network could not run: {error}"))?;

            let prediction_values = prediction[prediction_name.as_str()]
                .try_extract_tensor::<f32>()
                .map_err(|error| format!("the prediction network returned nothing: {error}"))?
                .1
                .to_vec();
            let hidden = prediction[hidden_out_name.as_str()]
                .try_extract_tensor::<f32>()
                .map_err(|error| format!("the prediction network returned no state: {error}"))?
                .1
                .to_vec();
            let cell = prediction[cell_out_name.as_str()]
                .try_extract_tensor::<f32>()
                .map_err(|error| format!("the prediction network returned no cell: {error}"))?
                .1
                .to_vec();

            // The decoder lays its output out as steps, hidden, batch; the joiner declares batch,
            // steps, hidden, so the same values travel under the shape it asks for.
            let modelled = tensor(
                (vec![1_i64, 1_i64, width as i64], prediction_values),
                "decoder_output",
            )?;
            let encoded = tensor(
                (vec![1_i64, 1_i64, frame.len() as i64], frame.to_vec()),
                "encoder_output",
            )?;

            let joint = self
                .joiner
                .run(ort::inputs![
                    frame_name.as_str() => encoded,
                    prediction_in_name.as_str() => modelled,
                ])
                .map_err(|error| format!("the joint network could not run: {error}"))?;
            let scores = joint[scores_name.as_str()]
                .try_extract_tensor::<f32>()
                .map_err(|error| format!("the joint network returned no scores: {error}"))?
                .1;

            let Some(best) = best_index(scores) else {
                return Err("the joint network returned no scores".to_owned());
            };
            if best == self.model.blank_id
                || emitted >= self.model.max_symbols_per_step
                || tokens.len() > MAX_TOKENS
            {
                return Ok(());
            }

            tokens.push(best);
            self.last_token = i64::from(best);
            self.hidden = hidden.clone();
            self.cell = cell.clone();
            emitted += 1;
        }
    }
}

/// Returns the tensor name the manifest declares for one encoder input.
fn named<'a>(model: &'a GenaiSpeechModel, encoder: bool, logical: &str) -> Result<&'a str, String> {
    input(model, encoder, logical)
}

/// Returns the tensor name the manifest declares for one graph input.
fn input<'a>(model: &'a GenaiSpeechModel, encoder: bool, logical: &str) -> Result<&'a str, String> {
    let graph = if encoder {
        &model.encoder
    } else {
        &model.decoder
    };
    graph
        .input(logical)
        .ok_or_else(|| missing(if encoder { "encoder" } else { "decoder" }, logical))
}

/// Returns the tensor name the manifest declares for one joiner input.
fn joiner_input<'a>(model: &'a GenaiSpeechModel, logical: &str) -> Result<&'a str, String> {
    model
        .joiner
        .input(logical)
        .ok_or_else(|| missing("joiner", logical))
}

/// Returns the tensor name the manifest declares for one joiner output.
fn joiner_output<'a>(model: &'a GenaiSpeechModel, logical: &str) -> Result<&'a str, String> {
    model
        .joiner
        .output(logical)
        .ok_or_else(|| missing("joiner", logical))
}

/// Returns the tensor name the manifest declares for one encoder output.
fn output<'a>(model: &'a GenaiSpeechModel, logical: &str) -> Result<&'a str, String> {
    output_of(model, true, logical)
}

/// Returns the tensor name the manifest declares for one graph output.
fn output_of<'a>(
    model: &'a GenaiSpeechModel,
    encoder: bool,
    logical: &str,
) -> Result<&'a str, String> {
    let graph = if encoder {
        &model.encoder
    } else {
        &model.decoder
    };
    graph
        .output(logical)
        .ok_or_else(|| missing(if encoder { "encoder" } else { "decoder" }, logical))
}

/// Reports a tensor the manifest promised but did not name.
fn missing(graph: &str, logical: &str) -> String {
    format!("the manifest does not name the {graph} tensor `{logical}`")
}

/// Builds an input tensor, reporting which one cannot be built.
fn tensor<T>(input: (Vec<i64>, Vec<T>), name: &str) -> Result<Tensor<T>, String>
where
    T: PrimitiveTensorElementType + Clone + std::fmt::Debug + 'static,
{
    Tensor::from_array(input)
        .map_err(|error| format!("the tensor `{name}` cannot be built: {error}"))
}

/// Returns a zeroed buffer whose length is the product of a declared shape.
fn zeros(shape: &[i64]) -> Vec<f32> {
    let length = shape.iter().map(|dimension| *dimension as usize).product();
    vec![0.0; length]
}

/// Returns the index of the highest score.
fn best_index(scores: &[f32]) -> Option<u32> {
    scores
        .iter()
        .enumerate()
        .max_by(|left, right| left.1.total_cmp(right.1))
        .map(|(index, _)| index as u32)
}

/// Opens one graph with the machine's thread budget.
///
/// The runtime allows a single environment per process, and it is created once here: building it per
/// graph made the second session fail with `only one environment is allowed per process`.
fn open_session(directory: &Path, filename: &str, threads: usize) -> Result<Session, String> {
    let path = directory.join(filename);
    let environment = shared_environment()?;
    Session::builder(environment)
        .map_err(|error| format!("{} is not loadable: {error}", path.display()))?
        .with_intra_threads(threads.max(1))
        .map_err(|error| format!("the thread budget is refused: {error}"))?
        .commit_from_file(&path)
        .map_err(|error| format!("{} is not a usable graph: {error}", path.display()))
}

/// Holds the one runtime environment a process is allowed to have.
static ENVIRONMENT: std::sync::OnceLock<Result<ort::environment::Environment, String>> =
    std::sync::OnceLock::new();

/// Returns the shared runtime environment, creating it on first use.
fn shared_environment() -> Result<&'static ort::environment::Environment, String> {
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_name("sonus")
                .build()
                .map_err(|error| format!("the onnx runtime is not usable: {error}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Runs blocking, CPU-bound work off the runtime threads and reports a panic as an engine error.
async fn blocking<T, F>(work: F) -> Result<T, PortError>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(message)) => Err(PortError::Engine(message)),
        Err(error) => Err(PortError::Engine(format!(
            "the inference task did not finish: {error}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_score_wins_and_an_empty_row_has_no_winner() {
        assert_eq!(best_index(&[0.1, 0.9, 0.3]), Some(1));
        assert_eq!(best_index(&[]), None);
    }

    #[test]
    fn a_declared_shape_becomes_the_buffer_the_graph_expects() {
        assert_eq!(zeros(&[1, 24, 56, 1024]).len(), 1_376_256);
        assert_eq!(zeros(&[2, 1, 640]).len(), 1_280);
    }

    #[test]
    fn a_manifest_that_omits_a_tensor_is_reported_with_its_name() {
        let model = GenaiSpeechModel::from_json(
            r#"{"model": {"type": "nemotron_speech", "vocab_size": 11, "num_mels": 128, "fft_size": 512,
                 "hop_length": 160, "win_length": 400, "preemph": 0.97, "log_eps": 0.0000001,
                 "chunk_samples": 8960, "sample_rate": 16000,
                 "blank_id": 10, "max_symbols_per_step": 4, "left_context": 56, "conv_context": 8,
                 "pre_encode_cache_size": 9, "encoder": {"filename": "e.onnx", "inputs": {"audio_features": "x"}},
                 "decoder": {"filename": "d.onnx", "hidden_size": 4, "num_hidden_layers": 1, "inputs": {"targets": "t"}},
                 "joiner": {"filename": "j.onnx", "inputs": {"logits": "l"}}}}"#,
        )
        .expect("the minimal manifest parses");

        let outcome = input(&model, true, "cache_last_time");

        assert!(outcome.is_err());
        assert!(outcome.unwrap_err().contains("cache_last_time"));
    }

    #[tokio::test]
    async fn a_directory_without_a_manifest_is_reported_instead_of_loaded() {
        let root = std::env::temp_dir().join("sonus-genai-missing");
        let mut engine = GenaiSpeechEngine::new(root, None);
        let repo = RepoId::parse("owner/model").expect("valid id");

        let outcome = engine.load(&repo).await;

        assert!(!engine.is_loaded());
        assert!(
            outcome
                .err()
                .is_some_and(|error| error.to_string().contains(CONFIG_FILE)),
            "the message must name the missing manifest"
        );
    }

    #[tokio::test]
    async fn audio_is_buffered_until_the_segment_closes() {
        let mut engine = GenaiSpeechEngine::new(PathBuf::from("models"), None);
        let frame = AudioFrame::new(vec![0.1, 0.2, 0.3]);

        let outcome = engine.push_audio(frame).await;

        assert!(matches!(outcome, Ok(None)));
        assert_eq!(engine.buffered_samples(), 3);
    }

    #[tokio::test]
    async fn finishing_without_a_model_reports_the_gap_instead_of_inventing_text() {
        let mut engine = GenaiSpeechEngine::new(PathBuf::from("models"), None);

        let outcome = engine.finish().await;

        assert!(outcome.is_err());
        assert!(!engine.is_loaded());
    }
}
