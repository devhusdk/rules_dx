use std::process::ExitCode;

use dx_bench_run::{Format, Row, all_digits};

fn parse(text: &str) -> Vec<Row> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let ["bench", name, mean, iterations] = fields.as_slice() else {
                return None;
            };
            let numeric = !mean.is_empty()
                && mean
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'.');
            (numeric && all_digits(iterations)).then(|| Row {
                iterations: (*iterations).to_owned(),
                mean: (*mean).to_owned(),
                name: (*name).to_owned(),
                stddev: "0".to_owned(),
                unit: "ns/op".to_owned(),
            })
        })
        .collect()
}

fn main() -> ExitCode {
    dx_bench_run::main(&Format {
        args: Vec::new(),
        report: None,
        empty: "no bench lines in the output",
        env: Vec::new(),
        once_args: Vec::new(),
        once_env: Vec::new(),
        parse: |text| Ok(parse(text)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_bench_run::render;

    #[test]
    fn renders_bench_lines_with_quoted_names() {
        let text = "bench parse 12.500 100000\nbench a\"b\\c 1 2\nbench short 1\nbench bad x 1\n";
        assert_eq!(
            render(&parse(text)).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"parse ns/op\",\"unit\":\"ns/op\",\"mean\":12.500,\"stddev\":0,\"iterations\":100000},{\"name\":\"a\\\"b\\\\c ns/op\",\"unit\":\"ns/op\",\"mean\":1,\"stddev\":0,\"iterations\":2}]}\n"
            )
        );
    }
}
