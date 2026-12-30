use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use dx_bench_run::{Format, Row, all_digits};
use dx_process_core::capture::{DEFAULT_TIMEOUT, run_checked};

fn picoseconds(text: &str, divisor: f64) -> Option<String> {
    all_digits(text)
        .then(|| text.parse::<f64>().ok())
        .flatten()
        .map(|value| format!("{:.3}", value / divisor))
}

fn parse_row(line: &str, columns: usize) -> Option<Row> {
    let mut fields = line.rsplitn(columns, ',').skip(columns.checked_sub(3)?);
    let (stdev, mean, name) = (fields.next()?, fields.next()?, fields.next()?);
    let name = name.strip_prefix('"').unwrap_or(name);
    let name = name.strip_suffix('"').unwrap_or(name);
    Some(Row {
        iterations: "1".to_owned(),
        mean: picoseconds(mean, 1000.0)?,
        name: name.replace("\"\"", "\""),
        stddev: picoseconds(stdev, 2000.0)?,
        unit: "ns/op".to_owned(),
    })
}

fn parse(text: &str) -> Vec<Row> {
    let mut lines = text.lines();
    let columns = lines.next().map_or(0, |header| header.split(',').count());
    lines.filter_map(|line| parse_row(line, columns)).collect()
}

fn per_benchmark_seconds(test_timeout: u64, benchmarks: u64) -> u64 {
    (test_timeout / (benchmarks + 1)).max(1)
}

fn timeout_args() -> Vec<OsString> {
    let test_timeout = env::var("TEST_TIMEOUT")
        .ok()
        .and_then(|text| text.parse::<u64>().ok());
    let listed = env::args_os().nth(1).and_then(|binary| {
        run_checked(Command::new(binary).arg("--list-tests"), DEFAULT_TIMEOUT).ok()
    });
    let (Some(test_timeout), Some(listed)) = (test_timeout, listed) else {
        return Vec::new();
    };
    let benchmarks = listed
        .stdout_text()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|_| 1u64)
        .sum();
    let seconds = per_benchmark_seconds(test_timeout, benchmarks);
    vec![
        OsString::from("--timeout"),
        OsString::from(format!("{seconds}s")),
    ]
}

fn main() -> ExitCode {
    let csv = env::var_os("TEST_TMPDIR")
        .or_else(|| env::var_os("TMPDIR"))
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("bench.csv");
    let mut args = vec![OsString::from("--csv"), csv.clone().into_os_string()];
    args.extend(timeout_args());
    dx_bench_run::main(&Format {
        args,
        report: Some(csv),
        empty: "no benchmark results in the csv",
        env: Vec::new(),
        once_args: Vec::new(),
        once_env: vec![("TASTY_STDEV", "Infinity")],
        parse: |text| Ok(parse(text)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    #[test]
    fn benchmarks_share_the_test_timeout_with_the_startup() {
        assert_eq!(per_benchmark_seconds(60, 2), 20);
        assert_eq!(per_benchmark_seconds(60, 0), 60);
        assert_eq!(per_benchmark_seconds(5, 100), 1);
    }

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
    fn the_columns_of_the_runtime_statistics_are_not_the_time() {
        let text = "Name,Mean (ps),2*Stdev (ps),Allocated,Copied,Peak Memory\n\"All.sum, 1\",1500,2000,1152,40,6291456\n";
        let rows = parse(text);
        assert_eq!(
            rows.iter()
                .map(|row| (row.name.as_str(), row.mean.as_str(), row.stddev.as_str()))
                .collect::<Vec<_>>(),
            [("All.sum, 1", "1.500", "1.000")]
        );
    }
}
