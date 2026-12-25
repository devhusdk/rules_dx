use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use dx_error::DxError;
use dx_plan::args;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::fs::File;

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

fn run(requested: Option<PathBuf>) -> Result<(), DxError> {
    let out = requested.ok_or_else(|| DxError::usage("usage: dx_man <output-file>"))?;
    let buffer = match out.file_name().and_then(OsStr::to_str) {
        Some("command-flags.md") => args::command_reference().into_bytes(),
        Some("error-codes.md") => args::error_code_reference().into_bytes(),
        _ => args::man_page()
            .map_err(|error| DxError::failure(format!("dx_man: render failed: {error}")))?,
    };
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

    #[test]
    fn missing_output_is_usage() {
        let error = run(None).expect_err("usage");
        assert_eq!(error.kind(), ErrorKind::Usage);
    }

    #[test]
    fn the_page_lands_in_a_new_directory() {
        let dir = dx_test_scratch::tempdir("dx_man");
        let out = dir.path().join("man").join("dx.1");
        run(Some(out.clone())).expect("write the page");
        assert_eq!(
            fs::read(&out).expect("read the page"),
            args::man_page().expect("render the page")
        );
    }

    #[test]
    fn the_output_name_selects_the_markdown_page() {
        let dir = dx_test_scratch::tempdir("dx_man");
        for (name, page) in [
            ("command-flags.md", args::command_reference()),
            ("error-codes.md", args::error_code_reference()),
        ] {
            let out = dir.path().join(name);
            run(Some(out.clone())).expect("write the page");
            assert_eq!(fs::read_to_string(&out).expect("read the page"), page);
        }
    }

    #[test]
    fn unwritable_output_is_infra() {
        let dir = dx_test_scratch::tempdir("dx_man");
        let error = run(Some(dir.path().to_path_buf())).expect_err("directory is not a file");
        assert_eq!(error.kind(), ErrorKind::Infra);
        assert_eq!(error.kind().exit_code(), 36i32);
    }
}
