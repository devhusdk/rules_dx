use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_captured;

const BENCH_TIMEOUT: Duration = Duration::from_hours(2);

struct Row {
    iterations: String,
    mean: String,
    name: String,
    unit: String,
}

const UNITS: [&str; 3] = ["ns/op", "B/op", "allocs/op"];

fn quoted(text: &str, out: &mut String) {
    for ch in text.chars() {
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
}

fn failure_byte(code: i32) -> u8 {
    u8::try_from(code & 0xff).unwrap_or(1).max(1)
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn render(rows: &[Row]) -> Option<String> {
    let mut json = String::from("{\"schema\":\"dx-bench/v1\",\"results\":[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push_str("{\"name\":\"");
        quoted(&row.name, &mut json);
        json.push(' ');
        json.push_str(&row.unit);
        json.push_str("\",\"unit\":\"");
        json.push_str(&row.unit);
        json.push_str("\",\"mean\":");
        json.push_str(&row.mean);
        json.push_str(",\"stddev\":");
        json.push('0');
        json.push_str(",\"iterations\":");
        json.push_str(&row.iterations);
        json.push('}');
    }
    json.push_str("]}\n");
    (!rows.is_empty()).then_some(json)
}

fn strip_procs(name: &str) -> &str {
    match name.rsplit_once('-') {
        Some((head, tail)) if all_digits(tail) => head,
        _ => name,
    }
}

fn parse(text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [name, iterations, rest @ ..] = fields.as_slice() else {
            continue;
        };
        if !name.starts_with("Benchmark") || fields.len() < 4 || !all_digits(iterations) {
            continue;
        }
        let name = strip_procs(name);
        for pair in rest.chunks(2) {
            let &[value, unit] = pair else {
                continue;
            };
            if UNITS.contains(&unit) {
                rows.push(Row {
                    iterations: (*iterations).to_owned(),
                    mean: value.to_owned(),
                    name: name.to_owned(),
                    unit: unit.to_owned(),
                });
            }
        }
    }
    rows
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let (binary, rest) = args
        .split_first()
        .ok_or_else(|| (2, "usage: bench_run BINARY [ARGS...]".to_owned()))?;
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| (2, "TEST_UNDECLARED_OUTPUTS_DIR is not set".to_owned()))?;
    let output = run_captured(Command::new(binary).args(rest), BENCH_TIMEOUT)
        .map_err(|error| (127, format!("could not run {binary}: {error}")))?;
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    let stdout = output.stdout_text();
    let _shown: io::Result<()> = io::stdout().write_all(stdout.as_bytes());
    if !output.success() {
        return Err((failure_byte(output.shell_code()), String::new()));
    }
    let json = render(&parse(&stdout))
        .ok_or_else(|| (1, "no benchmark results in the test output".to_owned()))?;
    fs::create_dir_all(&outputs).map_err(|error| (1, error.to_string()))?;
    fs::write(outputs.join("dx-bench.json"), json)
        .map_err(|error| (1, format!("could not write dx-bench.json: {error}")))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            if !message.is_empty() {
                let _ignored: io::Result<()> = writeln!(io::stderr(), "bench_run: {message}");
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_every_known_unit_of_a_row() {
        let text = "goos: linux\nBenchmarkParse-8   10   12.5 ns/op   8 B/op   1 allocs/op\nBenchmarkOdd-2 5 1 MB/s 3 ns/op\nPASS\n";
        assert_eq!(
            render(&parse(text)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"BenchmarkParse ns/op\",\"unit\":\"ns/op\",\"mean\":12.5,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkParse B/op\",\"unit\":\"B/op\",\"mean\":8,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkParse allocs/op\",\"unit\":\"allocs/op\",\"mean\":1,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkOdd ns/op\",\"unit\":\"ns/op\",\"mean\":3,\"stddev\":0,\"iterations\":5}]}\n"
            )
        );
    }

    #[test]
    fn quotes_names_and_rejects_output_without_rows() {
        let rows = parse("BenchmarkQ/a\"b\\c 1 2 ns/op\n");
        assert!(render(&rows).is_some_and(|json| json.contains("BenchmarkQ/a\\\"b\\\\c ns/op")));
        assert!(render(&parse("Benchmark 1 2\nBenchmarkX x 1 ns/op\n")).is_none());
    }

    #[test]
    fn exit_codes_never_collapse_to_success() {
        assert_eq!(failure_byte(256), 1);
        assert_eq!(failure_byte(3), 3);
    }
}
