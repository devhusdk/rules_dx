#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use dx_bench_run::{Format, Row};

fn number(text: &str) -> Option<String> {
    let value: f64 = text.trim().replace(',', "").parse().ok()?;
    value.is_finite().then(|| value.to_string())
}

fn parse_line(line: &str) -> Option<Row> {
    let trimmed = line.trim().strip_prefix("test ")?;
    let (name, timing) = trimmed.split_once(" ... bench:")?;
    let (mean, tail) = timing.trim().split_once(" ns/iter")?;
    let (stddev, _throughput) = tail.trim().strip_prefix("(+/-")?.split_once(')')?;
    Some(Row {
        iterations: "0".to_owned(),
        mean: number(mean)?,
        name: name.trim().to_owned(),
        stddev: number(stddev)?,
        unit: "ns/iter".to_owned(),
    })
}

fn parse(output: &str) -> Vec<Row> {
    output.lines().filter_map(parse_line).collect()
}

#[inline]
#[must_use]
pub fn main() -> ExitCode {
    let criterion = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR")
        .map(|outputs| ("CRITERION_HOME", PathBuf::from(outputs).join("criterion")));
    dx_bench_run::main(&Format {
        args: Vec::new(),
        report: None,
        empty: "the benchmark printed no bencher lines",
        env: criterion.into_iter().collect(),
        once_args: vec!["--test"],
        once_env: Vec::new(),
        parse: |text| Ok(parse(text)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    #[test]
    fn renders_bencher_lines() {
        let text = "running 2 tests\ntest parse_small ... bench:         123 ns/iter (+/- 4)\ntest big ... bench:   1,234,567.5 ns/iter (+/- 8,901)\n\ntest result: ok.\n";
        assert_eq!(
            render(&parse(text)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"parse_small ns/iter\",\"unit\":\"ns/iter\",\"mean\":123,\"stddev\":4,\"iterations\":0},{\"name\":\"big ns/iter\",\"unit\":\"ns/iter\",\"mean\":1234567.5,\"stddev\":8901,\"iterations\":0}]}\n"
            )
        );
    }

    #[test]
    fn a_benchmark_that_counts_bytes_keeps_its_time() {
        let text = "test parse ... bench:       1,500 ns/iter (+/- 20) = 682 MB/s\n";
        let rows: Vec<_> = parse(text)
            .into_iter()
            .map(|row| (row.name, row.mean, row.stddev))
            .collect();
        assert_eq!(
            rows,
            [("parse".to_owned(), "1500".to_owned(), "20".to_owned())]
        );
    }

    #[test]
    fn ignores_other_lines() {
        assert!(
            parse("test a ... ok\nBenchmarking x\ntest b ... bench: inf ns/iter (+/- 0)\n")
                .is_empty()
        );
    }
}
