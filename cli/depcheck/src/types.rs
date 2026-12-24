use alloc::collections::BTreeMap;
use dx_ecosystems::Language;
use dx_error::line_at;
use std::io::Error as IoError;
use std::path::Path;
use std::path::PathBuf;
use toml::de::Error as TomlError;

pub type LockVersions = BTreeMap<String, Vec<String>>;

#[derive(Debug, thiserror::Error)]
pub enum DepcheckError {
    #[error("cc dep entry without name")]
    CcEntry,
    #[error("jvm dep entry without group/artifact")]
    JvmEntry,
    #[error("unreadable lock: {0}")]
    LockFile(#[source] dx_lockfiles::Error),
    #[error("unreadable lock: {0}")]
    LockIo(#[source] IoError),
    #[error("unreadable lock: {0}")]
    LockJson(#[source] serde_json::Error),
    #[error("unreadable lock: {0}")]
    LockParse(String),
    #[error("unreadable lock: {0}")]
    LockRegex(#[source] regex::Error),
    #[error("unreadable lock: {source}")]
    LockToml {
        line: Option<usize>,
        #[source]
        source: TomlError,
    },
    #[error("unreadable manifest: {0}")]
    ManifestFile(#[source] dx_lockfiles::Error),
    #[error("unreadable manifest: {0}")]
    ManifestIo(#[source] IoError),
    #[error("unreadable manifest: {0}")]
    ManifestJson(#[source] serde_json::Error),
    #[error("unreadable manifest: {0}")]
    ManifestParse(String),
    #[error("unreadable manifest: {0}")]
    ManifestRegex(#[source] regex::Error),
    #[error("unreadable manifest: {source}")]
    ManifestToml {
        line: Option<usize>,
        #[source]
        source: TomlError,
    },
    #[error("unreadable manifest: {0}")]
    ManifestVersion(#[source] dx_semver::VersionError),
    #[error("unreadable manifest: no maven coordinates")]
    NoMavenCoords,
    #[error("unreadable sources: {}: {source}", path.display())]
    SourcesIo {
        path: PathBuf,
        #[source]
        source: IoError,
    },
    #[error("unreadable sources: {0}")]
    SourcesRegex(#[source] regex::Error),
    #[error("unknown ecosystem: {0}")]
    UnknownEcosystem(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepInfo {
    pub category: String,
    pub optional: bool,
    pub package: String,
    pub peer: bool,
    pub platform: bool,
    pub raw: String,
    pub sha256: String,
    pub spec: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    pub build: bool,
    pub src: bool,
    pub test: bool,
}

#[derive(Debug)]
pub struct WorkspaceLocks<'a> {
    pub cargo_lock: &'a Path,
    pub cargo_manifest: &'a Path,
    pub go_lock: &'a Path,
    pub go_manifest: &'a Path,
    pub maven_artifacts: &'a Path,
    pub maven_lock: &'a Path,
    pub paket_lock: &'a Path,
    pub paket_manifest: &'a Path,
    pub pnpm_lock: &'a Path,
    pub pnpm_manifest: &'a Path,
    pub ruby_lock: &'a Path,
    pub ruby_manifest: &'a Path,
    pub uv_lock: &'a Path,
    pub uv_manifest: &'a Path,
}

impl DepcheckError {
    #[inline]
    #[must_use]
    pub fn line(&self) -> Option<usize> {
        match *self {
            Self::LockJson(ref error) | Self::ManifestJson(ref error) => Some(error.line()),
            Self::LockFile(ref error) | Self::ManifestFile(ref error) => error.line(),
            Self::LockToml { line, .. } | Self::ManifestToml { line, .. } => line,
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub const fn is_in_lock(&self) -> bool {
        matches!(
            *self,
            Self::LockFile(_)
                | Self::LockIo(_)
                | Self::LockJson(_)
                | Self::LockParse(_)
                | Self::LockRegex(_)
                | Self::LockToml { .. }
        )
    }

    pub(crate) fn lock_toml(text: &str) -> impl Fn(TomlError) -> Self {
        move |source| Self::LockToml {
            line: toml_line(text, &source),
            source,
        }
    }

    pub(crate) fn manifest_toml(text: &str) -> impl Fn(TomlError) -> Self {
        move |source| Self::ManifestToml {
            line: toml_line(text, &source),
            source,
        }
    }
}

fn toml_line(text: &str, error: &TomlError) -> Option<usize> {
    error.span().map(|span| line_at(text, span.start))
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
            DepcheckError::ManifestToml { .. }
            | DepcheckError::ManifestFile(_)
            | DepcheckError::ManifestJson(_)
            | DepcheckError::ManifestRegex(_)
            | DepcheckError::ManifestParse(_)
            | DepcheckError::ManifestVersion(_)
            | DepcheckError::LockToml { .. }
            | DepcheckError::LockFile(_)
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

#[inline]
pub fn language_named(text: &str) -> Result<Language, DepcheckError> {
    Language::parse(text).ok_or_else(|| DepcheckError::UnknownEcosystem(text.to_owned()))
}
