use alloc::collections::BTreeMap;
use dx_ecosystems::Language;
use std::io::Error as IoError;
use std::path::Path;
use std::path::PathBuf;
use toml::de::Error as TomlError;

/// Lock versions.
pub type LockVersions = alloc::collections::BTreeMap<String, Vec<String>>;

/// Depcheck error.
#[derive(Debug, thiserror::Error)]
pub enum DepcheckError {
    /// Cc entry.
    #[error("cc dep entry without name")]
    CcEntry,
    /// Jvm entry.
    #[error("jvm dep entry without group/artifact")]
    JvmEntry,
    /// Lock io.
    #[error("unreadable lock: {0}")]
    LockIo(#[source] IoError),
    /// Lock json.
    #[error("unreadable lock: {0}")]
    LockJson(#[source] serde_json::Error),
    /// Lock parse.
    #[error("unreadable lock: {0}")]
    LockParse(String),
    /// Lock regex.
    #[error("unreadable lock: {0}")]
    LockRegex(#[source] regex::Error),
    /// Lock toml.
    #[error("unreadable lock: {0}")]
    LockToml(#[source] TomlError),
    /// Manifest io.
    #[error("unreadable manifest: {0}")]
    ManifestIo(#[source] IoError),
    /// Manifest json.
    #[error("unreadable manifest: {0}")]
    ManifestJson(#[source] serde_json::Error),
    /// Manifest parse.
    #[error("unreadable manifest: {0}")]
    ManifestParse(String),
    /// Manifest regex.
    #[error("unreadable manifest: {0}")]
    ManifestRegex(#[source] regex::Error),
    /// Manifest toml.
    #[error("unreadable manifest: {0}")]
    ManifestToml(#[source] TomlError),
    /// Manifest version.
    #[error("unreadable manifest: {0}")]
    ManifestVersion(#[source] dx_semver::VersionError),
    /// No maven coords.
    #[error("unreadable manifest: no maven coordinates")]
    NoMavenCoords,
    /// Sources io.
    #[error("unreadable sources: {}: {source}", path.display())]
    SourcesIo {
        /// Path.
        path: PathBuf,
        /// Source.
        #[source]
        source: IoError,
    },
    /// Sources regex.
    #[error("unreadable sources: {0}")]
    SourcesRegex(#[source] regex::Error),
    /// Unknown ecosystem.
    #[error("unknown ecosystem: {0}")]
    UnknownEcosystem(String),
}

/// Dep info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepInfo {
    /// Category.
    pub category: String,
    /// Optional.
    pub optional: bool,
    /// Package.
    pub package: String,
    /// Peer.
    pub peer: bool,
    /// Platform.
    pub platform: bool,
    /// Raw.
    pub raw: String,
    /// Sha256.
    pub sha256: String,
    /// Spec.
    pub spec: String,
}

/// Usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// Build.
    pub build: bool,
    /// Src.
    pub src: bool,
    /// Test.
    pub test: bool,
}

/// Workspace locks.
pub struct WorkspaceLocks<'a> {
    /// Cargo lock.
    pub cargo_lock: &'a Path,
    /// Cargo manifest.
    pub cargo_manifest: &'a Path,
    /// Go lock.
    pub go_lock: &'a Path,
    /// Go manifest.
    pub go_manifest: &'a Path,
    /// Maven artifacts.
    pub maven_artifacts: &'a Path,
    /// Maven lock.
    pub maven_lock: &'a Path,
    /// Paket lock.
    pub paket_lock: &'a Path,
    /// Paket manifest.
    pub paket_manifest: &'a Path,
    /// Pnpm lock.
    pub pnpm_lock: &'a Path,
    /// Pnpm manifest.
    pub pnpm_manifest: &'a Path,
    /// Ruby lock.
    pub ruby_lock: &'a Path,
    /// Ruby manifest.
    pub ruby_manifest: &'a Path,
    /// Uv lock.
    pub uv_lock: &'a Path,
    /// Uv manifest.
    pub uv_manifest: &'a Path,
}

impl From<DepcheckError> for dx_error::DxError {
    #[inline]
    fn from(error: DepcheckError) -> Self {
        match error {
            DepcheckError::UnknownEcosystem(_) => Self::usage(error.to_string()),
            DepcheckError::ManifestIo(ref source) | DepcheckError::LockIo(ref source) => {
                Self::from_io(error.to_string(), source)
            }
            DepcheckError::SourcesIo { .. } => Self::infra(error.to_string()),
            DepcheckError::ManifestToml(_)
            | DepcheckError::ManifestJson(_)
            | DepcheckError::ManifestRegex(_)
            | DepcheckError::ManifestParse(_)
            | DepcheckError::ManifestVersion(_)
            | DepcheckError::LockToml(_)
            | DepcheckError::LockJson(_)
            | DepcheckError::LockRegex(_)
            | DepcheckError::LockParse(_)
            | DepcheckError::SourcesRegex(_)
            | DepcheckError::JvmEntry
            | DepcheckError::CcEntry
            | DepcheckError::NoMavenCoords => Self::failure(error.to_string()),
        }
    }
}

/// Language named.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn language_named(text: &str) -> Result<Language, DepcheckError> {
    Language::parse(text).ok_or_else(|| DepcheckError::UnknownEcosystem(text.to_owned()))
}
