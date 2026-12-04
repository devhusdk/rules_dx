//! Test probe that stands in for Bazel in nested-run tests.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::env;
use std::fs::OpenOptions;
use std::io::{self, Read as _, Write as _};
use std::process::ExitCode;

fn code(arg: Option<&String>) -> ExitCode {
    ExitCode::from(arg.and_then(|code| code.parse::<u8>().ok()).unwrap_or(0))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let me = env::current_exe().map_err(|error| format!("current_exe: {error}"))?;
    if me.file_stem().is_some_and(|stem| stem == "real-bazel") {
        let log = me.with_extension("log");
        let cwd = env::current_dir().map_err(|error| format!("cwd: {error}"))?;
        let line = format!(
            "{}|{}|{}\n",
            cwd.display(),
            env::var("TEST_TMPDIR").unwrap_or_else(|_| "unset".to_owned()),
            args.join(" ")
        );
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(|error| format!("record call: {error}"))?;
        return Ok(ExitCode::SUCCESS);
    }
    match args.first().map(String::as_str) {
        None => {
            let mut out = io::stdout().lock();
            for (key, value) in env::vars() {
                writeln!(out, "{key}={value}").map_err(|error| format!("env: {error}"))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("hold") => {
            let mut out = io::stdout().lock();
            writeln!(out, "held")
                .and_then(|()| out.flush())
                .map_err(|error| format!("hold: {error}"))?;
            drop(out);
            let _bytes = io::stdin()
                .read_to_end(&mut Vec::new())
                .map_err(|error| format!("hold: {error}"))?;
            Ok(ExitCode::SUCCESS)
        }
        Some("emit") => {
            writeln!(
                io::stderr(),
                "{}",
                args.get(1).map_or("", String::as_str)
            )
            .map_err(|error| format!("emit: {error}"))?;
            Ok(code(args.get(2)))
        }
        Some("echo") => {
            let mut out = io::stdout().lock();
            for input in io::stdin().lines() {
                let text = input.map_err(|error| format!("echo: {error}"))?;
                writeln!(out, "{text}")
                    .and_then(|()| out.flush())
                    .map_err(|error| format!("echo: {error}"))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("exit") => Ok(code(args.get(1))),
        Some(other) => {
            writeln!(io::stderr(), "nested probe: unknown mode {other}")
                .map_err(|error| format!("unknown mode: {error}"))?;
            Ok(ExitCode::from(2))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    run(&args).unwrap_or_else(|error| {
        drop(writeln!(io::stderr(), "nested probe: {error}"));
        ExitCode::FAILURE
    })
}
