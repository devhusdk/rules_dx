#![forbid(unsafe_code)]

use core::fmt::Write as _;
use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{self, Path, PathBuf};
use std::process::{Command, ExitCode};

use dx_process_core::capture::run_captured;

const BENCH_TIMEOUT: Duration = Duration::from_hours(2);

#[derive(Debug)]
pub struct Row {
    pub iterations: String,
    pub mean: String,
    pub name: String,
    pub stddev: String,
    pub unit: String,
}

#[derive(Debug)]
pub struct Format {
    pub args: Vec<OsString>,
    pub report: Option<PathBuf>,
    pub empty: &'static str,
    pub env: Vec<(&'static str, PathBuf)>,
    pub once_args: Vec<&'static str>,
    pub once_env: Vec<(&'static str, &'static str)>,
    pub parse: fn(&str) -> Result<Vec<Row>, String>,
}

#[must_use]
pub fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn quoted(text: &str, out: &mut String) {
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

#[must_use]
pub fn render(rows: &[Row]) -> Option<String> {
    let mut json = String::from("{\"schema\":\"dx-bench/v1\",\"results\":[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push_str("{\"name\":\"");
        quoted(&row.name, &mut json);
        json.push(' ');
        quoted(&row.unit, &mut json);
        json.push_str("\",\"unit\":\"");
        quoted(&row.unit, &mut json);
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

#[must_use]
pub fn failure_byte(code: i32) -> u8 {
    u8::try_from(code & 0xff).unwrap_or(1).max(1)
}

fn run(args: &[String], format: &Format) -> Result<(), (u8, String)> {
    let (binary, rest) = args
        .split_first()
        .ok_or_else(|| (2, "usage: bench_run BINARY [ARGS...]".to_owned()))?;
    let outputs = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| (2, "TEST_UNDECLARED_OUTPUTS_DIR is not set".to_owned()))?;
    let program = path::absolute(binary)
        .map_err(|error| (127, format!("could not run {binary}: {error}")))?;
    let measuring = env::var_os("DX_BENCH").is_some_and(|value| value == "1");
    let mut command = Command::new(program);
    let (once_args, once_env) = if measuring {
        (&[][..], &[][..])
    } else {
        (&*format.once_args, &*format.once_env)
    };
    let _configured: &mut Command = command
        .args(&format.args)
        .args(rest)
        .args(once_args)
        .envs(format.env.clone())
        .envs(once_env.iter().copied());
    let output = run_captured(&mut command, BENCH_TIMEOUT)
        .map_err(|error| (127, format!("could not run {binary}: {error}")))?;
    let _ignored: io::Result<()> = io::stderr().write_all(&output.stderr);
    let stdout = output.stdout_text();
    let _shown: io::Result<()> = io::stdout().write_all(stdout.as_bytes());
    if !output.success() {
        return Err((failure_byte(output.shell_code()), String::new()));
    }
    let text = bench_text(format.report.as_deref(), stdout)?;
    let rows = (format.parse)(&text).map_err(|message| (1, message))?;
    let Some(json) = render(&rows) else {
        return if measuring {
            Err((1, format.empty.to_owned()))
        } else {
            Ok(())
        };
    };
    fs::create_dir_all(&outputs).map_err(|error| (1, error.to_string()))?;
    dx_atomic_fs::write_scratch(&outputs.join("dx-bench.json"), json.as_bytes())
        .map_err(|error| (1, format!("could not write dx-bench.json: {error}")))
}

fn bench_text(report: Option<&Path>, stdout: String) -> Result<String, (u8, String)> {
    report.map_or(Ok(stdout), |path| {
        fs::read_to_string(path)
            .map_err(|error| (1, format!("could not read {}: {error}", path.display())))
    })
}

#[must_use]
pub fn main(format: &Format) -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args, format) {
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

    fn row(name: &str) -> Row {
        Row {
            iterations: "10".to_owned(),
            mean: "1.5".to_owned(),
            name: name.to_owned(),
            stddev: "0".to_owned(),
            unit: "ns/op".to_owned(),
        }
    }

    #[test]
    fn renders_the_envelope() {
        assert_eq!(
            render(&[row("a"), row("b")]).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"a ns/op\",\"unit\":\"ns/op\",\"mean\":1.5,\"stddev\":0,\"iterations\":10},{\"name\":\"b ns/op\",\"unit\":\"ns/op\",\"mean\":1.5,\"stddev\":0,\"iterations\":10}]}\n"
            )
        );
    }

    #[test]
    fn renders_nothing_without_rows() {
        assert!(render(&[]).is_none());
    }

    #[test]
    fn quotes_backslashes_quotes_and_controls() {
        let mut out = String::new();
        quoted("a\"b\\c\td", &mut out);
        assert_eq!(out, "a\\\"b\\\\c\\u0009d");
    }

    #[test]
    fn digits_must_be_nonempty_ascii() {
        assert!(all_digits("42"));
        assert!(!all_digits(""));
        assert!(!all_digits("4x"));
    }

    #[test]
    fn bench_text_reads_the_report_or_names_it_when_missing() {
        let dir = dx_test_scratch::tempdir("dx-bench-run-");
        let csv = dir.path().join("bench.csv");
        assert_eq!(
            bench_text(None, "stdout rows".to_owned()),
            Ok("stdout rows".to_owned())
        );
        let (code, message) =
            bench_text(Some(&csv), String::new()).expect_err("a missing report is an error");
        assert_eq!(code, 1u8);
        assert!(
            message.starts_with(&format!("could not read {}: ", csv.display())),
            "got {message:?}"
        );
        fs::write(&csv, "csv rows").expect("csv written");
        assert_eq!(
            bench_text(Some(&csv), "stdout rows".to_owned()),
            Ok("csv rows".to_owned())
        );
    }

    #[test]
    fn exit_codes_never_collapse_to_success() {
        assert_eq!(failure_byte(256), 1);
        assert_eq!(failure_byte(3), 3);
    }
}
