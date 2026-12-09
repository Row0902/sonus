//! Hugging Face model hub adapter.
//!
//! Lists a repository's files through the public Hub API and streams a download into the models
//! directory. Verified shape (2026-12-09): `GET /api/models/{repo}?blobs=true` returns
//! `{ "siblings": [{ "rfilename": "...", "size": 123 }, ...] }`, and a file downloads from
//! `GET /{repo}/resolve/main/{file}` without authentication for a public repository.

use std::path::{Component, Path, PathBuf};

use futures_util::StreamExt as _;
use serde::Deserialize;
use tokio::io::AsyncWriteExt as _;

use crate::domain::model::{ByteCount, ModelFile, RepoId};
use crate::domain::ports::{DownloadRequest, ModelHub, PortError, ProgressReporter};

/// The public Hugging Face endpoint.
pub const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

/// Suffix for a transfer that has not finished validating.
const PARTIAL_SUFFIX: &str = ".part";

/// Talks to the Hugging Face Hub.
pub struct HuggingFaceClient {
    endpoint: String,
    http: reqwest::Client,
}

impl HuggingFaceClient {
    /// Builds a client for the public endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Hub`] when the HTTP client cannot be constructed.
    pub fn new() -> Result<Self, PortError> {
        Self::with_endpoint(DEFAULT_ENDPOINT)
    }

    /// Builds a client for an explicit endpoint, which is how the tests avoid the network.
    ///
    /// # Errors
    ///
    /// Returns [`PortError::Hub`] when the HTTP client cannot be constructed.
    pub fn with_endpoint(endpoint: &str) -> Result<Self, PortError> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("sonus/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| PortError::Hub(format!("cannot build the http client: {error}")))?;
        Ok(Self {
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            http,
        })
    }

    /// Returns the endpoint in use.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

#[async_trait::async_trait]
impl ModelHub for HuggingFaceClient {
    async fn list_files(&self, repo: &RepoId) -> Result<Vec<ModelFile>, PortError> {
        let url = files_endpoint_for(&self.endpoint, repo);
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|error| PortError::Hub(format!("cannot reach {url}: {error}")))?
            .error_for_status()
            .map_err(|error| PortError::Hub(format!("{url} rejected the request: {error}")))?;

        let body = response.text().await.map_err(|error| {
            PortError::Hub(format!("cannot read the catalogue of {repo}: {error}"))
        })?;

        files_from_catalogue(&body, repo)
    }

    async fn download(
        &self,
        request: &DownloadRequest,
        progress: &dyn ProgressReporter,
    ) -> Result<PathBuf, PortError> {
        tokio::fs::create_dir_all(&request.destination)
            .await
            .map_err(|error| {
                PortError::Hub(format!("cannot create the models directory: {error}"))
            })?;

        for file in &request.files {
            self.transfer_one_file(request, file, progress).await?;
        }

        Ok(request.destination.clone())
    }
}

impl HuggingFaceClient {
    /// Streams one file into a partial name, then moves it into place.
    ///
    /// A partial file is never visible under its real name, so an interrupted download cannot be
    /// mistaken for a complete model (`CONTRACT.md` §5).
    async fn transfer_one_file(
        &self,
        request: &DownloadRequest,
        file: &ModelFile,
        progress: &dyn ProgressReporter,
    ) -> Result<(), PortError> {
        let final_path = safe_destination_for(&request.destination, file.name())?;
        let partial_path = with_partial_suffix(&final_path);
        create_parent_directory_for(&final_path).await?;

        let url = file_download_url_for(&self.endpoint, &request.repo, file.name());
        let response = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|error| PortError::Hub(format!("cannot reach {url}: {error}")))?
            .error_for_status()
            .map_err(|error| PortError::Hub(format!("{url} rejected the download: {error}")))?;

        let declared_total = response
            .content_length()
            .map_or(file.size_bytes(), ByteCount::new);
        let mut transferred = ByteCount::ZERO;
        let mut partial = tokio::fs::File::create(&partial_path)
            .await
            .map_err(|error| {
                PortError::Hub(format!("cannot write {}: {error}", partial_path.display()))
            })?;

        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk
                .map_err(|error| PortError::Hub(format!("the transfer of {url} broke: {error}")))?;
            partial.write_all(&chunk).await.map_err(|error| {
                PortError::Hub(format!("cannot write {}: {error}", partial_path.display()))
            })?;
            transferred = transferred.plus(ByteCount::new(chunk.len() as u64));
            progress.report(file.name(), transferred, declared_total);
        }

        partial.flush().await.map_err(|error| {
            PortError::Hub(format!("cannot flush {}: {error}", partial_path.display()))
        })?;
        drop(partial);

        verify_transfer_size(file.name(), transferred, declared_total)?;

        tokio::fs::rename(&partial_path, &final_path)
            .await
            .map_err(|error| {
                PortError::Hub(format!(
                    "cannot move {} into place: {error}",
                    final_path.display()
                ))
            })?;

        Ok(())
    }
}

/// Builds the catalogue endpoint for a repository.
fn files_endpoint_for(endpoint: &str, repo: &RepoId) -> String {
    // The catalogue API addresses repositories; the subpath is filtered afterwards.
    format!("{endpoint}/api/models/{}?blobs=true", repo.repository())
}

/// Builds the download URL for one file on the main branch.
fn file_download_url_for(endpoint: &str, repo: &RepoId, file_name: &str) -> String {
    // `file_name` is relative to the id, so the subpath the id carries belongs in the URL.
    let path = match repo.subpath() {
        Some(subpath) => format!("{subpath}/{file_name}"),
        None => file_name.to_owned(),
    };
    format!("{endpoint}/{}/resolve/main/{path}", repo.repository())
}

/// Parses the Hub catalogue into domain file entries, dropping entries without a name.
fn files_from_catalogue(body: &str, repo: &RepoId) -> Result<Vec<ModelFile>, PortError> {
    let catalogue: HubRepository = serde_json::from_str(body)
        .map_err(|error| PortError::Hub(format!("the catalogue is not valid json: {error}")))?;

    let files = catalogue
        .siblings
        .into_iter()
        .filter(|sibling| !sibling.rfilename.is_empty())
        .filter_map(|sibling| {
            // A directory id selects its own files and drops the prefix, so everything downstream
            // works with names relative to the model rather than to the repository.
            let name = match repo.subpath() {
                Some(subpath) => sibling
                    .rfilename
                    .strip_prefix(&format!("{subpath}/"))?
                    .to_owned(),
                None => sibling.rfilename,
            };
            Some(ModelFile::new(
                name,
                ByteCount::new(sibling.size.unwrap_or_default()),
            ))
        })
        .collect::<Vec<_>>();

    if repo.subpath().is_some() && files.is_empty() {
        return Err(PortError::Hub(format!(
            "{repo} exists but holds no files in that directory"
        )));
    }
    Ok(files)
}

/// Resolves a repository-relative name inside the destination, refusing to escape it.
///
/// A repository name is remote input, so `..`, a root component or a Windows prefix ends the
/// download instead of writing outside the models directory.
fn safe_destination_for(destination: &Path, name: &str) -> Result<PathBuf, PortError> {
    let candidate = Path::new(name);
    let escapes = candidate
        .components()
        .any(|component| !matches!(component, Component::Normal(_)));
    if escapes || candidate.as_os_str().is_empty() {
        return Err(PortError::Hub(format!(
            "refusing to write {name}: the file name is not a plain repository path"
        )));
    }
    Ok(destination.join(candidate))
}

/// Appends the partial suffix to a path.
fn with_partial_suffix(path: &Path) -> PathBuf {
    let mut owned = path.as_os_str().to_os_string();
    owned.push(PARTIAL_SUFFIX);
    PathBuf::from(owned)
}

/// Creates the parent directory of a destination path.
async fn create_parent_directory_for(path: &Path) -> Result<(), PortError> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| PortError::Hub(format!("cannot create {}: {error}", parent.display())))
}

/// Refuses a transfer whose byte count does not match what the catalogue declared.
///
/// A server that declares nothing is trusted at face value, because some files report no size.
fn verify_transfer_size(
    file_name: &str,
    transferred: ByteCount,
    declared_total: ByteCount,
) -> Result<(), PortError> {
    if declared_total.is_zero() || transferred == declared_total {
        return Ok(());
    }
    Err(PortError::Hub(format!(
        "{file_name} arrived incomplete: {} of {} bytes",
        transferred.get(),
        declared_total.get()
    )))
}

/// The subset of the Hub catalogue response this adapter reads.
#[derive(Debug, Deserialize)]
struct HubRepository {
    #[serde(default)]
    siblings: Vec<HubSibling>,
}

/// One file entry in the Hub catalogue response.
#[derive(Debug, Deserialize)]
struct HubSibling {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> RepoId {
        RepoId::parse("istupakov/parakeet-tdt-0.6b-v2-onnx").expect("valid repository id")
    }

    #[test]
    fn the_catalogue_endpoint_asks_for_blob_sizes() {
        assert_eq!(
            files_endpoint_for(DEFAULT_ENDPOINT, &repo()),
            "https://huggingface.co/api/models/istupakov/parakeet-tdt-0.6b-v2-onnx?blobs=true"
        );
    }

    #[test]
    fn a_file_downloads_from_the_main_branch() {
        assert_eq!(
            file_download_url_for(DEFAULT_ENDPOINT, &repo(), "encoder-model.int8.onnx"),
            "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v2-onnx/resolve/main/encoder-model.int8.onnx"
        );
    }

    #[test]
    fn a_real_catalogue_response_becomes_domain_files() {
        let body = r#"{
          "id": "istupakov/parakeet-tdt-0.6b-v2-onnx",
          "siblings": [
            {"rfilename": ".gitattributes", "size": 1579},
            {"rfilename": "encoder-model.int8.onnx", "size": 652184014},
            {"rfilename": "vocab.txt", "size": 9384},
            {"rfilename": "", "size": 1}
          ]
        }"#;

        let files =
            files_from_catalogue(body, &repo()).expect("the fixture is a real response shape");

        assert_eq!(files.len(), 3);
        assert_eq!(files[1].name(), "encoder-model.int8.onnx");
        assert_eq!(files[1].size_bytes().get(), 652184014);
        assert!(files[1].is_onnx());
        assert!(!files[2].is_onnx());
    }

    #[test]
    fn a_catalogue_entry_without_a_size_is_kept_at_zero() {
        let body = r#"{"siblings": [{"rfilename": "config.json"}]}"#;
        let files = files_from_catalogue(body, &repo()).expect("a missing size is not an error");
        assert_eq!(files.len(), 1);
        assert!(files[0].size_bytes().is_zero());
    }

    #[test]
    fn a_directory_id_selects_only_its_own_files_and_drops_the_prefix() {
        let body = r#"{
          "siblings": [
            {"rfilename": "README.md", "size": 10},
            {"rfilename": "cohere-transcribe-2.0/model_int8.onnx", "size": 652184014},
            {"rfilename": "cohere-transcribe-2.0/tokenizer.json", "size": 642525},
            {"rfilename": "multitalker-tdt-0.6b-v3/model_int8.onnx", "size": 700000000}
          ]
        }"#;
        let directory =
            RepoId::parse("altunenes/parakeet-rs/cohere-transcribe-2.0").expect("valid id");

        let files = files_from_catalogue(body, &directory).expect("the fixture parses");

        assert_eq!(
            files.iter().map(ModelFile::name).collect::<Vec<_>>(),
            ["model_int8.onnx", "tokenizer.json"]
        );
    }

    #[test]
    fn a_directory_id_downloads_from_its_path_inside_the_repository() {
        let directory =
            RepoId::parse("altunenes/parakeet-rs/cohere-transcribe-2.0").expect("valid id");

        assert_eq!(
            file_download_url_for(DEFAULT_ENDPOINT, &directory, "model_int8.onnx"),
            "https://huggingface.co/altunenes/parakeet-rs/resolve/main/cohere-transcribe-2.0/model_int8.onnx"
        );
    }

    #[test]
    fn a_plain_id_downloads_from_the_repository_root() {
        assert_eq!(
            file_download_url_for(DEFAULT_ENDPOINT, &repo(), "vocab.txt"),
            "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v2-onnx/resolve/main/vocab.txt"
        );
    }

    #[test]
    fn a_file_name_cannot_escape_the_models_directory() {
        let destination = Path::new("models/parakeet");
        assert!(safe_destination_for(destination, "../secrets.onnx").is_err());
        assert!(safe_destination_for(destination, "/etc/passwd").is_err());
        assert!(safe_destination_for(destination, "").is_err());
        assert!(safe_destination_for(destination, "C:/Windows/system32/x.onnx").is_err());
    }

    #[test]
    fn a_nested_repository_path_stays_inside_the_models_directory() {
        let destination = Path::new("models/parakeet");
        let resolved = safe_destination_for(destination, "onnx/encoder.onnx")
            .expect("a nested path is allowed");
        assert_eq!(resolved, Path::new("models/parakeet/onnx/encoder.onnx"));
    }

    #[test]
    fn a_partial_transfer_keeps_the_partial_suffix() {
        let partial = with_partial_suffix(Path::new("models/parakeet/vocab.txt"));
        assert_eq!(partial, Path::new("models/parakeet/vocab.txt.part"));
    }

    #[test]
    fn an_incomplete_transfer_is_refused() {
        let ten = ByteCount::new(10);
        assert!(verify_transfer_size("vocab.txt", ten, ten).is_ok());
        assert!(verify_transfer_size("vocab.txt", ByteCount::ZERO, ByteCount::ZERO).is_ok());
        assert!(verify_transfer_size("vocab.txt", ByteCount::new(9), ten).is_err());
    }
}
