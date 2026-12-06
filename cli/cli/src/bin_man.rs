//! Cli crate.
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use dx_error::DxError;
use dx_plan::args;
use std::env;
use std::fs;
use std::fs::File;

// LCOV_EXCL_START - reason: thin man shim, issue: 1055
fn main() -> ExitCode {
    dx_output::init_diagnostics(false);
    match run(env::args_os().nth(1).map(PathBuf::from)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            error.into()
        }
    }
}
// LCOV_EXCL_STOP - reason: end thin man shim, issue: 1055

fn run(requested: Option<PathBuf>) -> Result<(), DxError> {
    let out = requested.ok_or_else(|| DxError::usage("usage: dx_man <output-file>"))?;
    let buffer = args::man_page()
        .map_err(|error| DxError::failure(format!("dx_man: render failed: {error}")))?;
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| {
            DxError::from_io(
                format!("dx_man: cannot create {}: {error}", parent.display()),
                &error,
            )
        })?;
    }
    let mut file = File::create(&out).map_err(|error| {
        DxError::from_io(
            format!("dx_man: cannot write {}: {error}", out.display()),
            &error,
        )
    })?;
    file.write_all(&buffer).map_err(|error| {
        DxError::from_io(
            format!("dx_man: cannot write {}: {error}", out.display()),
            &error,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_error::ErrorKind;
    use std::env;
    use std::fs;
    use std::process;

    #[test]
    fn missing_output_is_usage() {
        let error = run(None).expect_err("usage");
        assert_eq!(error.kind(), ErrorKind::Usage);
    }

    #[test]
    fn unwritable_output_is_infra() {
        let dir = env::temp_dir().join(format!("dx_man_{}", process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let error = run(Some(dir.clone())).expect_err("directory is not a file");
        fs::remove_dir_all(&dir).expect("cleanup");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.kind().exit_code(), 3i32);
    }
}
