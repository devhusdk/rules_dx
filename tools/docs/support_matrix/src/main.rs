use serde as _;
use serde_json as _;
use std::env;
use std::path::Path;
use std::process::ExitCode;
use yaml_serde as _;

use dx_atomic_fs::path_io::PathIoError;

use support_matrix::runfiles_source::RunfilesSource;
use support_matrix::{Source as _, SupportMatrixError, generate};

const FACTS: &str = "tools/docs/support_matrix/facts.json";

#[derive(Debug, thiserror::Error)]
enum UpdateError {
    #[error(transparent)]
    Io(#[from] PathIoError),
    #[error(transparent)]
    Matrix(#[from] SupportMatrixError),
    #[error("usage: support_matrix --matrix OUT (got {0:?})")]
    Usage(String),
}

fn write(workspace: &Path, path: &str, text: &str) -> Result<(), PathIoError> {
    let target = workspace.join(path);
    dx_atomic_fs::write_user_file(&target, text.as_bytes()).map_err(|source| PathIoError::Write {
        path: target,
        source,
    })
}

fn run() -> Result<ExitCode, UpdateError> {
    let mut args = env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let source = RunfilesSource::create()?;
    let facts = source.read(FACTS)?;
    let matrix = generate(&facts, &source)?;
    match mode.as_str() {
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
