//! Model catalogue types: what a repository offers and how it will be executed.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A Hugging Face repository identifier, always `owner/name`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepoId(String);

impl RepoId {
    /// Parses a repository identifier, optionally followed by a path inside it.
    ///
    /// `owner/name` addresses a repository; `owner/name/sub/dir` addresses one directory of it, which
    /// is how a single repository publishes several models side by side.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidRepoId`] when the text is empty, has fewer than two segments, has an empty,
    /// `.` or `..` segment, or contains a whitespace character.
    pub fn parse(raw: &str) -> Result<Self, InvalidRepoId> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
            return Err(InvalidRepoId::Malformed);
        }
        let segments: Vec<&str> = trimmed.split('/').collect();
        if segments.len() < 2
            || segments
                .iter()
                .any(|segment| segment.is_empty() || *segment == "." || *segment == "..")
        {
            return Err(InvalidRepoId::Malformed);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Returns the owner and repository segments that the Hub API addresses.
    ///
    /// The API knows repositories, not directories inside them, so this is what a catalogue request
    /// uses while [`Self::as_str`] keeps the full path.
    #[must_use]
    pub fn repository(&self) -> &str {
        let mut parts = self.0.splitn(3, '/');
        let owner = parts.next().unwrap_or_default();
        match parts.next() {
            Some(name) => {
                let end = owner.len() + 1 + name.len();
                self.0.get(..end).unwrap_or(&self.0)
            }
            None => &self.0,
        }
    }

    /// Returns the directory inside the repository, when the id addresses one.
    #[must_use]
    pub fn subpath(&self) -> Option<&str> {
        self.0.splitn(3, '/').nth(2)
    }

    /// Returns the identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the owner segment, before the slash.
    #[must_use]
    pub fn owner(&self) -> &str {
        self.0
            .split_once('/')
            .map_or(self.0.as_str(), |(owner, _)| owner)
    }

    /// Returns the repository segment, the second one.
    ///
    /// Splitting on the first slash is not enough once an id can carry a subpath: the second segment
    /// ends at the next slash, not at the end of the string.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.split('/').nth(1).unwrap_or(self.0.as_str())
    }
}

impl fmt::Display for RepoId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Why a repository identifier was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidRepoId {
    /// The identifier is not of the form `owner/name`.
    #[error("a repository id must look like owner/name")]
    Malformed,
}

/// How a model consumes audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AsrArchitecture {
    /// Emits partial hypotheses while audio arrives.
    Streaming,
    /// Waits for the recording to end and transcribes the whole clip.
    Batch,
}

impl AsrArchitecture {
    /// Reports whether the architecture can produce partial results.
    #[must_use]
    pub const fn is_streaming(self) -> bool {
        matches!(self, Self::Streaming)
    }

    /// Infers the architecture from a repository name.
    ///
    /// The catalogue is not authoritative about architecture, so this is a best-effort read of
    /// the repository name and remains [`AsrArchitecture::Batch`] when the name says nothing.
    #[must_use]
    pub fn infer_from_repo(repo: &RepoId) -> Self {
        const STREAMING_MARKERS: [&str; 4] = ["streaming", "nemotron", "parakeet-tdt", "moonshine"];
        let name = repo.as_str().to_ascii_lowercase();
        if STREAMING_MARKERS.iter().any(|marker| name.contains(marker)) {
            Self::Streaming
        } else {
            Self::Batch
        }
    }
}

/// The numeric precision the weights were exported with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuantizationVariant {
    /// Full 32-bit floats.
    Fp32,
    /// Half-precision floats, preferred on a dedicated GPU.
    Fp16,
    /// 8-bit integers, preferred on a CPU.
    Int8,
    /// 4-bit integers, preferred when memory is scarce.
    Int4,
}

impl QuantizationVariant {
    /// Reads a variant from a file or repository label such as `q8`, `int8` or `model.fp16.onnx`.
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        let lowered = label.to_ascii_lowercase();
        if lowered.contains("int4") || lowered.contains("q4") {
            Some(Self::Int4)
        } else if lowered.contains("int8") || lowered.contains("q8") {
            Some(Self::Int8)
        } else if lowered.contains("fp16") || lowered.contains("f16") {
            Some(Self::Fp16)
        } else if lowered.contains("fp32") || lowered.contains("f32") {
            Some(Self::Fp32)
        } else {
            None
        }
    }

    /// Returns a stable lowercase label for logs and IPC payloads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fp32 => "fp32",
            Self::Fp16 => "fp16",
            Self::Int8 => "int8",
            Self::Int4 => "int4",
        }
    }

    /// Reports whether the weights are quantized below floating point.
    #[must_use]
    pub const fn is_quantized(self) -> bool {
        matches!(self, Self::Int8 | Self::Int4)
    }
}

/// A byte count, so bytes never travel where mebibytes are expected.
///
/// The domain keeps [`crate::domain::hardware::RamMb`] and `VramMb` for memory and this type for
/// transfer sizes, because mixing bytes with mebibytes is the exact mistake this newtype makes
/// uncompilable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ByteCount(u64);

impl ByteCount {
    /// No bytes at all.
    pub const ZERO: Self = Self(0);

    /// Wraps a byte measurement.
    #[must_use]
    pub const fn new(bytes: u64) -> Self {
        Self(bytes)
    }

    /// Returns the count in bytes.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Reports whether nothing has been transferred.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Adds two counts without wrapping.
    #[must_use]
    pub const fn plus(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

/// One downloadable file inside a model repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    name: String,
    size_bytes: ByteCount,
}

impl ModelFile {
    /// Builds a file entry from its repository path and size.
    #[must_use]
    pub fn new(name: String, size_bytes: ByteCount) -> Self {
        Self { name, size_bytes }
    }

    /// Returns the repository-relative path.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the size in bytes.
    #[must_use]
    pub const fn size_bytes(&self) -> ByteCount {
        self.size_bytes
    }

    /// Reports whether the path names an ONNX graph.
    #[must_use]
    pub fn is_onnx(&self) -> bool {
        self.name.to_ascii_lowercase().ends_with(".onnx")
    }
}

/// Everything the selector needs to rank one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelManifest {
    repo_id: RepoId,
    architecture: AsrArchitecture,
    quantization: QuantizationVariant,
    files: Vec<ModelFile>,
}

impl ModelManifest {
    /// Builds a manifest.
    #[must_use]
    pub fn new(
        repo_id: RepoId,
        architecture: AsrArchitecture,
        quantization: QuantizationVariant,
        files: Vec<ModelFile>,
    ) -> Self {
        Self {
            repo_id,
            architecture,
            quantization,
            files,
        }
    }

    /// Returns the repository identifier.
    #[must_use]
    pub fn repo_id(&self) -> &RepoId {
        &self.repo_id
    }

    /// Returns the architecture.
    #[must_use]
    pub const fn architecture(&self) -> AsrArchitecture {
        self.architecture
    }

    /// Returns the weight variant.
    #[must_use]
    pub const fn quantization(&self) -> QuantizationVariant {
        self.quantization
    }

    /// Returns the files the download must fetch.
    #[must_use]
    pub fn files(&self) -> &[ModelFile] {
        &self.files
    }

    /// Returns the total transfer size.
    #[must_use]
    pub fn total_bytes(&self) -> ByteCount {
        self.files
            .iter()
            .fold(ByteCount::ZERO, |total, file| total.plus(file.size_bytes()))
    }

    /// Reports whether the manifest offers an ONNX graph at all.
    #[must_use]
    pub fn has_onnx_graph(&self) -> bool {
        self.files.iter().any(ModelFile::is_onnx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_id_rejects_malformed_input() {
        assert!(RepoId::parse("").is_err());
        assert!(RepoId::parse("no-owner").is_err());
        assert!(RepoId::parse("/name").is_err());
        assert!(RepoId::parse("owner/").is_err());
        assert!(RepoId::parse("own er/name").is_err());
        assert!(RepoId::parse("owner/name/../../etc").is_err());
        assert!(RepoId::parse("owner//name").is_err());
    }

    #[test]
    fn a_repository_id_can_address_a_directory_inside_it() {
        let repo = RepoId::parse("altunenes/parakeet-rs/cohere-transcribe-2.0").expect("valid id");

        assert_eq!(repo.owner(), "altunenes");
        assert_eq!(repo.name(), "parakeet-rs");
        assert_eq!(repo.repository(), "altunenes/parakeet-rs");
        assert_eq!(repo.subpath(), Some("cohere-transcribe-2.0"));
        assert_eq!(repo.as_str(), "altunenes/parakeet-rs/cohere-transcribe-2.0");
    }

    #[test]
    fn a_plain_repository_id_has_no_subpath() {
        let repo = RepoId::parse("istupakov/parakeet").expect("valid id");
        assert_eq!(repo.repository(), "istupakov/parakeet");
        assert_eq!(repo.subpath(), None);
    }

    #[test]
    fn repo_id_accepts_owner_and_name() {
        let repo = RepoId::parse("istupakov/parakeet-tdt-0.6b-v2-onnx");
        assert_eq!(
            repo.map(|value| value.to_string()).as_deref(),
            Ok("istupakov/parakeet-tdt-0.6b-v2-onnx")
        );
    }

    #[test]
    fn a_repository_exposes_its_two_segments() {
        let repo = RepoId::parse("istupakov/parakeet-tdt-0.6b-v2-onnx").expect("valid id");
        assert_eq!(repo.owner(), "istupakov");
        assert_eq!(repo.name(), "parakeet-tdt-0.6b-v2-onnx");
    }

    #[test]
    fn quantization_labels_map_to_variants() {
        assert_eq!(
            QuantizationVariant::from_label("model.q8.onnx"),
            Some(QuantizationVariant::Int8)
        );
        assert_eq!(
            QuantizationVariant::from_label("model.int4.onnx"),
            Some(QuantizationVariant::Int4)
        );
        assert_eq!(
            QuantizationVariant::from_label("encoder.fp16.onnx"),
            Some(QuantizationVariant::Fp16)
        );
        assert_eq!(QuantizationVariant::from_label("encoder.onnx"), None);
    }

    #[test]
    fn architecture_inference_follows_the_repository_name() {
        let streaming = RepoId::parse("nvidia/nemotron-3.5-asr-streaming").expect("valid id");
        let batch = RepoId::parse("openai/whisper-small").expect("valid id");
        assert!(AsrArchitecture::infer_from_repo(&streaming).is_streaming());
        assert!(!AsrArchitecture::infer_from_repo(&batch).is_streaming());
    }
}
