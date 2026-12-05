//! Bench json check.
use serde::Deserialize;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

#[derive(Deserialize)]
struct Measurement {
    name: String,
}

#[derive(Deserialize)]
struct BenchFile {
    results: Vec<Measurement>,
    schema: String,
}

fn check(path: &str, wanted: &[String]) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|err| format!("{path} was not written: {err}"))?;
    let file: BenchFile = serde_json::from_str(&text).map_err(|err| format!("{path}: {err}"))?;
    if file.schema != "dx-bench/v1" {
        return Err(format!("{path}: schema is {}", file.schema));
    }
    for name in wanted {
        if !file.results.iter().any(|item| &item.name == name) {
            return Err(format!("{path}: no result named {name}"));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((path, wanted)) = args.split_first() else {
        drop(writeln!(
            io::stderr(),
            "usage: bench_json_check <dx-bench.json> <result name>..."
        ));
        return ExitCode::from(2);
    };
    match check(path, wanted) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            ExitCode::FAILURE
        }
    }
}
