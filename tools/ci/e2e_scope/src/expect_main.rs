//! Runs Bazel in a consumer e2e workspace and checks that it fails or warns as expected.
#![expect(
    clippy::disallowed_methods,
    reason = "runs the local Bazel client, which exits on its own"
)]

use std::env;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use e2e_scope::expect::{Expectation, judge};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let (Some(mode), Some(needle), Some(dir)) = (args.next(), args.next(), args.next()) else {
        drop(writeln!(
            io::stderr(),
            "usage: e2e_expect_bin <fails|warns-once> <text> <workspace> <bazel args...>"
        ));
        return ExitCode::from(2);
    };
    let expectation = match Expectation::parse(&mode) {
        Ok(expectation) => expectation,
        Err(message) => {
            drop(writeln!(io::stderr(), "e2e-expect: {message}"));
            return ExitCode::from(2);
        }
    };
    let workspace = env::var_os("BUILD_WORKING_DIRECTORY")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(&dir);
    let mut bazel_args: Vec<String> = args.collect();
    for name in ["BAZEL_CONFIG", "BB_ARGS"] {
        let value = env::var(name).unwrap_or_default();
        bazel_args.extend(value.split_whitespace().map(str::to_owned));
    }
    if expectation == Expectation::WarnsOnce {
        // The module extension's warning prints only when it is evaluated. A server that
        // already evaluated it (the `dx generate` run before us) would stay silent.
        match Command::new("bazel")
            .arg("shutdown")
            .current_dir(&workspace)
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => {
                drop(writeln!(
                    io::stderr(),
                    "e2e-expect: bazel shutdown failed: {status}"
                ));
                return ExitCode::FAILURE;
            }
            Err(error) => {
                drop(writeln!(
                    io::stderr(),
                    "e2e-expect: bazel cannot start: {error}"
                ));
                return ExitCode::FAILURE;
            }
        }
    }
    let run = match Command::new("bazel")
        .args(&bazel_args)
        .current_dir(&workspace)
        .output()
    {
        Ok(run) => run,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "e2e-expect: bazel cannot start: {error}"
            ));
            return ExitCode::FAILURE;
        }
    };
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    match judge(expectation, run.status.success(), &needle, &output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            drop(writeln!(
                io::stderr(),
                "e2e-expect: {dir}: {message}\n{output}"
            ));
            ExitCode::FAILURE
        }
    }
}
