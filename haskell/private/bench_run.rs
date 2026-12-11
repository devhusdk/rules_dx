use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use dx_bench_run::{Format, Row, all_digits};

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
        unit: "ns/op".to_owned(),
    })
}

fn parse(text: &str) -> Vec<Row> {
    text.lines().skip(1).filter_map(parse_row).collect()
}

fn main() -> ExitCode {
    let csv = env::var_os("TEST_TMPDIR")
        .or_else(|| env::var_os("TMPDIR"))
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("bench.csv");
    dx_bench_run::main(&Format {
        args: vec![OsString::from("--csv"), csv.clone().into_os_string()],
        csv: Some(csv),
        empty: "no benchmark results in the csv",
        parse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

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
}
