#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

pub mod adb;
pub mod apk_set;
pub mod check;
pub mod sign;
pub mod util;

use std::env;
use std::io::{self, Write as _};
use std::process::ExitCode;

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    ExitCode::from(run(&args))
}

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
