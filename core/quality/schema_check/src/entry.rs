use std::collections::BTreeMap;
use std::fs;

use clap::Parser;
use serde::Serialize;

use crate::{Schemas, check_file};

const USAGE: &str = "usage: quality_schema_check --source WS_PATH=EXEC_PATH [--source ...] [--schema WS_PATH=EXEC_PATH ...]";

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long, allow_hyphen_values = true, value_parser = pair)]
    schema: Vec<(String, String)>,
    #[arg(long, allow_hyphen_values = true, value_parser = pair)]
    source: Vec<(String, String)>,
}

#[derive(Serialize)]
struct FindingLine<'line> {
    column: u64,
    kind: &'static str,
    line: u64,
    message: &'line str,
    path: &'line str,
}

fn pair(raw: &str) -> Result<(String, String), String> {
    match raw.split_once('=') {
        Some((workspace, exec)) if !workspace.is_empty() && !exec.is_empty() => {
            Ok((workspace.to_owned(), exec.to_owned()))
        }
        _ => Err("want WS_PATH=EXEC_PATH".to_owned()),
    }
}

fn read(files: &[(String, String)]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    files
        .iter()
        .map(|(workspace, exec)| {
            fs::read(exec)
                .map(|bytes| (workspace.clone(), bytes))
                .map_err(|err| format!("cannot read {workspace}: {err}"))
        })
        .collect()
}

fn run(args: &[String]) -> Result<Vec<String>, String> {
    let cli = Cli::try_parse_from(
        core::iter::once("quality_schema_check").chain(args.iter().map(String::as_str)),
    )
    .map_err(|err| format!("{}\n{USAGE}", dx_clap_errors::first_line(&err)))?;
    let schemas = Schemas::new(&read(&cli.schema)?);
    let mut lines = Vec::new();
    for (path, bytes) in read(&cli.source)? {
        for problem in check_file(&path, &bytes, &schemas) {
            let line = FindingLine {
                column: problem.at.column,
                kind: problem.kind,
                line: problem.at.line,
                message: &problem.message,
                path: &path,
            };
            lines.push(serde_json::to_string(&line).map_err(|err| err.to_string())?);
        }
    }
    Ok(lines)
}

#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    match run(args) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(message) => {
            eprintln!("{message}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_exit_zero_and_an_unreadable_file_exits_two() {
        let dir = dx_test_scratch::tempdir("quality-schema-check-");
        for (name, text) in [
            ("s.json", r#"{"type": "object"}"#),
            ("clean.toml", "#:schema s.json\na = 1\n"),
            ("dirty.toml", "#:schema gone.json\na = 1\n"),
        ] {
            fs::write(dir.path().join(name), text).expect("file");
        }
        let mapping = |name: &str| format!("{name}={}", dir.path().join(name).display());
        for (source, schema, want) in [
            ("clean.toml", "s.json", Ok(0)),
            ("dirty.toml", "s.json", Ok(1)),
            ("absent.toml", "s.json", Err("cannot read absent.toml")),
            ("clean.toml", "absent.json", Err("cannot read absent.json")),
        ] {
            let args = [
                "--source".to_owned(),
                mapping(source),
                "--schema".to_owned(),
                mapping(schema),
            ];
            let found = run(&args);
            match want {
                Ok(count) => assert_eq!(found.expect(source).len(), count, "{source}"),
                Err(message) => {
                    let error = found.expect_err(source);
                    assert!(error.starts_with(message), "{error}");
                }
            }
            assert_eq!(run_process(&args), if want.is_ok() { 0 } else { 2 });
        }
    }

    #[test]
    fn a_malformed_pair_names_the_flag_and_the_usage() {
        for raw in ["a.json", "=x", "a.json="] {
            let error = run(&["--schema".to_owned(), raw.to_owned()]).expect_err(raw);
            assert!(error.contains("--schema"), "{error}");
            assert!(error.contains(USAGE), "{error}");
        }
    }
}
