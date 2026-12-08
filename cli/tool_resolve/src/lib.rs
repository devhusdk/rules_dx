//! The crate.

/// The `cli` module.
pub mod cli;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
use core::time::Duration;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use dx_process_core::capture::RunOptions;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use std::process::Command;

/// The `RESOLVE_CODE` constant.
pub const RESOLVE_CODE: &str = "tool_resolve_failed";

const MAX_DETAIL_CHARS: usize = 400;

const BAZEL_TIMEOUT: Duration = Duration::from_mins(30);

/// The `ResolveError` enum.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    /// The `CqueryFailed` variant.
    #[error("{RESOLVE_CODE}: cquery for {label} failed: {detail}")]
    CqueryFailed {
        /// Bazel label concerned.
        label: String,
        /// Details of the failure.
        detail: String,
    },
    /// The `EnvWrite` variant.
    #[error("{RESOLVE_CODE}: could not append {var} to {path}: {detail}")]
    EnvWrite {
        /// The `var` field.
        var: String,
        /// The `path` field.
        path: String,
        /// The `detail` field.
        detail: String,
    },
    /// The `InfoFailed` variant.
    #[error("{RESOLVE_CODE}: bazel info {key} failed: {detail}")]
    InfoFailed {
        /// Name of the key.
        key: String,
        /// Details of the failure.
        detail: String,
    },
    /// The `MissingArtifact` variant.
    #[error("{RESOLVE_CODE}: resolved {path} for {label}, but no file is there")]
    MissingArtifact {
        /// Bazel label concerned.
        label: String,
        /// Path concerned.
        path: String,
    },
    /// The `MissingOutput` variant.
    #[error(
        "{RESOLVE_CODE}: resolved {path} for {label}, but no file is there; build {label} first"
    )]
    MissingOutput {
        /// Bazel label concerned.
        label: String,
        /// Path concerned.
        path: String,
    },
    /// The `NoArtifact` variant.
    #[error("{RESOLVE_CODE}: cquery for {label} produced no artifact path")]
    NoArtifact {
        /// Bazel label concerned.
        label: String,
    },
    /// The `Usage` variant.
    #[error("{RESOLVE_CODE}: {detail}")]
    Usage {
        /// Details of the failure.
        detail: String,
    },
}

impl From<ResolveError> for dx_error::DxError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        let message = error.to_string();
        match error {
            ResolveError::Usage { .. } => Self::usage(message),
            ResolveError::CqueryFailed { .. }
            | ResolveError::NoArtifact { .. }
            | ResolveError::InfoFailed { .. }
            | ResolveError::MissingArtifact { .. }
            | ResolveError::MissingOutput { .. }
            | ResolveError::EnvWrite { .. } => Self::infra(message),
        }
    }
}

/// The `Bazel` trait.
pub trait Bazel {
    /// The `cquery_files` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    fn cquery_files(&self, label: &str, args: &[String]) -> Result<String, ResolveError>;
    /// The `execution_root` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    fn execution_root(&self) -> Result<String, ResolveError>;
    /// The `output_base` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    fn output_base(&self) -> Result<String, ResolveError>;
}

/// The `CommandBazel` struct.
#[derive(Debug)]
pub struct CommandBazel {
    /// The `bin` field.
    pub bin: PathBuf,
    /// The `dir` field.
    pub dir: PathBuf,
}

impl Bazel for CommandBazel {
    #[inline]
    fn cquery_files(&self, label: &str, args: &[String]) -> Result<String, ResolveError> {
        let mut argv = vec![
            "cquery".to_owned(),
            "--output=files".to_owned(),
            label.to_owned(),
        ];
        argv.extend(args.iter().cloned());
        let output = capture::run_captured_with(
            Command::new(&self.bin).args(&argv).current_dir(&self.dir),
            None,
            BAZEL_TIMEOUT,
            RunOptions::default().with_foreground(),
        )
        .map_err(|error| ResolveError::CqueryFailed {
            label: label.to_owned(),
            detail: run_detail(&self.bin, &error),
        })?;
        if !output.success() {
            return Err(ResolveError::CqueryFailed {
                label: label.to_owned(),
                detail: exit_detail(output.code, &output.stderr),
            });
        }
        Ok(output.stdout_text())
    }

    #[inline]
    fn execution_root(&self) -> Result<String, ResolveError> {
        self.info("execution_root")
    }

    #[inline]
    fn output_base(&self) -> Result<String, ResolveError> {
        self.info("output_base")
    }
}

impl CommandBazel {
    fn info(&self, key: &str) -> Result<String, ResolveError> {
        let failed = |detail: String| ResolveError::InfoFailed {
            key: key.to_owned(),
            detail,
        };
        let output = capture::run_captured_with(
            Command::new(&self.bin)
                .args(["info", key])
                .current_dir(&self.dir),
            None,
            BAZEL_TIMEOUT,
            RunOptions::default().with_foreground(),
        )
        .map_err(|error| failed(run_detail(&self.bin, &error)))?;
        if !output.success() {
            return Err(failed(exit_detail(output.code, &output.stderr)));
        }
        let value = output.stdout_text().trim().to_owned();
        if value.is_empty() {
            return Err(failed(format!("bazel info {key} printed nothing")));
        }
        Ok(value)
    }
}

fn run_detail(bin: &Path, error: &RunError) -> String {
    match error {
        RunError::Spawn {
            source,
            command: _command,
        } => {
            format!("could not run {}: {source}", bin.display())
        }
        RunError::Failed { .. }
        | RunError::OutputTooLarge { .. }
        | RunError::TimedOut { .. }
        | _ => error.to_string(),
    }
}

/// The `context_dir` function.
#[inline]
pub fn context_dir(
    explicit: Option<&Path>,
    build_workspace_dir: Option<&OsStr>,
    current: &Path,
) -> PathBuf {
    match explicit {
        Some(dir) => dir.to_owned(),
        None => build_workspace_dir
            .map(PathBuf::from)
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| current.to_owned()),
    }
}

/// The `first_line` function.
#[inline]
pub fn first_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(MAX_DETAIL_CHARS).collect())
}

/// The `exit_detail` function.
#[must_use]
#[inline]
pub fn exit_detail(code: Option<i32>, stderr: &[u8]) -> String {
    let code = code.unwrap_or(-1i32);
    match first_line(stderr) {
        Some(line) => format!("exit {code}: {line}"),
        None => format!("exit {code}"),
    }
}

/// The `is_var_name` function.
#[must_use]
#[inline]
pub fn is_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|char| char == '_' || char.is_ascii_alphanumeric())
}

/// The `validate_var` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_var(var: &str) -> Result<(), ResolveError> {
    if is_var_name(var) {
        Ok(())
    } else {
        Err(ResolveError::Usage {
            detail: format!("--var {var:?} is not a plain environment variable name"),
        })
    }
}

/// The `validate_label` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_label(label: &str) -> Result<(), ResolveError> {
    if label.is_empty()
        || label.starts_with('-')
        || label
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(ResolveError::Usage {
            detail: format!("--label {label:?} is not a plain Bazel label"),
        });
    }
    Ok(())
}

/// The `select_artifact` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn select_artifact(cquery_stdout: &str, label: &str) -> Result<String, ResolveError> {
    cquery_stdout
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| ResolveError::NoArtifact {
            label: label.to_owned(),
        })
}

/// The `join_under` function.
#[must_use]
#[inline]
pub fn join_under(root: &str, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(PathBuf::from(root), |path, part| path.join(part))
}

fn stays_under_root(rel: &str) -> bool {
    !rel.starts_with(['/', '\\'])
        && rel.as_bytes().get(1).is_none_or(|second| *second != b':')
        && rel.split(['/', '\\']).all(|part| part != "..")
}

/// The `env_line` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn env_line(var: &str, path: &Path) -> Result<String, ResolveError> {
    validate_var(var)?;
    let Some(rendered) = path.to_str() else {
        return Err(ResolveError::Usage {
            detail: format!("resolved path {} is not valid UTF-8", path.display()),
        });
    };
    if rendered.chars().any(char::is_control) {
        return Err(ResolveError::Usage {
            detail: format!("resolved path {rendered:?} cannot cross lines"),
        });
    }
    Ok(format!("{var}={rendered}\n"))
}

/// The `append_env_file` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn append_env_file(env_file: &Path, line: &str) -> io::Result<()> {
    use std::fs::OpenOptions;
    use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
    let body = line.strip_suffix('\n');
    if body.is_none_or(|body| body.is_empty() || body.contains(['\n', '\r'])) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "an environment file entry must be exactly one newline-terminated line",
        ));
    }
    let mut handle = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(env_file)?;
    let mut entry = String::with_capacity(line.len() + 1);
    if handle.metadata()?.len() > 0 {
        let mut last = [0u8; 1];
        let _unused1 = handle.seek(SeekFrom::End(-1))?;
        handle.read_exact(&mut last)?;
        if last != *b"\n" {
            entry.push('\n');
        }
    }
    entry.push_str(line);
    handle.write_all(entry.as_bytes())
}

/// The `resolve` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn resolve(
    bazel: &dyn Bazel,
    label: &str,
    cquery_args: &[String],
) -> Result<PathBuf, ResolveError> {
    validate_label(label)?;
    let stdout = bazel.cquery_files(label, cquery_args)?;
    let rel = select_artifact(&stdout, label)?;
    let external = rel.starts_with("external/");
    let root = if external {
        bazel.output_base()?
    } else {
        bazel.execution_root()?
    };
    if !stays_under_root(&rel) {
        return Err(ResolveError::CqueryFailed {
            label: label.to_owned(),
            detail: format!("artifact path {rel:?} is not relative to the Bazel root"),
        });
    }
    let path = join_under(&root, &rel);
    if !path.is_file() {
        let shown = path.display().to_string();
        return Err(if external {
            ResolveError::MissingArtifact {
                label: label.to_owned(),
                path: shown,
            }
        } else {
            ResolveError::MissingOutput {
                label: label.to_owned(),
                path: shown,
            }
        });
    }
    Ok(path)
}
