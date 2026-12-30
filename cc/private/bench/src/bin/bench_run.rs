use std::ffi::OsString;
use std::process::ExitCode;

use dx_bench_run::{Format, Row};

fn records(csv: &str) -> Vec<String> {
    let mut records = Vec::new();
    let mut lines = csv.lines().filter(|line| !line.is_empty());
    while let Some(line) = lines.next() {
        let mut record = line.to_owned();
        while record.starts_with('"') && record.matches('"').count() % 2 != 0 {
            let Some(next) = lines.next() else { break };
            record.push('\n');
            record.push_str(next);
        }
        records.push(record);
    }
    records
}

fn fields(record: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut chars = record.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.next_if_eq(&'"').is_some() => push(&mut fields, ch),
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(String::new()),
            ch => push(&mut fields, ch),
        }
    }
    fields
}

fn push(fields: &mut [String], ch: char) {
    if let Some(field) = fields.last_mut() {
        field.push(ch);
    }
}

fn row(name: &str, iterations: &str, mean: &str, unit: &str) -> Option<Row> {
    let counted = !iterations.is_empty() && iterations.bytes().all(|byte| byte.is_ascii_digit());
    let named = !unit.is_empty() && unit.bytes().all(|byte| byte.is_ascii_lowercase());
    (counted && named).then(|| Row {
        iterations: iterations.to_owned(),
        mean: mean.to_owned(),
        name: name.to_owned(),
        stddev: "0".to_owned(),
        unit: unit.to_owned(),
    })
}

fn parse(csv: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    for record in records(csv) {
        if !record.starts_with('"') {
            continue;
        }
        match fields(&record).as_slice() {
            [name, _, _, _, _, _, _, _, error, message, ..] if error == "true" => {
                failed.push(format!("{name} failed: {message}"));
            }
            [name, iterations, mean, _, unit, ..] => {
                rows.extend(row(name, iterations, mean, unit));
            }
            _ => {}
        }
    }
    if failed.is_empty() {
        Ok(rows)
    } else {
        Err(failed.join("\n"))
    }
}

fn main() -> ExitCode {
    dx_bench_run::main(&Format {
        args: vec![OsString::from("--benchmark_format=csv")],
        report: None,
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
            render(&parse(csv).expect("rows")).as_deref(),
            Some(
                "{\"schema\":\"dx-bench/v1\",\"results\":[{\"name\":\"BM_Parse ns\",\"unit\":\"ns\",\"mean\":12.5,\"stddev\":0,\"iterations\":10},{\"name\":\"BM_Parse/\\\"a,b\\\"\\\\c us\",\"unit\":\"us\",\"mean\":1e+03,\"stddev\":0,\"iterations\":3}]}\n"
            )
        );
    }

    #[test]
    fn a_benchmark_that_skips_with_an_error_fails_the_run() {
        let csv = "name,iterations,real_time,cpu_time,time_unit,bytes_per_second,items_per_second,label,error_occurred,error_message\n\"BM_Ok\",10,12.5,12.4,ns,,,\"a,b\",,\n\"BM_Open\",,,,,,,,true,\"cannot open \"\"input\"\",\nno such file\"\n\"BM_Later\",,,,,,,,false,\"not on this host\"\n";
        assert_eq!(
            parse(csv).expect_err("a failed benchmark"),
            "BM_Open failed: cannot open \"input\",\nno such file"
        );
    }

    #[test]
    fn a_benchmark_skipped_with_a_message_has_no_row() {
        let csv = "\"BM_Later\",,,,,,,,false,\"not on this host\"\n";
        assert!(parse(csv).expect("no failure").is_empty());
    }
}
