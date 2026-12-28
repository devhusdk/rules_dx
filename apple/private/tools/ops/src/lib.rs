extern crate alloc;

pub mod app_check;
pub mod codesign;
pub mod export;
pub mod library_check;
pub mod notarize;
pub mod run_macos;
pub mod signing;
pub mod sim_lock;
pub mod simctl;
pub mod spawn;
pub mod swift;
pub mod test_sim;
pub mod util;
pub mod xcframework_check;
pub mod xcode;

use dx_error::tool::{report, usage};
use dx_os_sys::signals;
use dx_os_sys_core::fs::inherited;
use dx_os_sys_core::process::{Presence, own_group, probe};
use dx_path_resolve::launched_test_binary;
use std::env;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use util::{System, process_env};
use xcode::Tools;

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    ExitCode::from(run(&args))
}

extern "C" fn record_stop(signo: i32) {
    dx_process_core::record_interrupt(signo);
}

#[inline]
pub fn record_stops() -> io::Result<()> {
    // SAFETY: record_stop only calls record_interrupt, which stores an atomic and writes to a nonblocking pipe.
    unsafe { signals::handle_stops(record_stop) }
}

#[inline]
pub fn run(args: &[String]) -> u8 {
    let (name, rest) = match args.split_first() {
        Some((name, rest)) => (name.as_str(), rest),
        None => ("", args),
    };
    match name {
        "simctl" => report(
            simctl::PREFIX,
            simctl::cli(rest).and_then(|parsed| {
                let Some(cli) = parsed else {
                    return Ok(0);
                };
                let tools = Tools {
                    developer_dir: Some(xcode::for_launcher(&process_env)?),
                    runner: &System,
                };
                simctl::run(&tools, &cli, &process_env)
            }),
        ),
        "spawn-test" => report(
            spawn::PREFIX,
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                let tools = Tools {
                    developer_dir: Some(developer_dir),
                    runner: &System,
                };
                let binary = launched_test_binary().map_err(usage)?;
                let directory = env::current_dir().map_err(|error| {
                    usage(format!("cannot read the working directory: {error}"))
                })?;
                spawn::run(&tools, &binary, &directory, rest, env::vars_os())
            }),
        ),
        "xcrun" => report(
            swift::PREFIX,
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                let tools = Tools {
                    developer_dir: Some(developer_dir),
                    runner: &System,
                };
                swift::run(&tools, rest)
            }),
        ),
        "export" | "codesign" | "notarize" => report(
            match name {
                "export" => export::PREFIX,
                "codesign" => codesign::PREFIX,
                _ => notarize::PREFIX,
            },
            xcode::for_launcher(&process_env).and_then(|developer_dir| {
                record_stops()
                    .map_err(|error| usage(format!("cannot handle stop signals: {error}")))?;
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
        "claim-test-simulator" => claim_test_simulator(rest),
        "create-test-simulator" => create_test_simulator(),
        "delete-test-simulator" => delete_test_simulator(),
        "release-test-simulator" => release_test_simulator(),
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
            Err(usage(
                "usage: apple_ops <simctl|spawn-test|xcrun|run-macos-app|export|codesign|notarize|library-check|macos-app-check|xcframework-check|claim-test-simulator|create-test-simulator|delete-test-simulator|release-test-simulator> ...",
            )),
        ),
    }
}

fn group_alive(group: i32) -> bool {
    matches!(
        probe(group.saturating_neg()),
        Presence::Reachable | Presence::NotPermitted
    )
}

fn claim_test_simulator(args: &[String]) -> u8 {
    report(
        test_sim::PREFIX,
        xcode::for_test_runner(&process_env).and_then(|developer_dir| {
            let tools = Tools {
                developer_dir: Some(developer_dir),
                runner: &System,
            };
            match args {
                [] => println!(
                    "{}",
                    test_sim::claim(&tools, &process_env, inherited(test_sim::LOCK_DESCRIPTOR))?
                ),
                [flag] if flag == "--lock-file" => {
                    println!("{}", test_sim::lock_file(&tools, &process_env)?.display());
                }
                _ => {
                    return Err(usage("usage: apple_ops claim-test-simulator [--lock-file]"));
                }
            }
            Ok(0)
        }),
    )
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

fn release_test_simulator() -> u8 {
    report(
        test_sim::PREFIX,
        xcode::for_test_runner(&process_env).and_then(|developer_dir| {
            let tools = Tools {
                developer_dir: Some(developer_dir),
                runner: &System,
            };
            test_sim::release(&tools, &process_env)
        }),
    )
}
