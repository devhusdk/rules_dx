//! Runs `dx update` from the workspace root with the shared output base.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use runfiles::Runfiles;

fn warn(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "repin_all: {message}");
}

fn main() -> ExitCode {
    let Some(workspace) =
        env::var_os("BUILD_WORKSPACE_DIRECTORY").filter(|dir| !dir.is_empty())
    else {
        warn("BUILD_WORKSPACE_DIRECTORY is unset; run it with `bazel run //tools/repin_all`");
        return ExitCode::from(2_u8);
    };
    let Some(dx) = resolve_dx() else {
        warn("cannot locate dx in runfiles; run it with `bazel run //tools/repin_all`");
        return ExitCode::from(2_u8);
    };
    let user_args: Vec<OsString> = env::args_os().skip(1).collect();
    let mut args: Vec<OsString> = vec![OsString::from("update")];
    if !names_output_base(&user_args)
        && let Some(output_base) = dx_process::run_output_base()
    {
        let mut option = OsString::from("--bazel-startup-option=--output_base=");
        option.push(output_base);
        args.push(option);
    }
    args.extend(user_args);
    let status = Command::new(&dx)
        .args(&args)
        .current_dir(&workspace)
        .env_remove("RUNFILES_DIR")
        .env_remove("RUNFILES_MANIFEST_FILE")
        .env_remove("JAVA_RUNFILES")
        .status();
    let code = match status {
        Ok(done) => done.code().unwrap_or(1_i32),
        Err(error) => {
            warn(&format!("cannot run {}: {error}", dx.display()));
            1_i32
        }
    };
    ExitCode::from(u8::try_from(code).unwrap_or(1_u8))
}

fn resolve_dx() -> Option<PathBuf> {
    let rel = env::var("DX_REPIN_DX")
        .ok()
        .filter(|rel| !rel.is_empty())?;
    let runfiles = Runfiles::create().ok()?;
    runfiles.rlocation(rel).filter(|path| path.exists())
}

fn names_output_base(args: &[OsString]) -> bool {
    let mut previous_is_flag = false;
    for arg in args {
        let text = arg.to_string_lossy();
        let named = match text.strip_prefix("--bazel-startup-option=") {
            Some(value) => value.contains("output_base"),
            None => previous_is_flag && text.contains("output_base"),
        };
        if named {
            return true;
        }
        previous_is_flag = text == "--bazel-startup-option";
    }
    false
}
