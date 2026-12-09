//! Tauri IPC surface for the model manager.
//!
//! Commands are thin: they validate the input, call one port, and translate the failure into a
//! string the interface can show. Every decision worth testing lives in a pure function below.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter as _, State};

use crate::dictation_runtime::DictationHandle;
use crate::domain::model::{AsrArchitecture, ByteCount, ModelFile, QuantizationVariant, RepoId};
use crate::domain::ports::{DownloadRequest, ModelHub, ProgressReporter};
use crate::infrastructure::hf_client::HuggingFaceClient;

/// One file offered by a repository.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryFile {
    /// Path inside the repository.
    pub name: String,
    /// Size in bytes, as the catalogue reports it.
    pub size_bytes: u64,
    /// Whether a download needs it.
    pub needed: bool,
}

/// What the interface shows after inspecting a repository.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryInspection {
    /// The repository id, echoed back.
    pub repo_id: String,
    /// `streaming` or `batch`.
    pub architecture: String,
    /// The weight variant the repository appears to offer.
    pub quantization: String,
    /// Every file the catalogue listed.
    pub files: Vec<RepositoryFile>,
    /// Total size of the files a download would fetch.
    pub download_bytes: u64,
    /// Whether the bundled engine can load this repository.
    pub supported: bool,
    /// Why it cannot, when it cannot.
    pub problem: Option<String>,
}

/// A model that is present on disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModel {
    /// Repository the directory represents.
    pub repo_id: String,
    /// Size of the directory in megabytes.
    pub size_mb: u64,
    /// Whether it contains an ONNX graph.
    pub has_onnx: bool,
}

/// State shared by the model commands.
pub struct ModelCommands {
    hub: HuggingFaceClient,
    models_root: PathBuf,
}

impl ModelCommands {
    /// Builds the command state for a models directory.
    ///
    /// # Errors
    ///
    /// Returns a message when the HTTP client cannot be built.
    pub fn new(models_root: PathBuf) -> Result<Self, String> {
        let hub = HuggingFaceClient::new().map_err(|error| error.to_string())?;
        Ok(Self { hub, models_root })
    }

    /// Returns the models directory in use.
    #[must_use]
    pub fn models_root(&self) -> &Path {
        &self.models_root
    }
}

/// Files that document the repository instead of feeding an engine.
#[must_use]
pub fn is_repository_metadata(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    lowered.starts_with('.')
        || lowered.ends_with(".md")
        || lowered.ends_with(".png")
        || lowered.ends_with(".jpg")
        || lowered == "license"
}

/// Answers whether a file carries external tensor data.
///
/// Checkpoints spell it both ways: `.onnx.data` in the Parakeet exports and `_onnx_data` in some
/// Cohere exports, and both are the tensors without which a 7 MB graph is useless.
fn is_external_data(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    lowered.ends_with(".onnx.data") || lowered.ends_with(".onnx_data")
}

/// Returns the graph a `.onnx.data` file belongs to.
///
/// Multi-graph checkpoints keep a small `.onnx` graph and put the tensors in `<graph>.onnx.data`;
/// dropping the data file leaves a model that downloads in a second and cannot run.
fn graph_of_external_data(name: &str) -> Option<&str> {
    if !is_external_data(name) {
        return None;
    }
    // Both suffixes are the same length, so the graph keeps its `.onnx` extension.
    name.get(..name.len() - ".data".len())
}

/// ONNX graphs below this size are preprocessors, not weights.
///
/// A mel-filter or normalisation graph is a few hundred kilobytes; an encoder is tens of megabytes
/// at the smallest. The threshold separates the two without hard-coding a repository's file names.
const PREPROCESSOR_LIMIT_BYTES: u64 = 1024 * 1024;

/// Answers whether a graph file belongs to the variant a machine will run.
fn graph_matches_variant(name: &str, preferred: QuantizationVariant, has_variants: bool) -> bool {
    match QuantizationVariant::from_label(name) {
        Some(variant) => variant == preferred,
        None => !has_variants,
    }
}

/// Keeps the files a download must fetch for one weight variant.
///
/// The rule has three parts, and each exists because a real repository broke the simpler version:
/// support files always come along; ONNX weights follow the chosen variant; and a `.onnx.data` file
/// is kept exactly when its own graph is kept. The last part matters most: the first rule dropped
/// every `.data` file, which turned a 690 MB encoder into a 2.6 MB stub that loaded nothing.
#[must_use]
pub fn files_to_download(files: &[ModelFile], preferred: QuantizationVariant) -> Vec<ModelFile> {
    if repository_layout(files) == Some(RepositoryLayout::GenaiSpeech) {
        // Every graph belongs to the model: the encoder is useless without the joiner, and each
        // graph is useless without the tensors stored beside it.
        return files
            .iter()
            .filter(|file| !is_repository_metadata(file.name()))
            .cloned()
            .collect();
    }

    let has_variants = files
        .iter()
        .any(|file| QuantizationVariant::from_label(file.name()).is_some());

    let kept_graphs: std::collections::HashSet<&str> = files
        .iter()
        .map(ModelFile::name)
        .filter(|name| !is_external_data(name))
        .filter(|name| !is_repository_metadata(name))
        .filter(|name| {
            if !name.to_ascii_lowercase().contains(".onnx") {
                return true;
            }
            graph_matches_variant(name, preferred, has_variants)
                || files_to_keep_preprocessor(files, name)
        })
        .collect();

    files
        .iter()
        .filter(|file| !is_repository_metadata(file.name()))
        .filter(|file| {
            let name = file.name();
            if let Some(graph) = graph_of_external_data(name) {
                return kept_graphs.contains(graph);
            }
            kept_graphs.contains(name)
        })
        .cloned()
        .collect()
}

/// Keeps a small unlabelled graph even when the repository ships quantized weights.
///
/// `nemo128.onnx` and `silero_vad.onnx` are preprocessors measured in hundreds of kilobytes; they are
/// never the weights being chosen between.
fn files_to_keep_preprocessor(files: &[ModelFile], name: &str) -> bool {
    files
        .iter()
        .any(|file| file.name() == name && file.size_bytes().get() < PREPROCESSOR_LIMIT_BYTES)
}

/// The two checkpoint layouts the bundled engines can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryLayout {
    /// One graph that already contains the whole model, plus a tokenizer.
    SingleGraph,
    /// Separate encoder, decoder and joiner graphs, described by their own manifest.
    GenaiSpeech,
}

/// Reads the layout a catalogue describes, if the app can run it.
///
/// A manifest is the strongest statement a repository can make, so it wins; a merged `model*.onnx`
/// is the older single-graph shape. Anything else is reported rather than downloaded and guessed at.
#[must_use]
pub fn repository_layout(files: &[ModelFile]) -> Option<RepositoryLayout> {
    let has = |name: &str| files.iter().any(|file| file.name() == name);
    let has_merged_graph = files.iter().any(|file| {
        let name = file.name().to_ascii_lowercase();
        name.starts_with("model") && name.ends_with(".onnx")
    });

    if has(crate::domain::genai_speech::CONFIG_FILE) && has("tokenizer.json") {
        return Some(RepositoryLayout::GenaiSpeech);
    }
    if has("tokenizer.json") && has_merged_graph {
        return Some(RepositoryLayout::SingleGraph);
    }
    None
}

/// Checks whether a bundled engine can load a repository at all.
///
/// The message is shown before the download starts, so a user learns what a repository is before it
/// costs three quarters of a gigabyte rather than after.
#[must_use]
pub fn engine_layout_problem(files: &[ModelFile]) -> Option<String> {
    if repository_layout(files).is_some() {
        return None;
    }

    let has_tokenizer = files.iter().any(|file| file.name() == "tokenizer.json");
    let has_manifest = files
        .iter()
        .any(|file| file.name() == crate::domain::genai_speech::CONFIG_FILE);
    let has_merged_graph = files.iter().any(|file| {
        let name = file.name().to_ascii_lowercase();
        name.starts_with("model") && name.ends_with(".onnx")
    });

    match (has_manifest, has_tokenizer, has_merged_graph) {
        (true, false, _) => Some(
            "the repository states a multi-graph contract but ships no tokenizer.json".to_owned(),
        ),
        (_, false, _) => Some("the repository has no tokenizer.json".to_owned()),
        (_, true, true) => None,
        (_, true, false) => Some(
            "the repository has no graph the app can run: it needs a single model*.onnx or a genai_config.json manifest with its encoder, decoder and joiner"
                .to_owned(),
        ),
    }
}

/// Guesses the weight variant from the file names the repository offers.
///
/// The smallest variant wins when the repository ships several, because that is the one a machine
/// below the memory floors can run.
#[must_use]
pub fn infer_quantization_from(files: &[ModelFile], repo: &RepoId) -> QuantizationVariant {
    // A repository that names its variant (`…-onnx-int4`) states it better than the file names do:
    // multi-graph checkpoints call their files `encoder.onnx` regardless of the quantization.
    if let Some(declared) = QuantizationVariant::from_label(repo.name()) {
        return declared;
    }

    let mut found: Vec<QuantizationVariant> = files
        .iter()
        .filter_map(|file| QuantizationVariant::from_label(file.name()))
        .collect();

    found.sort_by_key(|variant| match variant {
        QuantizationVariant::Int4 => 0,
        QuantizationVariant::Int8 => 1,
        QuantizationVariant::Fp16 => 2,
        QuantizationVariant::Fp32 => 3,
    });
    found.first().copied().unwrap_or(QuantizationVariant::Fp32)
}

/// Reads a repository id back from a directory under the models root.
///
/// Every segment after the root becomes part of the id, so `models/<owner>/<name>/<sub>` maps back to
/// `owner/name/sub` and a directory cannot claim an identity the id would reject.
#[must_use]
pub fn repo_id_from_directory(models_root: &Path, directory: &Path) -> Option<RepoId> {
    let relative = directory.strip_prefix(models_root).ok()?;
    let segments: Vec<&str> = relative
        .components()
        .map(|component| component.as_os_str().to_str())
        .collect::<Option<Vec<_>>>()?;
    RepoId::parse(&segments.join("/")).ok()
}

/// Lists the models present under a directory.
///
/// A directory is a model when it holds files; one that holds only directories is a parent on the
/// way to one, which is how a repository publishes several models side by side.
#[must_use]
pub fn installed_models_under(models_root: &Path) -> Vec<InstalledModel> {
    let mut installed = Vec::new();
    collect_models(models_root, models_root, 0, &mut installed);
    installed.sort_by(|left, right| left.repo_id.cmp(&right.repo_id));
    installed
}

/// Walks the models directory looking for directories that hold files.
fn collect_models(
    models_root: &Path,
    directory: &Path,
    depth: usize,
    found: &mut Vec<InstalledModel>,
) {
    const MAX_DEPTH: usize = 4;
    if depth > MAX_DEPTH {
        return;
    }

    let (bytes, files, has_onnx) = summarise_directory(directory);
    if files > 0 {
        if let Some(repo) = repo_id_from_directory(models_root, directory) {
            installed(found, repo, bytes, has_onnx);
        }
        return;
    }

    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_models(models_root, &path, depth + 1, found);
        }
    }
}

/// Adds one model to the list.
fn installed(found: &mut Vec<InstalledModel>, repo: RepoId, bytes: u64, has_onnx: bool) {
    found.push(InstalledModel {
        repo_id: repo.as_str().to_owned(),
        size_mb: (bytes / (1024 * 1024)).max(u64::from(bytes > 0)),
        has_onnx,
    });
}

/// Counts the files of a directory, their bytes and whether any is an ONNX graph.
fn summarise_directory(directory: &Path) -> (u64, u32, bool) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return (0, 0, false);
    };

    let mut bytes = 0_u64;
    let mut files = 0_u32;
    let mut has_onnx = false;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
            files += 1;
            has_onnx = has_onnx
                || entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".onnx"));
        }
    }
    (bytes, files, has_onnx)
}

/// Chooses how a dictation turn opens and closes.
///
/// Push-to-talk is bounded by the key; active listening opens and closes on the voice detector with a
/// silence margin, so a pause inside one idea does not split it.
///
/// # Errors
///
/// Returns the reason the mode cannot be set.
#[tauri::command]
pub fn set_listening_mode(
    mode: crate::domain::dictation::ListeningMode,
    handle: tauri::State<'_, crate::dictation_runtime::DictationHandle>,
) -> Result<(), String> {
    handle.set_mode(mode);
    Ok(())
}

/// Reports download progress as it happens.
struct EventProgress {
    app: AppHandle,
    repo: String,
}

impl ProgressReporter for EventProgress {
    fn report(&self, file: &str, bytes_done: ByteCount, bytes_total: ByteCount) {
        let payload = serde_json::json!({
            "repoId": self.repo,
            "file": file,
            "bytesDone": bytes_done.get(),
            "bytesTotal": bytes_total.get(),
        });
        if let Err(error) = self.app.emit("models://download-progress", payload) {
            tracing::warn!(%error, "no window received the download progress");
        }
    }
}

/// Turns a command argument into a validated repository id.
fn parse_repository(repo: &str) -> Result<RepoId, String> {
    RepoId::parse(repo).map_err(|error| error.to_string())
}

/// Lists the files of a Hugging Face repository and what a download would cost.
///
/// # Errors
///
/// Returns a message when the repository is unknown, private or the catalogue is unreachable.
#[tauri::command]
pub async fn inspect_repository(
    repo: String,
    state: State<'_, ModelCommands>,
) -> Result<RepositoryInspection, String> {
    let repo = parse_repository(&repo)?;
    let files = state
        .hub
        .list_files(&repo)
        .await
        .map_err(|error| error.to_string())?;

    let quantization = infer_quantization_from(&files, &repo);
    let needed = files_to_download(&files, quantization);
    let download_bytes = needed
        .iter()
        .fold(ByteCount::ZERO, |total, file| total.plus(file.size_bytes()));

    Ok(RepositoryInspection {
        repo_id: repo.as_str().to_owned(),
        architecture: if AsrArchitecture::infer_from_repo(&repo).is_streaming() {
            "streaming".to_owned()
        } else {
            "batch".to_owned()
        },
        quantization: quantization.as_str().to_owned(),
        files: files
            .iter()
            .map(|file| RepositoryFile {
                name: file.name().to_owned(),
                size_bytes: file.size_bytes().get(),
                needed: needed.iter().any(|kept| kept.name() == file.name()),
            })
            .collect(),
        download_bytes: download_bytes.get(),
        supported: engine_layout_problem(&files).is_none(),
        problem: engine_layout_problem(&files),
    })
}

/// Downloads a repository into the models directory and returns the bytes fetched.
///
/// # Errors
///
/// Returns a message when the catalogue is unreachable, a transfer fails or a file cannot be moved
/// into place. A partial file never becomes visible under its final name.
#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    repo: String,
    state: State<'_, ModelCommands>,
) -> Result<u64, String> {
    let repo = parse_repository(&repo)?;
    let files = state
        .hub
        .list_files(&repo)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(problem) = engine_layout_problem(&files) {
        return Err(problem);
    }
    let needed = files_to_download(&files, infer_quantization_from(&files, &repo));
    if needed.is_empty() {
        return Err("the repository offers no files to download".to_owned());
    }

    let total = needed
        .iter()
        .fold(ByteCount::ZERO, |sum, file| sum.plus(file.size_bytes()));
    let destination = crate::domain::ports::model_directory_for(state.models_root(), &repo);

    let request = DownloadRequest {
        repo: repo.clone(),
        files: needed,
        destination,
    };
    let progress = EventProgress {
        app,
        repo: repo.as_str().to_owned(),
    };

    state
        .hub
        .download(&request, &progress)
        .await
        .map_err(|error| error.to_string())?;

    Ok(total.get())
}

/// Lists the models already on disk.
///
/// # Errors
///
/// Never fails: a missing models directory lists as empty.
#[tauri::command]
pub fn installed_models(state: State<'_, ModelCommands>) -> Vec<InstalledModel> {
    installed_models_under(state.models_root())
}

/// Asks the dictation thread to load a model that is already on disk.
///
/// # Errors
///
/// Returns a message when the repository is malformed or its directory does not exist.
#[tauri::command]
pub fn activate_model(
    repo: String,
    state: State<'_, ModelCommands>,
    dictation: State<'_, DictationHandle>,
) -> Result<(), String> {
    let repo = parse_repository(&repo)?;
    let expects = crate::domain::ports::model_directory_for(state.models_root(), &repo);
    if !expects.is_dir() {
        return Err(format!("{repo} is not installed in {}", expects.display()));
    }

    dictation.load(repo);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_id(raw: &str) -> RepoId {
        RepoId::parse(raw).expect("valid repository id")
    }

    fn file(name: &str, size: u64) -> ModelFile {
        ModelFile::new(name.to_owned(), ByteCount::new(size))
    }

    #[test]
    fn documentation_is_not_downloaded() {
        assert!(is_repository_metadata("README.md"));
        assert!(is_repository_metadata(".gitattributes"));
        assert!(is_repository_metadata("LICENSE"));
        assert!(is_repository_metadata("preview.png"));
        assert!(!is_repository_metadata("encoder-model.int8.onnx"));
        assert!(!is_repository_metadata("vocab.txt"));
    }

    #[test]
    fn a_download_keeps_weights_vocabulary_and_configuration() {
        let catalogue = [
            file(".gitattributes", 10),
            file("README.md", 2_000),
            file("encoder-model.int8.onnx", 652_184_014),
            file("vocab.txt", 9_384),
            file("tokenizer.json", 20_000),
        ];

        let needed = files_to_download(&catalogue, QuantizationVariant::Int8);

        assert_eq!(
            needed.iter().map(ModelFile::name).collect::<Vec<_>>(),
            ["encoder-model.int8.onnx", "vocab.txt", "tokenizer.json"]
        );
    }

    #[test]
    fn only_the_chosen_variant_is_fetched_when_the_repository_ships_several() {
        // Shape of istupakov/parakeet-tdt-0.6b-v2-onnx, measured on 2026-12-09.
        let catalogue = [
            file("decoder_joint-model.int8.onnx", 8_998_286),
            file("decoder_joint-model.onnx", 35_792_059),
            file("encoder-model.int8.onnx", 652_184_014),
            file("encoder-model.onnx", 41_770_866),
            file("encoder-model.onnx.data", 2_435_420_160),
            file("nemo128.onnx", 139_764),
            file("vocab.txt", 9_384),
            file("config.json", 97),
        ];

        let int8 = files_to_download(&catalogue, QuantizationVariant::Int8);
        let names: Vec<&str> = int8.iter().map(ModelFile::name).collect();

        assert!(names.contains(&"encoder-model.int8.onnx"));
        assert!(names.contains(&"decoder_joint-model.int8.onnx"));
        assert!(
            names.contains(&"nemo128.onnx"),
            "the preprocessor is required"
        );
        assert!(names.contains(&"vocab.txt"));
        assert!(!names.contains(&"encoder-model.onnx"));
        assert!(!names.contains(&"encoder-model.onnx.data"));
        assert!(
            int8.iter()
                .fold(0_u64, |sum, file| sum + file.size_bytes().get())
                < 700_000_000,
            "int8 must stay far below the full-precision payload"
        );
    }

    #[test]
    fn external_tensor_data_is_kept_with_its_own_graph() {
        // Shape of onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4: a small graph plus the
        // tensors beside it. The first rule dropped the data and shipped a 2.6 MB stub.
        let catalogue = [
            file("encoder.onnx", 2_677_548),
            file("encoder.onnx.data", 690_089_984),
            file("decoder.onnx", 4_696),
            file("decoder.onnx.data", 59_785_216),
            file("tokenizer.json", 642_525),
        ];

        let needed = files_to_download(&catalogue, QuantizationVariant::Int4);
        let names: Vec<&str> = needed.iter().map(ModelFile::name).collect();

        assert!(names.contains(&"encoder.onnx"));
        assert!(names.contains(&"encoder.onnx.data"));
        assert!(names.contains(&"decoder.onnx.data"));
        assert!(
            needed
                .iter()
                .fold(0_u64, |sum, file| sum + file.size_bytes().get())
                > 750_000_000,
            "the tensors must be part of the download"
        );
    }

    #[test]
    fn tensors_named_with_an_underscore_travel_with_their_graph() {
        let catalogue = [
            file("alignment_head.onnx", 73_032),
            file("alignment_head.onnx_data", 84_966_868),
            file("tokenizer.json", 1_816_684),
        ];

        let needed = files_to_download(&catalogue, QuantizationVariant::Fp32);
        let names: Vec<&str> = needed.iter().map(ModelFile::name).collect();

        assert!(names.contains(&"alignment_head.onnx_data"));
    }

    #[test]
    fn the_repository_name_decides_the_variant_when_files_do_not_say() {
        let catalogue = [
            file("encoder.onnx", 2_677_548),
            file("tokenizer.json", 642_525),
        ];
        let repo = repo_id("onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4");

        assert_eq!(
            infer_quantization_from(&catalogue, &repo),
            QuantizationVariant::Int4
        );
    }

    /// The catalogue of `onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4`, verbatim.
    fn nemotron_catalogue() -> Vec<ModelFile> {
        vec![
            file("audio_processor_config.json", 413),
            file("decoder.onnx", 4_696),
            file("decoder.onnx.data", 59_785_216),
            file("encoder.onnx", 2_677_548),
            file("encoder.onnx.data", 690_089_984),
            file("genai_config.json", 1_892),
            file("joint.onnx", 2_136),
            file("joint.onnx.data", 37_830_656),
            file("model_config.json", 365),
            file("silero_vad.onnx", 2_243_022),
            file("tokenizer.json", 642_525),
            file("tokenizer_config.json", 183),
            file("vocab.txt", 64_024),
        ]
    }

    #[test]
    fn a_multi_graph_repository_with_a_manifest_is_loadable() {
        let catalogue = nemotron_catalogue();

        assert_eq!(
            repository_layout(&catalogue),
            Some(RepositoryLayout::GenaiSpeech)
        );
        assert!(engine_layout_problem(&catalogue).is_none());
    }

    #[test]
    fn a_multi_graph_repository_keeps_every_graph_and_every_tensor() {
        let catalogue = nemotron_catalogue();

        let needed = files_to_download(&catalogue, QuantizationVariant::Int4);
        let names: Vec<&str> = needed.iter().map(ModelFile::name).collect();
        let total: u64 = needed.iter().map(|file| file.size_bytes().get()).sum();

        for expected in [
            "encoder.onnx",
            "encoder.onnx.data",
            "decoder.onnx",
            "decoder.onnx.data",
            "joint.onnx",
            "joint.onnx.data",
            "genai_config.json",
            "tokenizer.json",
        ] {
            assert!(
                names.contains(&expected),
                "{expected} is missing from {names:?}"
            );
        }
        // The three graphs are megabytes and their tensors are the model.
        assert!(
            total > 780_000_000,
            "the download must carry the weights, not just the graphs: {total} bytes"
        );
    }

    #[test]
    fn a_multi_graph_repository_without_a_manifest_is_reported() {
        let catalogue = [
            file("encoder.onnx", 2_677_548),
            file("decoder.onnx", 4_696),
            file("joint.onnx", 2_136),
            file("tokenizer.json", 642_525),
        ];

        let problem = engine_layout_problem(&catalogue).expect("this layout cannot be loaded");

        assert!(
            problem.contains("genai_config.json"),
            "the message says what is missing: {problem}"
        );
    }

    #[test]
    fn a_single_merged_graph_with_a_tokenizer_is_loadable() {
        let catalogue = [
            file("model_int8.onnx", 652_184_014),
            file("tokenizer.json", 642_525),
        ];

        assert!(engine_layout_problem(&catalogue).is_none());
    }

    #[test]
    fn a_repository_without_a_tokenizer_says_so() {
        let catalogue = [file("model.onnx", 100)];

        let problem = engine_layout_problem(&catalogue).expect("a tokenizer is required");

        assert!(problem.contains("tokenizer.json"));
    }

    #[test]
    fn a_repository_that_only_ships_full_precision_keeps_its_weights() {
        let catalogue = [
            file("encoder-model.onnx", 41_770_866),
            file("encoder-model.onnx.data", 2_435_420_160),
            file("nemo128.onnx", 139_764),
        ];

        let needed = files_to_download(&catalogue, QuantizationVariant::Fp32);
        let names: Vec<&str> = needed.iter().map(ModelFile::name).collect();

        assert!(names.contains(&"encoder-model.onnx"));
        assert!(names.contains(&"nemo128.onnx"));
    }

    #[test]
    fn the_smallest_quantization_wins_when_a_repository_offers_several() {
        let catalogue = [
            file("encoder-model.onnx", 100),
            file("encoder-model.int8.onnx", 50),
            file("decoder-model.int4.onnx", 20),
        ];

        assert_eq!(
            infer_quantization_from(&catalogue, &repo_id("owner/model")),
            QuantizationVariant::Int4
        );
    }

    #[test]
    fn a_repository_without_quantized_weights_is_reported_as_full_precision() {
        let catalogue = [file("encoder-model.onnx", 100)];
        assert_eq!(
            infer_quantization_from(&catalogue, &repo_id("owner/model")),
            QuantizationVariant::Fp32
        );
    }

    #[test]
    fn a_directory_maps_back_to_its_repository_id() {
        let directory = Path::new("models").join("owner-a").join("model-b");
        assert_eq!(
            repo_id_from_directory(Path::new("models"), &directory)
                .map(|repo| repo.as_str().to_owned()),
            Some("owner-a/model-b".to_owned())
        );
    }

    #[test]
    fn a_lone_directory_is_not_guessed_into_an_identity() {
        assert!(repo_id_from_directory(Path::new("models"), Path::new("models")).is_none());
    }

    #[test]
    fn a_nested_model_directory_keeps_its_full_id() {
        let directory = Path::new("models")
            .join("altunenes")
            .join("parakeet-rs")
            .join("cohere-transcribe-2.0");

        assert_eq!(
            repo_id_from_directory(Path::new("models"), &directory)
                .map(|repo| repo.as_str().to_owned()),
            Some("altunenes/parakeet-rs/cohere-transcribe-2.0".to_owned())
        );
    }

    #[test]
    fn installed_models_are_listed_from_two_levels_of_directories() {
        let root = std::env::temp_dir().join(format!("sonus-installed-{}", std::process::id()));
        let repository = root.join("istupakov").join("parakeet");
        std::fs::create_dir_all(&repository).expect("the fixture directory is created");
        std::fs::write(repository.join("encoder.onnx"), vec![0_u8; 2_048])
            .expect("fixture written");
        std::fs::write(repository.join("vocab.txt"), vec![0_u8; 16]).expect("fixture written");

        let listed = installed_models_under(&root);

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].repo_id, "istupakov/parakeet");
        assert!(listed[0].has_onnx);

        std::fs::remove_dir_all(&root).expect("the fixture is cleaned up");
    }

    #[test]
    fn a_missing_models_directory_lists_as_empty() {
        let missing = std::env::temp_dir().join("sonus-does-not-exist-at-all");
        assert!(installed_models_under(&missing).is_empty());
    }

    #[test]
    fn a_malformed_repository_is_rejected_before_any_request() {
        assert!(parse_repository("not-a-repo").is_err());
        assert!(parse_repository("owner/name").is_ok());
    }
}
