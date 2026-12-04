/// Errors from adopt planning and apply steps.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AdoptError {
    /// Create dx dir.
    #[error("create .dx: {detail}")]
    CreateDxDir {
        /// Underlying failure detail.
        detail: String,
    },
    /// Create parent.
    #[error("create parent {parent}: {detail}")]
    CreateParent {
        /// Underlying failure detail.
        detail: String,
        /// Parent directory.
        parent: String,
    },
    /// Dx config.
    #[error("dx.toml: {detail}")]
    DxConfig {
        /// Underlying failure detail.
        detail: String,
    },
    /// Empty version.
    #[error("refuses empty version")]
    EmptyVersion,
    /// Generate.
    #[error("generate .dx: {detail}")]
    Generate {
        /// Underlying failure detail.
        detail: String,
    },
    /// Init invalid dir.
    #[error("invalid directory for dx init: {dir:?}: {reason}")]
    InitInvalidDir {
        /// Directory given.
        dir: String,
        /// Why it was rejected.
        reason: String,
    },
    /// Init invalid module.
    #[error("invalid module name for dx init: {module:?}: {reason}")]
    InitInvalidModule {
        /// Module name given.
        module: String,
        /// Why it was rejected.
        reason: String,
    },
    /// Invalid defaults.
    #[error("invalid invocation defaults: {detail}")]
    InvalidDefaults {
        /// Underlying failure detail.
        detail: String,
    },
    /// Invalid version pin.
    #[error("invalid .dx/pins: {version:?} is not semver")]
    InvalidVersionPin {
        /// Rejected version.
        version: String,
    },
    /// Launcher pins.
    #[error("launcher sha256 pins: {detail}")]
    LauncherPins {
        /// Underlying failure detail.
        detail: String,
    },
    /// Load module file.
    #[error("MODULE.bazel or its includes: {detail}")]
    LoadModuleFile {
        /// Underlying failure detail.
        detail: String,
    },
    /// Missing version pin.
    #[error(".dx/pins is missing; run `{command}`")]
    MissingVersionPin {
        /// Command to run.
        command: String,
    },
    /// Module pin.
    #[error("{path}: {detail}")]
    ModulePin {
        /// Underlying failure detail.
        detail: String,
        /// Path involved.
        path: String,
    },
    /// Not adirectory.
    #[error("{path} is not a directory")]
    NotADirectory {
        /// Path involved.
        path: String,
    },
    /// Not watchable.
    #[error("not watchable: {command}")]
    NotWatchable {
        /// Command to run.
        command: String,
    },
    /// Read file.
    #[error("read {path}: {detail}")]
    ReadFile {
        /// Underlying failure detail.
        detail: String,
        /// Path involved.
        path: String,
    },
    /// Read module file.
    #[error("read MODULE.bazel: {detail}")]
    ReadModuleFile {
        /// Underlying failure detail.
        detail: String,
    },
    /// Read version pin.
    #[error("read version pin: {detail}")]
    ReadVersionPin {
        /// Underlying failure detail.
        detail: String,
    },
    /// Scaffold escapes root.
    #[error("scaffold path escapes the workspace root: {path}")]
    ScaffoldEscapesRoot {
        /// Path involved.
        path: String,
    },
    /// Unknown shell.
    #[error("unknown shell {shell:?}: want bash|zsh|fish|powershell")]
    UnknownShell {
        /// Shell name given.
        shell: String,
    },
    /// Watch failed.
    #[error("watch failed: {detail}")]
    WatchFailed {
        /// Underlying failure detail.
        detail: String,
    },
    /// Watch refuses ci.
    #[error("dx watch refuses CI (local-only)")]
    WatchRefusesCi,
    /// Watch spawn.
    #[error("watch spawn failed: {detail}")]
    WatchSpawn {
        /// Underlying failure detail.
        detail: String,
    },
    /// Workspace scan.
    #[error("scan workspace for CUDA sources: {detail}")]
    WorkspaceScan {
        /// Underlying failure detail.
        detail: String,
    },
    /// Write file.
    #[error("write {path}: {detail}")]
    WriteFile {
        /// Underlying failure detail.
        detail: String,
        /// Path involved.
        path: String,
    },
    /// Write version pin.
    #[error("write version pin: {detail}")]
    WriteVersionPin {
        /// Underlying failure detail.
        detail: String,
    },
}

#[cfg(test)]
mod tests {
    use super::AdoptError;
    use crate::watch::plan_watch;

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
            AdoptError::ReadVersionPin {
                detail: "denied".to_owned()
            }
            .to_string(),
            "read version pin: denied"
        );
        assert_eq!(
            AdoptError::MissingVersionPin {
                command: "tools/dx init --apply".to_owned()
            }
            .to_string(),
            ".dx/pins is missing; run `tools/dx init --apply`"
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
                detail: "bad".to_owned()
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
