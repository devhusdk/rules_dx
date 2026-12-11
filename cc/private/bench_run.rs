use core::time::Duration;
use std::env;
use std::fmt::Write as _;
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

fn parse_name(line: &str) -> Option<(String, &str)> {
    let body = line.strip_prefix('"')?;
    let mut name = String::new();
    let mut chars = body.char_indices().peekable();
    loop {
        let (index, ch) = chars.next()?;
        if ch != '"' {
            name.push(ch);
        } else if chars.next_if(|&(_, next)| next == '"').is_some() {
            name.push('"');
        } else {
            let rest = body.get(index + 1..)?.strip_prefix(',')?;
            return Some((name, rest));
        }
    }
}

fn parse_row(line: &str) -> Option<Row> {
    let (name, rest) = parse_name(line)?;
    let mut fields = rest.split(',');
    let iterations = fields.next()?;
    let mean = fields.next()?;
    let unit = fields.nth(1)?;
    let counted = !iterations.is_empty() && iterations.bytes().all(|byte| byte.is_ascii_digit());
    let named = !unit.is_empty() && unit.bytes().all(|byte| byte.is_ascii_lowercase());
    (counted && named).then(|| Row {
        iterations: iterations.to_owned(),
        mean: mean.to_owned(),
        name,
        unit: unit.to_owned(),
    })
}

fn quoted(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '\\' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            ch if ch.is_control() => {
                let _ignored = write!(out, "\\u{:04x}", u32::from(ch));
            }
            ch => out.push(ch),
        }
    }
}

fn render(csv: &str) -> Option<String> {
    let mut json = String::from("{\"schema\":\"dx-bench/v1\",\"results\":[");
    let mut count = 0_usize;
    for row in csv.lines().filter_map(parse_row) {
        if count > 0 {
            json.push(',');
        }
        count += 1;
        json.push_str("{\"name\":\"");
        quoted(&row.name, &mut json);
        json.push(' ');
        quoted(&row.unit, &mut json);
        json.push_str("\",\"unit\":\"");
        quoted(&row.unit, &mut json);
        json.push_str("\",\"mean\":");
        json.push_str(&row.mean);
        json.push_str(",\"stddev\":0,\"iterations\":");
        json.push_str(&row.iterations);
        json.push('}');
    }
    json.push_str("]}\n");
    (count > 0).then_some(json)
}

fn failure_byte(code: i32) -> u8 {
    u8::try_from(code & 0xff).unwrap_or(1).max(1)
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    let (binary, rest) = args
        .split_first()
        .ok_or_else(|| (2, "usage: bench_run BINARY [ARGS...]".to_owned()))?;
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| (2, "TEST_UNDECLARED_OUTPUTS_DIR is not set".to_owned()))?;
    let output = run_captured(
        Command::new(binary)
            .arg("--benchmark_format=csv")
            .args(rest),
        BENCH_TIMEOUT,
    )
    .map_err(|error| (127, format!("could not run {binary}: {error}")))?;
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    let stdout = output.stdout_text();
    let _shown: io::Result<()> = io::stdout().write_all(stdout.as_bytes());
    if !output.success() {
        return Err((failure_byte(output.code.unwrap_or(1)), String::new()));
    }
    let json =
        render(&stdout).ok_or_else(|| (1, "no benchmark results in the output".to_owned()))?;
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
    fn renders_rows_with_quoted_names() {
        let csv = "context\nname,iterations,real_time,cpu_time,time_unit\n\"BM_Parse\",10,12.5,12.4,ns,,,\"\",,\n\"BM_Parse/\"\"a,b\"\"\\c\",3,1e+03,1,us\n";
        assert_eq!(
            render(csv).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"BM_Parse ns\",\"unit\":\"ns\",\"mean\":12.5,\"stddev\":0,\"iterations\":10},{\"name\":\"BM_Parse/\\\"a,b\\\"\\\\c us\",\"unit\":\"us\",\"mean\":1e+03,\"stddev\":0,\"iterations\":3}]}\n"
            )
        );
    }

    #[test]
    fn rejects_output_without_rows() {
        assert!(render("name,iterations\nnot csv\n\"x\",a,1,1,ns\n\"x\",1,1,1,NS\n").is_none());
    }

    #[test]
    fn exit_codes_never_collapse_to_success() {
        assert_eq!(failure_byte(256), 1);
        assert_eq!(failure_byte(3), 3);
    }
}
