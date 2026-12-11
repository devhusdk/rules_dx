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
    stddev: String,
    unit: &'static str,
}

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
        json.push_str(row.unit);
        json.push_str("\",\"unit\":\"");
        json.push_str(row.unit);
        json.push_str("\",\"mean\":");
        json.push_str(&row.mean);
        json.push_str(",\"stddev\":");
        json.push_str(&row.stddev);
        json.push_str(",\"iterations\":");
        json.push_str(&row.iterations);
        json.push('}');
    }
    json.push_str("]}\n");
    (!rows.is_empty()).then_some(json)
}

fn picoseconds(text: &str, divisor: f64) -> Option<String> {
    all_digits(text)
        .then(|| text.parse::<f64>().ok())
        .flatten()
        .map(|value| format!("{:.3}", value / divisor))
}

fn parse_row(line: &str) -> Option<Row> {
    let (rest, stdev) = line.rsplit_once(',')?;
    let (name, mean) = rest.rsplit_once(',')?;
    let name = name.strip_prefix('"').unwrap_or(name);
    let name = name.strip_suffix('"').unwrap_or(name);
    Some(Row {
        iterations: "1".to_owned(),
        mean: picoseconds(mean, 1000.0)?,
        name: name.replace("\"\"", "\""),
        stddev: picoseconds(stdev, 2000.0)?,
        unit: "ns/op",
    })
}

fn parse(text: &str) -> Vec<Row> {
    text.lines().skip(1).filter_map(parse_row).collect()
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let (binary, rest) = args
        .split_first()
        .ok_or_else(|| (2, "usage: bench_run BINARY [ARGS...]".to_owned()))?;
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| (2, "TEST_UNDECLARED_OUTPUTS_DIR is not set".to_owned()))?;
    let csv = env::var_os("TEST_TMPDIR")
        .or_else(|| env::var_os("TMPDIR"))
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("bench.csv");
    let output = run_captured(
        Command::new(binary).arg("--csv").arg(&csv).args(rest),
        BENCH_TIMEOUT,
    )
    .map_err(|error| (127, format!("could not run {binary}: {error}")))?;
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    let stdout = output.stdout_text();
    let _shown: io::Result<()> = io::stdout().write_all(stdout.as_bytes());
    if !output.success() {
        return Err((failure_byte(output.shell_code()), String::new()));
    }
    let text = fs::read_to_string(&csv).unwrap_or_default();
    let json =
        render(&parse(&text)).ok_or_else(|| (1, "no benchmark results in the csv".to_owned()))?;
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
    fn renders_csv_rows_in_nanoseconds() {
        let text = "Name,Mean (ps),2*Stdev (ps)\nAll.sum,1500,2000\n\"All.sum, \"\"q\"\" \\\",12345,100\nnot a row\n";
        assert_eq!(
            render(&parse(text)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"All.sum ns/op\",\"unit\":\"ns/op\",\"mean\":1.500,\"stddev\":1.000,\"iterations\":1},{\"name\":\"All.sum, \\\"q\\\" \\\\ ns/op\",\"unit\":\"ns/op\",\"mean\":12.345,\"stddev\":0.050,\"iterations\":1}]}\n"
            )
        );
    }

    #[test]
    fn rejects_a_csv_without_rows() {
        assert!(render(&parse("Name,Mean (ps),2*Stdev (ps)\n")).is_none());
    }

    #[test]
    fn exit_codes_never_collapse_to_success() {
        assert_eq!(failure_byte(256), 1);
        assert_eq!(failure_byte(3), 3);
    }
}
