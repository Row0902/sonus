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

/// Keeps the files a download must fetch.
#[must_use]
pub fn downloadable_files(files: &[ModelFile]) -> Vec<ModelFile> {
    files
        .iter()
        .filter(|file| !is_repository_metadata(file.name()))
        .cloned()
        .collect()
}

/// Guesses the weight variant from the file names the repository offers.
///
/// The smallest variant wins when the repository ships several, because that is the one a machine
/// below the memory floors can run.
#[must_use]
pub fn infer_quantization_from(files: &[ModelFile]) -> QuantizationVariant {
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

/// Reads a repository id back from its `models/<owner>/<name>` directory.
#[must_use]
pub fn repo_id_from_directory(path: &Path) -> Option<RepoId> {
    let owner = path.parent()?.file_name()?.to_str()?;
    let name = path.file_name()?.to_str()?;
    RepoId::parse(&format!("{owner}/{name}")).ok()
}

/// Lists the models present under a directory, one level of owner below it.
///
/// A directory without an owner level is skipped rather than guessed at.
#[must_use]
pub fn installed_models_under(models_root: &Path) -> Vec<InstalledModel> {
    let mut installed = Vec::new();
    let Ok(owners) = std::fs::read_dir(models_root) else {
        return installed;
    };

    for owner in owners.flatten() {
        if !owner.path().is_dir() {
            continue;
        }
        let Ok(repositories) = std::fs::read_dir(owner.path()) else {
            continue;
        };
        for repository in repositories.flatten() {
            let directory = repository.path();
            if !directory.is_dir() {
                continue;
            }
            let Some(repo) = repo_id_from_directory(&directory) else {
                continue;
            };
            let (bytes, has_onnx) = summarise_directory(&directory);
            installed.push(InstalledModel {
                repo_id: repo.as_str().to_owned(),
                size_mb: (bytes / (1024 * 1024)).max(if bytes > 0 { 1 } else { 0 }),
                has_onnx,
            });
        }
    }

    installed.sort_by(|left, right| left.repo_id.cmp(&right.repo_id));
    installed
}

/// Adds up the files of a directory and reports whether any is an ONNX graph.
fn summarise_directory(directory: &Path) -> (u64, bool) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return (0, false);
    };

    let mut bytes = 0_u64;
    let mut has_onnx = false;
    for entry in entries.flatten() {
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
            has_onnx = has_onnx
                || entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".onnx"));
        }
    }
    (bytes, has_onnx)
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

    let needed = downloadable_files(&files);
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
        quantization: infer_quantization_from(&files).as_str().to_owned(),
        files: files
            .iter()
            .map(|file| RepositoryFile {
                name: file.name().to_owned(),
                size_bytes: file.size_bytes().get(),
                needed: !is_repository_metadata(file.name()),
            })
            .collect(),
        download_bytes: download_bytes.get(),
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
    let needed = downloadable_files(&files);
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
    let expects = state.models_root().join(repo.owner()).join(repo.name());
    if !expects.is_dir() {
        return Err(format!("{repo} is not installed in {}", expects.display()));
    }

    dictation.load(repo);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let needed = downloadable_files(&catalogue);

        assert_eq!(
            needed.iter().map(ModelFile::name).collect::<Vec<_>>(),
            ["encoder-model.int8.onnx", "vocab.txt", "tokenizer.json"]
        );
    }

    #[test]
    fn the_smallest_quantization_wins_when_a_repository_offers_several() {
        let catalogue = [
            file("encoder-model.onnx", 100),
            file("encoder-model.int8.onnx", 50),
            file("decoder-model.int4.onnx", 20),
        ];

        assert_eq!(
            infer_quantization_from(&catalogue),
            QuantizationVariant::Int4
        );
    }

    #[test]
    fn a_repository_without_quantized_weights_is_reported_as_full_precision() {
        let catalogue = [file("encoder-model.onnx", 100)];
        assert_eq!(
            infer_quantization_from(&catalogue),
            QuantizationVariant::Fp32
        );
    }

    #[test]
    fn a_directory_maps_back_to_its_repository_id() {
        let directory = Path::new("models").join("owner-a").join("model-b");
        assert_eq!(
            repo_id_from_directory(&directory).map(|repo| repo.as_str().to_owned()),
            Some("owner-a/model-b".to_owned())
        );
    }

    #[test]
    fn a_lone_directory_is_not_guessed_into_an_identity() {
        assert!(repo_id_from_directory(Path::new("models")).is_none());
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
