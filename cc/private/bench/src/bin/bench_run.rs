use std::ffi::OsString;
use std::process::ExitCode;

use dx_bench_run::{Format, Row};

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
        stddev: "0".to_owned(),
        unit: unit.to_owned(),
    })
}

fn parse(csv: &str) -> Vec<Row> {
    csv.lines().filter_map(parse_row).collect()
}

fn main() -> ExitCode {
    dx_bench_run::main(&Format {
        args: vec![OsString::from("--benchmark_format=csv")],
        csv: None,
        empty: "no benchmark results in the output",
        env: Vec::new(),
        once_args: vec!["--benchmark_min_time=1x"],
        once_env: Vec::new(),
        parse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    #[test]
    fn renders_rows_with_quoted_names() {
        let csv = "context\nname,iterations,real_time,cpu_time,time_unit\n\"BM_Parse\",10,12.5,12.4,ns,,,\"\",,\n\"BM_Parse/\"\"a,b\"\"\\c\",3,1e+03,1,us\n";
        assert_eq!(
            render(&parse(csv)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"BM_Parse ns\",\"unit\":\"ns\",\"mean\":12.5,\"stddev\":0,\"iterations\":10},{\"name\":\"BM_Parse/\\\"a,b\\\"\\\\c us\",\"unit\":\"us\",\"mean\":1e+03,\"stddev\":0,\"iterations\":3}]}\n"
            )
        );
    }
}
