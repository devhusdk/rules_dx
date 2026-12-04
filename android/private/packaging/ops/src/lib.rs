//! Android packaging operations: adb, apk sets, package checks and signing.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

/// The adb subcommand.
pub mod adb;
/// The apk-set subcommand.
pub mod apk_set;
/// The check subcommand.
pub mod check;
/// The sign-apk and sign-aab subcommands.
pub mod sign;
/// Shared failure and process helpers.
pub mod util;

use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

/// Runs the subcommand named by the process arguments.
#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    ExitCode::from(run(&args))
}

/// Runs the subcommand named by the first argument and returns its exit code.
#[inline]
#[must_use]
pub fn run(args: &[String]) -> u8 {
    let (name, rest) = match args.split_first() {
        Some((name, rest)) => (name.as_str(), rest),
        None => ("", args),
    };
    let (prefix, outcome) = match name {
        "adb" => (adb::PREFIX, adb::run(rest)),
        "apk-set" => (apk_set::PREFIX, apk_set::run(rest)),
        "check" => (check::PREFIX, check::run(rest)),
        "sign-apk" => (sign::PREFIX, sign::run_apk(rest)),
        "sign-aab" => (sign::PREFIX, sign::run_aab(rest)),
        _ => (
            "dx-android-ops",
            Err(util::usage(
                "usage: android_ops <adb|apk-set|check|sign-apk|sign-aab> ...",
            )),
        ),
    };
    match outcome {
        Ok(code) => code,
        Err(failure) => {
            drop(writeln!(io::stderr(), "{prefix}: {}", failure.message));
            failure.code
        }
    }
}
