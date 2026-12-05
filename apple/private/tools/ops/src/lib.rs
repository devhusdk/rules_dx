//! The ops crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

extern crate alloc;

/// The app check module.
pub mod app_check;
/// The codesign module.
pub mod codesign;
/// The export module.
pub mod export;
/// The library check module.
pub mod library_check;
/// The notarize module.
pub mod notarize;
/// The run macos module.
pub mod run_macos;
/// The signing module.
pub mod signing;
/// The simctl module.
pub mod simctl;
/// The swift module.
pub mod swift;
/// The test sim module.
pub mod test_sim;
/// The util module.
pub mod util;
/// The xcframework check module.
pub mod xcframework_check;
/// The xcode module.
pub mod xcode;

use std::env;
use std::io::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use util::{Failure, Outcome, System, process_env};
use xcode::Tools;

fn report(prefix: &str, outcome: Outcome) -> u8 {
    match outcome {
        Ok(code) => code,
        Err(Failure { code, message }) => {
            eprintln!("{prefix}: {message}");
            code
        }
    }
}

/// Implements main.
#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    ExitCode::from(run(&args))
}

/// Implements run.
#[inline]
pub fn run(args: &[String]) -> u8 {
    let (name, rest) = match args.split_first() {
        Some((name, rest)) => (name.as_str(), rest),
        None => ("", args),
    };
    match name {
        "simctl" => report(
            simctl::PREFIX,
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                let tools = Tools {
                    developer_dir: Some(developer_dir),
                    runner: &System,
                };
                simctl::run(&tools, rest, &process_env)
            }),
        ),
        "swift" | "llvm-cov" | "llvm-profdata" => report(
            swift::PREFIX,
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                let tools = Tools {
                    developer_dir: Some(developer_dir),
                    runner: &System,
                };
                swift::run(&tools, name, rest)
            }),
        ),
        "export" | "codesign" | "notarize" => report(
            match name {
                "export" => export::PREFIX,
                "codesign" => codesign::PREFIX,
                _ => notarize::PREFIX,
            },
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                let tools = Tools {
                    developer_dir: Some(developer_dir),
                    runner: &System,
                };
                match name {
                    "export" => export::run(&tools, rest, &process_env),
                    "codesign" => codesign::run(&tools, rest, &process_env),
                    _ => notarize::run(&tools, rest, &process_env),
                }
            }),
        ),
        "run-macos-app" => {
            let tools = Tools {
                developer_dir: None,
                runner: &System,
            };
            report(
                run_macos::PREFIX,
                run_macos::run(&tools, rest, &process_env),
            )
        }
        "library-check" => {
            let tools = Tools {
                developer_dir: process_env("DEVELOPER_DIR").map(PathBuf::from),
                runner: &System,
            };
            report(
                rest.first().map_or("library-check", String::as_str),
                library_check::run(&tools, rest),
            )
        }
        "macos-app-check" => {
            let tools = Tools {
                developer_dir: process_env("DEVELOPER_DIR").map(PathBuf::from),
                runner: &System,
            };
            report(app_check::PREFIX, app_check::run(&tools, rest))
        }
        "create-test-simulator" => create_test_simulator(),
        "delete-test-simulator" => delete_test_simulator(),
        "xcframework-check" => {
            let tools = Tools {
                developer_dir: process_env("DEVELOPER_DIR").map(PathBuf::from),
                runner: &System,
            };
            report(
                xcframework_check::PREFIX,
                xcframework_check::run(&tools, rest),
            )
        }
        _ => report(
            "dx-apple-ops",
            Err(util::usage(
                "usage: apple_ops <simctl|swift|run-macos-app|export|codesign|notarize|library-check|macos-app-check|xcframework-check|create-test-simulator|delete-test-simulator> ...",
            )),
        ),
    }
}

#[expect(unsafe_code, reason = "getpgrp has no safe std API")]
fn own_group() -> i32 {
    // SAFETY: getpgrp has no arguments and cannot fail.
    unsafe { libc::getpgrp() }
}

#[expect(unsafe_code, reason = "kill has no safe std API")]
fn group_alive(group: i32) -> bool {
    // SAFETY: kill with signal 0 only checks that the group exists.
    let rc = unsafe { libc::kill(-group, 0) };
    rc == 0 || Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn create_test_simulator() -> u8 {
    report(
        test_sim::PREFIX,
        xcode::for_test_runner(&process_env).and_then(|developer_dir| {
            let tools = Tools {
                developer_dir: Some(developer_dir),
                runner: &System,
            };
            let udid = test_sim::create(&tools, &process_env, own_group(), &group_alive)?;
            println!("{udid}");
            Ok(0)
        }),
    )
}

fn delete_test_simulator() -> u8 {
    report(
        test_sim::PREFIX,
        xcode::for_test_runner(&process_env).and_then(|developer_dir| {
            let tools = Tools {
                developer_dir: Some(developer_dir),
                runner: &System,
            };
            test_sim::delete(&tools, &process_env)
        }),
    )
}
