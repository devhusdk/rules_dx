pub mod cli;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
use core::time::Duration;
use dx_error::code::ErrorCode;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use dx_process_core::capture::RunOptions;
use dx_tool_sys::text::plain_stderr;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use std::process::Command;

pub const RESOLVE_CODE: &str = ErrorCode::ToolResolveFailed.name();

const MAX_DETAIL_CHARS: usize = 400;

const BAZEL_TIMEOUT: Duration = Duration::from_mins(30);

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("{RESOLVE_CODE}: build of {label} failed: {detail}")]
    BuildFailed { label: String, detail: String },
    #[error("{RESOLVE_CODE}: cquery for {label} failed: {detail}")]
    CqueryFailed { label: String, detail: String },
    #[error("{RESOLVE_CODE}: could not append {var} to {path}: {detail}")]
    EnvWrite {
        var: String,
        path: String,
        detail: String,
    },
    #[error("{RESOLVE_CODE}: bazel info {key} failed: {detail}")]
    InfoFailed { key: String, detail: String },
    #[error("{RESOLVE_CODE}: resolved {path} for {label}, but no file is there")]
    MissingArtifact { label: String, path: String },
    #[error("{RESOLVE_CODE}: cquery for {label} produced no artifact path")]
    NoArtifact { label: String },
    #[error("{RESOLVE_CODE}: {detail}")]
    Usage { detail: String },
}

impl From<ResolveError> for dx_error::DxError {
    #[inline]
    fn from(error: ResolveError) -> Self {
        let message = error.to_string();
        match error {
            ResolveError::Usage { .. } => Self::usage(message),
            ResolveError::BuildFailed { .. }
            | ResolveError::CqueryFailed { .. }
            | ResolveError::NoArtifact { .. }
            | ResolveError::InfoFailed { .. }
            | ResolveError::MissingArtifact { .. }
            | ResolveError::EnvWrite { .. } => Self::infra(message),
        }
    }
}

pub trait Bazel {
    fn build(&self, label: &str, args: &[String]) -> Result<(), ResolveError>;
    fn cquery_files(&self, label: &str, args: &[String]) -> Result<String, ResolveError>;
    fn execution_root(&self) -> Result<String, ResolveError>;
    fn output_base(&self) -> Result<String, ResolveError>;
}

#[derive(Debug)]
pub struct CommandBazel {
    pub bin: PathBuf,
    pub dir: PathBuf,
}

impl Bazel for CommandBazel {
    #[inline]
    fn build(&self, label: &str, args: &[String]) -> Result<(), ResolveError> {
        self.run(&["build", label], args)
            .map(drop)
            .map_err(|detail| ResolveError::BuildFailed {
                label: label.to_owned(),
                detail,
            })
    }

    #[inline]
    fn cquery_files(&self, label: &str, args: &[String]) -> Result<String, ResolveError> {
        self.run(&["cquery", "--output=files", label], args)
            .map_err(|detail| ResolveError::CqueryFailed {
                label: label.to_owned(),
                detail,
            })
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
        let value = self
            .run(&["info", key], &[])
            .map_err(failed)?
            .trim()
            .to_owned();
        if value.is_empty() {
            return Err(failed(format!("bazel info {key} printed nothing")));
        }
        Ok(value)
    }

    fn run(&self, words: &[&str], args: &[String]) -> Result<String, String> {
        let output = capture::run_captured_with(
            Command::new(&self.bin)
                .args(words)
                .args(args)
                .current_dir(&self.dir),
            None,
            BAZEL_TIMEOUT,
            RunOptions::default().with_foreground(),
        )
        .map_err(|error| run_detail(&self.bin, &error))?;
        if !output.success() {
            return Err(exit_detail(output.code, &output.stderr));
        }
        Ok(output.stdout_text())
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

#[inline]
pub fn first_line(stderr: &[u8]) -> Option<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(MAX_DETAIL_CHARS).collect())
}

#[must_use]
#[inline]
pub fn exit_detail(code: Option<i32>, stderr: &[u8]) -> String {
    let code = code.unwrap_or(-1i32);
    let text = plain_stderr(stderr);
    let error = text.lines().find(|line| line.starts_with("ERROR: "));
    match first_line(error.unwrap_or(&text).as_bytes()) {
        Some(line) => format!("exit {code}: {line}"),
        None => format!("exit {code}"),
    }
}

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

#[inline]
pub fn env_line(var: &str, path: &Path) -> Result<String, ResolveError> {
    validate_var(var)?;
    let Some(rendered) = path.to_str() else {
        return Err(ResolveError::Usage {
            detail: format!(
                "resolved path \"{}\" is not valid UTF-8",
                path.as_os_str().as_encoded_bytes().escape_ascii()
            ),
        });
    };
    if rendered.chars().any(char::is_control) {
        return Err(ResolveError::Usage {
            detail: format!("resolved path {rendered:?} cannot cross lines"),
        });
    }
    Ok(format!("{var}={rendered}\n"))
}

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

#[inline]
pub fn resolve(
    bazel: &dyn Bazel,
    label: &str,
    bazel_args: &[String],
) -> Result<PathBuf, ResolveError> {
    validate_label(label)?;
    let stdout = bazel.cquery_files(label, bazel_args)?;
    let rel = select_artifact(&stdout, label)?;
    let root = if rel.starts_with("external/") {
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
    let mut build_args = bazel_args.to_vec();
    build_args.push(dx_process::DOWNLOAD_TOPLEVEL_FLAG.to_owned());
    bazel.build(label, &build_args)?;
    let path = join_under(&root, &rel);
    if !path.is_file() {
        return Err(ResolveError::MissingArtifact {
            label: label.to_owned(),
            path: path.display().to_string(),
        });
    }
    Ok(path)
}
