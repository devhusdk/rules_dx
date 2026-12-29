use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use dx_bench_run::{Row, render};
use serde_json::{Deserializer, Value};

fn bad(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("opa bench report: {message}"),
    )
}

#[derive(Default)]
struct Samples {
    iterations: u64,
    values: Vec<f64>,
}

fn count(result: &Value, key: &str) -> io::Result<u32> {
    result
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| bad(&format!("no {key} count")))
}

fn total(result: &Value, key: &str) -> io::Result<f64> {
    result
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| bad(&format!("no {key} total")))
}

pub(crate) fn rows(report: &str) -> io::Result<Vec<Row>> {
    let mut samples: BTreeMap<(String, &str), Samples> = BTreeMap::new();
    for document in Deserializer::from_str(report).into_iter::<Value>() {
        let document = document.map_err(|error| bad(&error.to_string()))?;
        let tests = document.as_array().ok_or_else(|| bad("not a list"))?;
        for test in tests {
            let text = |key: &str| {
                test.get(key)
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad(&format!("a test has no {key}")))
            };
            let name = format!("{}.{}", text("package")?, text("name")?);
            let result = test
                .get("benchmark_result")
                .ok_or_else(|| bad("a test has no benchmark_result"))?;
            let runs = count(result, "N")?;
            if runs == 0 {
                continue;
            }
            for (key, unit) in [
                ("T", "ns/op"),
                ("MemBytes", "B/op"),
                ("MemAllocs", "allocs/op"),
            ] {
                let entry = samples.entry((name.clone(), unit)).or_default();
                entry.iterations += u64::from(runs);
                entry.values.push(total(result, key)? / f64::from(runs));
            }
        }
    }
    Ok(samples
        .into_iter()
        .map(|((name, unit), samples)| row(name, unit, &samples))
        .collect())
}

fn row(name: String, unit: &str, samples: &Samples) -> Row {
    let size = u32::try_from(samples.values.len()).unwrap_or(u32::MAX);
    let mean = samples.values.iter().sum::<f64>() / f64::from(size);
    let squares: f64 = samples
        .values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum();
    let stddev = if size > 1 {
        (squares / f64::from(size - 1)).sqrt()
    } else {
        0.0
    };
    Row {
        iterations: samples.iterations.to_string(),
        mean: mean.to_string(),
        name,
        stddev: stddev.to_string(),
        unit: unit.to_owned(),
    }
}

pub(crate) fn write(report: &str, dir: &Path) -> io::Result<()> {
    let json = render(&rows(report)?).ok_or_else(|| bad("no benchmark ran"))?;
    fs::create_dir_all(dir)?;
    fs::write(dir.join("dx-bench.json"), json)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: &str = r#"[{"package":"data.a","name":"test_x","benchmark_result":{"N":10,"T":1000,"MemBytes":200,"MemAllocs":30}}]
[{"package":"data.a","name":"test_x","benchmark_result":{"N":10,"T":3000,"MemBytes":200,"MemAllocs":30}}]
"#;

    #[test]
    fn rows_average_each_count_of_a_test() {
        let rows = rows(REPORT).unwrap();
        let time = rows.iter().find(|row| row.unit == "ns/op").unwrap();
        assert_eq!(time.name, "data.a.test_x");
        assert_eq!(time.mean, "200");
        assert_eq!(time.iterations, "20");
        assert!(time.stddev.starts_with("141.4"), "{}", time.stddev);
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn unreadable_reports_are_errors() {
        for report in ["{}", "[{}]", "[", r#"[{"package":"a","name":"b"}]"#] {
            assert!(rows(report).is_err(), "accepted {report:?}");
        }
    }

    #[test]
    fn a_report_without_a_run_writes_nothing() {
        let dir = dx_test_scratch::tempdir("dx-rego-bench-");
        assert!(write("[]", dir.path()).is_err());
        assert!(!dir.path().join("dx-bench.json").exists());
    }
}
