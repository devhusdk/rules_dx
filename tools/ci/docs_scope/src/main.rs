//! Runs dx lint over the docs scope taken from the environment.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::env;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    if let Some(dir) = env::var_os("BUILD_WORKING_DIRECTORY")
        && let Err(error) = env::set_current_dir(&dir)
    {
        drop(writeln!(
            io::stderr(),
            "dx-ci: cannot enter {}: {error}",
            dir.display()
        ));
        return ExitCode::FAILURE;
    }
    let scope = env::var(docs_scope::SCOPE_ENV).unwrap_or_default();
    let mut config = Vec::new();
    for name in ["BAZEL_CONFIG", "BB_ARGS"] {
        let value = env::var(name).unwrap_or_default();
        config.extend(value.split_whitespace().map(str::to_owned));
    }
    let argv = match docs_scope::lint_argv(&scope, &config) {
        Ok(argv) => argv,
        Err(message) => {
            drop(writeln!(io::stderr(), "dx-ci: {message}"));
            return ExitCode::FAILURE;
        }
    };
    match Command::new("bazel").args(&argv).status() {
        Ok(status) => status.code().map_or(ExitCode::FAILURE, |code| {
            ExitCode::from(u8::try_from(code).unwrap_or(u8::MAX))
        }),
        Err(error) => {
            drop(writeln!(io::stderr(), "dx-ci: bazel cannot start: {error}"));
            ExitCode::FAILURE
        }
    }
}
