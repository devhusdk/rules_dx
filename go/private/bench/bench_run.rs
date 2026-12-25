use std::process::ExitCode;

use dx_bench_run::{Format, Row, all_digits};

const UNITS: [&str; 3] = ["ns/op", "B/op", "allocs/op"];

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
        csv: None,
        empty: "no benchmark results in the test output",
        env: Vec::new(),
        parse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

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
}
