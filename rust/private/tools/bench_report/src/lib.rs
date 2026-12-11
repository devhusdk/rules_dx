#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_captured;
use serde::Serialize;
use serde::ser::{SerializeStruct as _, Serializer};

const BENCH_TIMEOUT: Duration = Duration::from_hours(2);

struct Document<'results> {
    results: Vec<Entry<'results>>,
    schema: &'static str,
}

struct Entry<'name> {
    iterations: u64,
    mean: f64,
    name: &'name str,
    stddev: f64,
    unit: &'static str,
}

struct Measurement {
    mean: f64,
    name: String,
    stddev: f64,
}

impl Serialize for Document<'_> {
    fn serialize<Ser>(&self, serializer: Ser) -> Result<Ser::Ok, Ser::Error>
    where
        Ser: Serializer,
    {
        let mut state = serializer.serialize_struct("Document", 2)?;
        state.serialize_field("schema", self.schema)?;
        state.serialize_field("results", &self.results)?;
        state.end()
    }
}

impl Serialize for Entry<'_> {
    fn serialize<Ser>(&self, serializer: Ser) -> Result<Ser::Ok, Ser::Error>
    where
        Ser: Serializer,
    {
        let mut state = serializer.serialize_struct("Entry", 5)?;
        state.serialize_field("name", self.name)?;
        state.serialize_field("unit", self.unit)?;
        state.serialize_field("mean", &self.mean)?;
        state.serialize_field("stddev", &self.stddev)?;
        state.serialize_field("iterations", &self.iterations)?;
        state.end()
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().replace(',', "").parse().ok()
}

fn parse_bencher(output: &str) -> Vec<Measurement> {
    output.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Measurement> {
    let trimmed = line.trim().strip_prefix("test ")?;
    let (name, timing) = trimmed.split_once(" ... bench:")?;
    let (mean, tail) = timing.trim().split_once(" ns/iter")?;
    let stddev = tail.trim().strip_prefix("(+/-")?.strip_suffix(')')?;
    Some(Measurement {
        mean: number(mean)?,
        name: name.trim().to_owned(),
        stddev: number(stddev)?,
    })
}

fn render(results: &[Measurement]) -> Result<String, String> {
    let document = Document {
        results: results
            .iter()
            .map(|measurement| Entry {
                iterations: 0,
                mean: measurement.mean,
                name: &measurement.name,
                stddev: measurement.stddev,
                unit: "ns/iter",
            })
            .collect(),
        schema: "dx-bench/v1",
    };
    let mut json = serde_json::to_string(&document)
        .map_err(|error| format!("could not encode dx-bench.json: {error}"))?;
    json.push('\n');
    Ok(json)
}

fn run(args: &[String]) -> Result<(), String> {
    let (binary, rest) = args
        .split_first()
        .ok_or("usage: bench_report BINARY [ARGS...]")?;
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(PathBuf::from)
        .ok_or("TEST_UNDECLARED_OUTPUTS_DIR is not set")?;
    let output = run_captured(
        Command::new(binary)
            .args(rest)
            .env("CRITERION_HOME", outputs.join("criterion")),
        BENCH_TIMEOUT,
    )
    .map_err(|error| format!("could not run {binary}: {error}"))?;
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    let stdout = output.stdout_text();
    let _shown: io::Result<()> = write!(io::stdout(), "{stdout}");
    if !output.success() {
        let status = output
            .code
            .map_or_else(|| "a signal".to_owned(), |code| format!("exit {code}"));
        return Err(format!("{binary} failed with {status}"));
    }
    let results = parse_bencher(&stdout);
    if results.is_empty() {
        return Err("the benchmark printed no bencher lines".to_owned());
    }
    fs::create_dir_all(&outputs).map_err(|error| error.to_string())?;
    fs::write(outputs.join("dx-bench.json"), render(&results)?)
        .map_err(|error| format!("could not write dx-bench.json: {error}"))
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "bench_report: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bencher_lines() {
        let text = "running 2 tests\ntest parse_small ... bench:         123 ns/iter (+/- 4)\ntest big ... bench:   1,234,567 ns/iter (+/- 8,901)\n\ntest result: ok.\n";
        let got = parse_bencher(text);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].name, "parse_small");
        assert_eq!(got[0].mean, 123.0f64);
        assert_eq!(got[0].stddev, 4.0f64);
        assert_eq!(got[1].mean, 1_234_567.0f64);
        assert_eq!(got[1].stddev, 8901.0f64);
    }

    #[test]
    fn ignores_other_lines() {
        assert!(parse_bencher("test a ... ok\nBenchmarking x\n").is_empty());
    }

    #[test]
    fn renders_the_v1_document() {
        let json = render(&[Measurement {
            mean: 1.5,
            name: "a\"b".into(),
            stddev: 0.0,
        }])
        .unwrap();
        assert_eq!(
            json,
            "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"a\\\"b\",\"unit\":\"ns/iter\",\"mean\":1.5,\"stddev\":0.0,\"iterations\":0}]}\n"
        );
    }

    #[test]
    fn escapes_quotes_and_control_characters_in_names() {
        let name = "q\"b\\s\nn\tt\u{1}c";
        let json = render(&[Measurement {
            mean: 2.0,
            name: name.into(),
            stddev: 1.0,
        }])
        .unwrap();
        assert!(json.contains(r#""name":"q\"b\\s\nn\tt\u0001c""#), "{json}");
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["results"][0]["name"], name);
    }
}
