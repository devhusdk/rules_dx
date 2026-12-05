//! The crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::error;
use core::fmt;
use serde as _;
use serde_json as _;
use std::env;
use std::path::Path;
use std::process::ExitCode;
use yaml_serde as _;

use dx_atomic_fs::path_io::{self, PathIoError};

use support_matrix::runfiles_source::RunfilesSource;
use support_matrix::{
    Facts, Source as _, SupportMatrixError, UNSUPPORTED_PATH, UPDATE_COMMAND, generate,
    parse_facts, unsupported_json,
};

const FACTS: &str = "tools/docs/support_matrix/facts.json";

#[derive(Debug)]
enum UpdateError {
    Io(PathIoError),
    Matrix(SupportMatrixError),
    NoWorkspace,
    Unlisted(Vec<String>),
    Usage(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Matrix(ref source) => source.fmt(f),
            Self::Io(ref source) => source.fmt(f),
            Self::NoWorkspace => write!(f, "--write needs `{UPDATE_COMMAND}`"),
            Self::Unlisted(ref dirs) => write!(
                f,
                "top-level dirs {dirs:?} are neither rows nor NOT_LANGUAGES in tools/docs/support_matrix/languages.bzl"
            ),
            Self::Usage(ref got) => write!(
                f,
                "usage: support_matrix --write | --matrix OUT (got {got:?})"
            ),
        }
    }
}

impl error::Error for UpdateError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Matrix(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::NoWorkspace | Self::Unlisted(_) | Self::Usage(_) => None,
        }
    }
}

impl From<SupportMatrixError> for UpdateError {
    fn from(source: SupportMatrixError) -> Self {
        Self::Matrix(source)
    }
}

impl From<PathIoError> for UpdateError {
    fn from(source: PathIoError) -> Self {
        Self::Io(source)
    }
}

fn write(workspace: &Path, path: &str, text: &str) -> Result<(), PathIoError> {
    let target = workspace.join(path);
    dx_atomic_fs::write_atomic(&target, text.as_bytes()).map_err(|source| PathIoError::Write {
        path: target,
        source,
    })
}

fn unlisted_dirs(workspace: &Path, facts: &Facts) -> Result<Vec<String>, PathIoError> {
    let mut out = Vec::new();
    for path in path_io::read_dir(workspace)? {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !path.is_dir() || name.starts_with('.') || name.starts_with("bazel-") {
            continue;
        }
        let listed =
            facts.rows.iter().any(|row| row.name == name) || facts.not_languages.contains(&name);
        if !listed {
            out.push(name);
        }
    }
    Ok(out)
}

fn run() -> Result<ExitCode, UpdateError> {
    let mut args = env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let source = RunfilesSource::create()?;
    let facts = source.read(FACTS)?;
    let matrix = generate(&facts, &source)?;
    match mode.as_str() {
        "--write" => {
            let Ok(workspace_dir) = env::var("BUILD_WORKSPACE_DIRECTORY") else {
                return Err(UpdateError::NoWorkspace);
            };
            let workspace = Path::new(&workspace_dir);
            let parsed = parse_facts(&facts)?;
            let unlisted = unlisted_dirs(workspace, &parsed)?;
            if !unlisted.is_empty() {
                return Err(UpdateError::Unlisted(unlisted));
            }
            write(workspace, UNSUPPORTED_PATH, &unsupported_json(&parsed))?;
            Ok(ExitCode::SUCCESS)
        }
        "--matrix" => {
            let out = args
                .next()
                .ok_or_else(|| UpdateError::Usage(mode.clone()))?;
            write(Path::new("."), &out, &matrix)?;
            Ok(ExitCode::SUCCESS)
        }
        other => Err(UpdateError::Usage(other.to_owned())),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("support_matrix: {error}");
            ExitCode::FAILURE
        }
    }
}
