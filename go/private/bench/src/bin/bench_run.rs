use std::process::ExitCode;

use dx_bench_run::{Format, Row, all_digits};

const UNITS: [&str; 3] = ["ns/op", "B/op", "allocs/op"];

fn procs_suffix(name: &str) -> Option<&str> {
    let dash = name.rfind('-')?;
    let (_, suffix) = name.split_at(dash);
    all_digits(suffix.strip_prefix('-')?).then_some(suffix)
}

fn shared_procs_suffix(rows: &[Vec<&str>]) -> Option<String> {
    let mut suffixes = rows.iter().map(|fields| {
        let name = fields.first()?;
        procs_suffix(name)
    });
    let first = suffixes.next()??;
    suffixes
        .all(|suffix| suffix == Some(first))
        .then(|| first.to_owned())
}

fn is_result(fields: &[&str]) -> bool {
    matches!(fields, [name, iterations, _, _, ..]
        if name.starts_with("Benchmark") && all_digits(iterations))
}

fn parse(text: &str) -> Vec<Row> {
    let results: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<&str>>())
        .filter(|fields| is_result(fields))
        .collect();
    let procs = shared_procs_suffix(&results);
    let mut rows = Vec::new();
    for fields in &results {
        let [name, iterations, rest @ ..] = fields.as_slice() else {
            continue;
        };
        let name = procs
            .as_deref()
            .and_then(|suffix| name.strip_suffix(suffix))
            .unwrap_or(name);
        for pair in rest.chunks(2) {
            let &[value, unit] = pair else {
                continue;
            };
            if UNITS.contains(&unit) {
                rows.push(Row {
                    iterations: (*iterations).to_owned(),
                    mean: value.to_owned(),
                    name: name.to_owned(),
                    stddev: "0".to_owned(),
                    unit: unit.to_owned(),
                });
            }
        }
    }
    rows
}

fn main() -> ExitCode {
    dx_bench_run::main(&Format {
        args: Vec::new(),
        report: None,
        empty: "no benchmark results in the test output",
        env: Vec::new(),
        once_args: vec!["-test.benchtime=1x"],
        once_env: Vec::new(),
        parse: |text| Ok(parse(text)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    #[test]
    fn renders_every_known_unit_of_a_row() {
        let text = "goos: linux\nBenchmarkParse-8   10   12.5 ns/op   8 B/op   1 allocs/op\nBenchmarkOdd-8 5 1 MB/s 3 ns/op\nPASS\n";
        assert_eq!(
            render(&parse(text)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"BenchmarkParse ns/op\",\"unit\":\"ns/op\",\"mean\":12.5,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkParse B/op\",\"unit\":\"B/op\",\"mean\":8,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkParse allocs/op\",\"unit\":\"allocs/op\",\"mean\":1,\"stddev\":0,\"iterations\":10},{\"name\":\"BenchmarkOdd ns/op\",\"unit\":\"ns/op\",\"mean\":3,\"stddev\":0,\"iterations\":5}]}\n"
            )
        );
    }

    #[test]
    fn a_sub_benchmark_keeps_its_number_when_go_adds_no_processor_count() {
        let names = |text: &str| {
            parse(text)
                .into_iter()
                .map(|row| row.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("BenchmarkA/size-64 10 1 ns/op\nBenchmarkA/size-1024 10 2 ns/op\n"),
            ["BenchmarkA/size-64", "BenchmarkA/size-1024"]
        );
        assert_eq!(
            names("BenchmarkA/size-64-8 10 1 ns/op\nBenchmarkA/size-1024-8 10 2 ns/op\n"),
            ["BenchmarkA/size-64", "BenchmarkA/size-1024"]
        );
        assert_eq!(
            names("BenchmarkA 10 1 ns/op\nBenchmarkA-4 10 2 ns/op\n"),
            ["BenchmarkA", "BenchmarkA-4"]
        );
    }
}
