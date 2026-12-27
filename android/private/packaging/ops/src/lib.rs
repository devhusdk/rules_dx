pub mod apk_set;
pub mod check;
pub mod run;
pub mod sign;
pub mod util;

use dx_error::tool::{report, usage};
use std::env;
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
        "apk-set" => (apk_set::PREFIX, apk_set::run(rest)),
        "check" => (check::PREFIX, check::run(rest)),
        "run" => (run::PREFIX, run::run(&run::System, rest)),
        "sign-apk" => (sign::PREFIX, sign::run_apk(rest)),
        "sign-aab" => (sign::PREFIX, sign::run_aab(rest)),
        _ => (
            "dx-android-ops",
            Err(usage(
                "usage: android_ops <apk-set|check|run|sign-apk|sign-aab> ...",
            )),
        ),
    };
    report(prefix, outcome)
}
