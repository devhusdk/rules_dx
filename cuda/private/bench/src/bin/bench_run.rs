use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use dx_bench_run::{Format, Row};
use serde::{Deserialize, Deserializer};

const UNEXPECTED: &str = "Unexpected error:";

const MEASUREMENTS: [Measurement; 3] = [
    Measurement {
        samples: "nv/cold/sample_size",
        mean: "nv/cold/time/gpu/mean",
        stddev: "nv/cold/time/gpu/stdev/absolute",
    },
    Measurement {
        samples: "nv/cpu_only/sample_size",
        mean: "nv/cpu_only/time/cpu/mean",
        stddev: "nv/cpu_only/time/cpu/stdev/absolute",
    },
    Measurement {
        samples: "nv/batch/sample_size",
        mean: "nv/batch/time/gpu/mean",
        stddev: "",
    },
];

struct Measurement {
    samples: &'static str,
    mean: &'static str,
    stddev: &'static str,
}

fn list_or_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    Option::deserialize(deserializer).map(Option::unwrap_or_default)
}

#[derive(Deserialize)]
struct Report {
    #[serde(deserialize_with = "list_or_null")]
    benchmarks: Vec<Benchmark>,
}

#[derive(Deserialize)]
struct Benchmark {
    name: String,
    #[serde(deserialize_with = "list_or_null")]
    states: Vec<State>,
}

#[derive(Deserialize)]
struct State {
    name: String,
    is_skipped: bool,
    #[serde(default)]
    skip_reason: String,
    #[serde(default)]
    summaries: Option<Vec<Summary>>,
}

#[derive(Deserialize)]
struct Summary {
    tag: String,
    #[serde(default)]
    data: Vec<Value>,
}

#[derive(Deserialize)]
struct Value {
    name: String,
    value: String,
}

impl State {
    fn value(&self, tag: &str) -> Option<&str> {
        self.summaries
            .iter()
            .flatten()
            .filter(|summary| summary.tag == tag)
            .flat_map(|summary| &summary.data)
            .find(|value| value.name == "value")
            .map(|value| value.value.as_str())
    }

    fn nanoseconds(&self, tag: &str) -> Option<f64> {
        let seconds: f64 = self.value(tag)?.parse().ok()?;
        let nanoseconds = seconds * 1e9;
        nanoseconds.is_finite().then_some(nanoseconds)
    }

    fn row(&self, name: String) -> Result<Option<Row>, String> {
        let Some((measurement, samples)) = MEASUREMENTS.iter().find_map(|measurement| {
            self.value(measurement.samples)
                .map(|samples| (measurement, samples))
        }) else {
            return Ok(None);
        };
        if !dx_bench_run::all_digits(samples) {
            return Err(format!("{name}: {} is not a count", measurement.samples));
        }
        let mean = self
            .nanoseconds(measurement.mean)
            .ok_or_else(|| format!("{name}: {} is not a finite number", measurement.mean))?;
        Ok(Some(Row {
            iterations: samples.to_owned(),
            mean: mean.to_string(),
            stddev: self
                .nanoseconds(measurement.stddev)
                .unwrap_or_default()
                .to_string(),
            name,
            unit: "ns".to_owned(),
        }))
    }
}

fn parse(json: &str) -> Result<Vec<Row>, String> {
    let report: Report = serde_json::from_str(json)
        .map_err(|error| format!("could not read the nvbench JSON report: {error}"))?;
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    for benchmark in report.benchmarks {
        for state in benchmark.states {
            let name = [benchmark.name.as_str(), state.name.as_str()]
                .join("/")
                .trim_end_matches('/')
                .to_owned();
            if !state.is_skipped {
                rows.extend(state.row(name)?);
            } else if state.skip_reason.starts_with(UNEXPECTED) {
                failed.push(format!("{name} failed: {}", state.skip_reason));
            }
        }
    }
    if failed.is_empty() {
        Ok(rows)
    } else {
        Err(failed.join("\n"))
    }
}

fn format(report: PathBuf) -> Format {
    Format {
        args: vec![OsString::from("--json"), report.clone().into_os_string()],
        report: Some(report),
        empty: "no benchmark results in the nvbench report",
        env: Vec::new(),
        once_args: vec!["--profile"],
        once_env: Vec::new(),
        parse,
    }
}

fn main() -> ExitCode {
    let Some(directory) = env::var_os("TEST_TMPDIR") else {
        let _ignored: io::Result<()> = writeln!(io::stderr(), "bench_run: TEST_TMPDIR is not set");
        return ExitCode::from(2);
    };
    dx_bench_run::main(&format(PathBuf::from(directory).join("nvbench.json")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    fn summary(tag: &str, kind: &str, value: &str) -> String {
        format!(
            r#"{{"tag":"{tag}","data":[{{"name":"value","type":"{kind}","value":"{value}"}}]}}"#
        )
    }

    fn measured(name: &str, mode: &str, clock: &str, samples: &str, mean: &str) -> String {
        format!(
            r#"{{"name":"{name}","summaries":[{},{}],"is_skipped":false}}"#,
            summary(&format!("nv/{mode}/sample_size"), "int64", samples),
            summary(&format!("nv/{mode}/time/{clock}/mean"), "float64", mean),
        )
    }

    fn report(states: &[String]) -> String {
        format!(
            r#"{{"meta":{{}},"devices":[],"benchmarks":[{{"name":"saxpy","index":0,"states":[{}]}}]}}"#,
            states.join(",")
        )
    }

    fn rows(states: &[String]) -> Option<String> {
        render(&parse(&report(states)).expect("rows"))
    }

    #[test]
    fn a_gpu_state_reports_the_cold_gpu_time_in_nanoseconds() {
        let state = format!(
            r#"{{"name":"Device=0 N=1024","summaries":[{},{},{},{},{}],"is_skipped":false}}"#,
            summary("nv/cold/sample_size", "int64", "25"),
            summary("nv/cold/time/cpu/mean", "float64", "0.5"),
            summary("nv/cold/time/gpu/mean", "float64", "1.5e-06"),
            summary("nv/cold/time/gpu/stdev/absolute", "float64", "2.5e-07"),
            summary("nv/batch/time/gpu/mean", "float64", "0.25"),
        );
        assert_eq!(
            rows(&[state]).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"saxpy/Device=0 N=1024 ns\",\"unit\":\"ns\",\"mean\":1500,\"stddev\":250,\"iterations\":25}]}\n"
            )
        );
    }

    #[test]
    fn cpu_only_and_batch_states_have_rows_too() {
        let states = [
            measured("", "cpu_only", "cpu", "4", "2e-09"),
            measured("Device=1", "batch", "gpu", "8", "3e-09"),
        ];
        assert_eq!(
            rows(&states).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"saxpy ns\",\"unit\":\"ns\",\"mean\":2,\"stddev\":0,\"iterations\":4},{\"name\":\"saxpy/Device=1 ns\",\"unit\":\"ns\",\"mean\":3,\"stddev\":0,\"iterations\":8}]}\n"
            )
        );
    }

    #[test]
    fn an_infinite_stddev_is_zero() {
        let state = format!(
            r#"{{"name":"","summaries":[{},{},{}],"is_skipped":false}}"#,
            summary("nv/cold/sample_size", "int64", "1"),
            summary("nv/cold/time/gpu/mean", "float64", "1e-09"),
            summary("nv/cold/time/gpu/stdev/absolute", "float64", "inf"),
        );
        assert_eq!(parse(&report(&[state])).expect("rows")[0].stddev, "0");
    }

    #[test]
    fn a_state_that_threw_fails_the_run() {
        let states = [
            r#"{"name":"Device=0","summaries":null,"is_skipped":true,"skip_reason":"Unexpected error: out of memory"}"#
                .to_owned(),
        ];
        assert_eq!(
            parse(&report(&states)).expect_err("a failed state"),
            "saxpy/Device=0 failed: Unexpected error: out of memory"
        );
    }

    #[test]
    fn a_state_skipped_by_the_benchmark_or_without_summaries_has_no_row() {
        let states = [
            r#"{"name":"Device=0","summaries":null,"is_skipped":true,"skip_reason":"too big"}"#
                .to_owned(),
            r#"{"name":"Device=1","summaries":null,"is_skipped":false}"#.to_owned(),
        ];
        assert!(parse(&report(&states)).expect("no failure").is_empty());
    }

    #[test]
    fn a_report_without_benchmarks_or_states_has_no_row() {
        for json in [
            r#"{"benchmarks":null}"#,
            r#"{"benchmarks":[{"name":"saxpy","states":null}]}"#,
        ] {
            assert!(parse(json).expect("no failure").is_empty(), "{json}");
        }
    }

    #[test]
    fn a_value_that_is_not_a_number_is_an_error() {
        let states = [measured("Device=0", "cold", "gpu", "3", "fast")];
        assert_eq!(
            parse(&report(&states)).expect_err("a bad mean"),
            "saxpy/Device=0: nv/cold/time/gpu/mean is not a finite number"
        );
    }

    #[test]
    fn a_report_that_is_not_nvbench_json_is_an_error() {
        let message = parse("{}").expect_err("no benchmarks key");
        assert!(
            message.starts_with("could not read the nvbench JSON report: "),
            "got {message:?}"
        );
    }

    #[test]
    fn the_report_is_asked_for_and_read_back() {
        let format = format(PathBuf::from("out.json"));
        assert_eq!(
            format.args,
            [OsString::from("--json"), OsString::from("out.json")]
        );
        assert_eq!(format.report, Some(PathBuf::from("out.json")));
    }
}
