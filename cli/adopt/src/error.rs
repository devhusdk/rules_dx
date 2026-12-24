use dx_atomic_fs::path_io::PathIoError;
use dx_config::LoadProblem;
use dx_error::{DxError, Location};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AdoptError {
    #[error("create parent {parent}: {detail}")]
    CreateParent { detail: String, parent: String },
    #[error("{detail}")]
    DxConfig { detail: DxError },
    #[error("refuses empty version")]
    EmptyVersion,
    #[error("generate .dx: {detail}")]
    Generate { detail: DxError },
    #[error("invalid directory for dx init: {dir:?}: {reason}")]
    InitInvalidDir { dir: String, reason: String },
    #[error("invalid module name for dx init: {module:?}: {reason}")]
    InitInvalidModule { module: String, reason: String },
    #[error("invalid invocation defaults: {detail}")]
    InvalidDefaults { detail: String },
    #[error(
        "MODULE.bazel pins rules_dx {version:?}, which is not semver; run `{}`",
        crate::version::pin_rewrite_hint()
    )]
    InvalidVersionPin { version: String },
    #[error("MODULE.bazel or its includes: {detail}")]
    LoadModuleFile { detail: DxError },
    #[error("MODULE.bazel pins no rules_dx version; run `{command}`")]
    MissingVersionPin { command: String },
    #[error("{path}: {detail}")]
    ModulePin { detail: DxError, path: String },
    #[error("{path} is not a directory")]
    NotADirectory { path: String },
    #[error("not watchable: {command}")]
    NotWatchable { command: String },
    #[error("{detail}")]
    PathIo { detail: DxError },
    #[error("read {path}: {detail}")]
    ParseFile { detail: DxError, path: String },
    #[error("read {path}: {detail}")]
    ReadFile { detail: String, path: String },
    #[error("read MODULE.bazel: {detail}")]
    ReadModuleFile { detail: String },
    #[error("scaffold path escapes the workspace root: {path}")]
    ScaffoldEscapesRoot { path: String },
    #[error("{detail}")]
    Settings { detail: DxError },
    #[error("unknown shell {shell:?}: want bash|zsh|fish|powershell")]
    UnknownShell { shell: String },
    #[error("watch failed: {detail}")]
    WatchFailed { detail: String },
    #[error("dx watch refuses CI (local-only)")]
    WatchRefusesCi,
    #[error("watch spawn failed: {detail}")]
    WatchSpawn { detail: String },
    #[error("scan workspace for CUDA sources: {detail}")]
    WorkspaceScan { detail: String },
    #[error("write {path}: {detail}")]
    WriteFile { detail: String, path: String },
}

impl AdoptError {
    #[inline]
    #[must_use]
    pub fn location(&self) -> Option<Location> {
        match *self {
            Self::DxConfig { ref detail }
            | Self::Generate { ref detail }
            | Self::LoadModuleFile { ref detail }
            | Self::ModulePin { ref detail, .. }
            | Self::ParseFile { ref detail, .. }
            | Self::PathIo { ref detail }
            | Self::Settings { ref detail } => detail.location().cloned(),
            Self::ReadFile { ref path, .. } if Path::new(path).is_relative() => {
                Some(Location::new(path.as_str()))
            }
            Self::ReadModuleFile { .. } => Some(Location::new("MODULE.bazel")),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub fn path_io(root: &Path, error: &PathIoError) -> Self {
        Self::PathIo {
            detail: path_problem(root, error),
        }
    }
}

pub(crate) fn path_problem(root: &Path, error: &PathIoError) -> DxError {
    DxError::from_io(error.to_string(), error.io_error())
        .with_location(Some(Location::within(root, error.path())))
}

impl From<LoadProblem> for AdoptError {
    #[inline]
    fn from(problem: LoadProblem) -> Self {
        Self::DxConfig {
            detail: problem.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AdoptError;
    use crate::watch::plan_watch;
    use dx_error::DxError;

    #[test]
    fn watch_errors_render_stably() {
        assert_eq!(
            AdoptError::WatchSpawn {
                detail: "denied".to_owned()
            }
            .to_string(),
            "watch spawn failed: denied"
        );
        assert_eq!(
            AdoptError::WatchFailed {
                detail: "boom".to_owned()
            }
            .to_string(),
            "watch failed: boom"
        );
    }

    #[test]
    fn scaffold_errors_render_stably() {
        assert_eq!(
            AdoptError::InitInvalidDir {
                dir: "../evil".to_owned(),
                reason:
                    "directories stay inside the current directory (no empty, '.' or '..' segments)"
                        .to_owned(),
            }
            .to_string(),
            "invalid directory for dx init: \"../evil\": directories stay inside the current directory (no empty, '.' or '..' segments)"
        );
        assert_eq!(
            AdoptError::InitInvalidModule {
                module: "Bad".to_owned(),
                reason: "module names start with [a-z0-9] and use [a-z0-9._-] only".to_owned(),
            }
            .to_string(),
            "invalid module name for dx init: \"Bad\": module names start with [a-z0-9] and use [a-z0-9._-] only"
        );
        assert_eq!(
            AdoptError::ScaffoldEscapesRoot {
                path: "../evil".to_owned(),
            }
            .to_string(),
            "scaffold path escapes the workspace root: ../evil"
        );
    }

    #[test]
    fn adopt_errors_render_exact_strings() {
        assert_eq!(
            AdoptError::WatchRefusesCi.to_string(),
            "dx watch refuses CI (local-only)"
        );
        assert_eq!(
            AdoptError::NotWatchable {
                command: "docs".to_owned()
            }
            .to_string(),
            "not watchable: docs"
        );
        assert_eq!(
            AdoptError::UnknownShell {
                shell: "tcsh".to_owned()
            }
            .to_string(),
            "unknown shell \"tcsh\": want bash|zsh|fish|powershell"
        );
        assert_eq!(
            AdoptError::EmptyVersion.to_string(),
            "refuses empty version"
        );
        assert_eq!(
            AdoptError::MissingVersionPin {
                command: "dx init --apply".to_owned()
            }
            .to_string(),
            "MODULE.bazel pins no rules_dx version; run `dx init --apply`"
        );
        assert_eq!(
            AdoptError::ReadModuleFile {
                detail: "denied".to_owned()
            }
            .to_string(),
            "read MODULE.bazel: denied"
        );
        assert_eq!(
            AdoptError::LoadModuleFile {
                detail: DxError::failure("bad")
            }
            .to_string(),
            "MODULE.bazel or its includes: bad"
        );
        assert_eq!(
            plan_watch("docs", false).unwrap_err().to_string(),
            "not watchable: docs"
        );
        assert_eq!(
            AdoptError::UnknownShell {
                shell: "tcsh".to_owned()
            }
            .to_string(),
            "unknown shell \"tcsh\": want bash|zsh|fish|powershell"
        );
    }
}
