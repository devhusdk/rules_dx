use std::env;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

use dx_process_core::lifecycle;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(message) => {
            drop(writeln!(io::stderr(), "dx-ci: {message}"));
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY") {
        env::set_current_dir(&dir)
            .map_err(|error| format!("cannot enter {}: {error}", dir.display()))?;
    }
    let scope = env::var(docs_scope::SCOPE_ENV).unwrap_or_default();
    let mut config = Vec::new();
    for name in ["BAZEL_CONFIG", "BB_ARGS"] {
        let value = env::var(name).unwrap_or_default();
        config.extend(value.split_whitespace().map(str::to_owned));
    }
    let argv = docs_scope::lint_argv(&scope, &config)?;
    let exit = lifecycle::run_command_streamed(Command::new("bazel").args(argv))
        .map_err(|error| format!("bazel cannot start: {error}"))?;
    Ok(exit.code().map_or(ExitCode::FAILURE, |code| {
        ExitCode::from(u8::try_from(code).unwrap_or(u8::MAX))
    }))
}
