use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::iter;
use std::process::ExitCode;

use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};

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
    let cwd = match env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "dx-ci: no working directory: {error}"
            ));
            return ExitCode::FAILURE;
        }
    };
    let spec = StreamSpec::new(
        iter::once(OsString::from("bazel"))
            .chain(argv.into_iter().map(OsString::from))
            .collect(),
        cwd,
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(outcome) => {
            let code = if let StreamOutcome::Exited(exit) = outcome {
                exit.code()
            } else {
                None
            };
            code.map_or(ExitCode::FAILURE, |code| {
                ExitCode::from(u8::try_from(code).unwrap_or(u8::MAX))
            })
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "dx-ci: bazel cannot start: {error}"));
            ExitCode::FAILURE
        }
    }
}
