use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::iter;
use std::path::PathBuf;
use std::process::ExitCode;

use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};

const RUNFILES_VARS: [&str; 3] = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE", "JAVA_RUNFILES"];

fn warn(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "repin_all: {message}");
}

fn main() -> ExitCode {
    let Some(workspace) = env::var_os("BUILD_WORKSPACE_DIRECTORY").filter(|dir| !dir.is_empty())
    else {
        warn("BUILD_WORKSPACE_DIRECTORY is unset; run it with `bazel run //tools/repin_all`");
        return ExitCode::from(2u8);
    };
    let Some(dx) = resolve_dx() else {
        warn("cannot locate dx in runfiles; run it with `bazel run //tools/repin_all`");
        return ExitCode::from(2u8);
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
    let vars = env::vars_os()
        .filter(|(key, _)| !RUNFILES_VARS.iter().any(|name| key == *name))
        .collect();
    let spec = StreamSpec::new(
        iter::once(dx.clone().into_os_string())
            .chain(args)
            .collect(),
        PathBuf::from(workspace),
        EnvPolicy::Controlled { vars },
        lifecycle::stream_group(),
    );
    let code = match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(StreamOutcome::Exited(exit)) => exit.code().unwrap_or(1i32),
        Ok(_) => 1i32,
        Err(error) => {
            warn(&format!("cannot run {}: {error}", dx.display()));
            1i32
        }
    };
    ExitCode::from(u8::try_from(code).unwrap_or(1u8))
}

fn open_runfiles() -> io::Result<dx_path::Resolver> {
    let resolved = dx_path::Resolver::for_environment();
    if env::var_os("RUNFILES_MANIFEST_FILE").is_some_and(|value| !value.is_empty()) {
        return resolved;
    }
    resolved.or_else(|error| {
        env::current_exe()
            .and_then(|exe| dx_path::Resolver::for_executable(&exe))
            .map_err(|_unlocated| error)
    })
}

fn resolve_dx() -> Option<PathBuf> {
    let rel = env::var("DX_REPIN_DX").ok().filter(|rel| !rel.is_empty())?;
    let resolver = open_runfiles().ok()?;
    resolver.lookup(&rel).ok().filter(|path| path.exists())
}

fn names_output_base(args: &[OsString]) -> bool {
    let mut previous_is_flag = false;
    for arg in args {
        let text = arg.to_string_lossy();
        let named = text.strip_prefix("--bazel-startup-option=").map_or_else(
            || previous_is_flag && text.contains("output_base"),
            |value| value.contains("output_base"),
        );
        if named {
            return true;
        }
        previous_is_flag = text == "--bazel-startup-option";
    }
    false
}
