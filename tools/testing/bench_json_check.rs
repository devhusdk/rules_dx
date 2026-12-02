use serde::Deserialize;
use std::process::ExitCode;

#[derive(Deserialize)]
struct Measurement {
    name: String,
}

#[derive(Deserialize)]
struct BenchFile {
    schema: String,
    results: Vec<Measurement>,
}

fn check(path: &str, wanted: &[String]) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path} was not written: {e}"))?;
    let file: BenchFile = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    if file.schema != "dx-bench/v1" {
        return Err(format!("{path}: schema is {}", file.schema));
    }
    for name in wanted {
        if !file.results.iter().any(|m| &m.name == name) {
            return Err(format!("{path}: no result named {name}"));
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((path, wanted)) = args.split_first() else {
        eprintln!("usage: bench_json_check <dx-bench.json> <result name>...");
        return ExitCode::from(2);
    };
    match check(path, wanted) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
