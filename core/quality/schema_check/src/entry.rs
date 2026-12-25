use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde::{Deserialize, Serialize};

use crate::{Schemas, check_file};

const USAGE: &str = "usage: quality_schema_check --root DIR --files LIST_JSON";

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[arg(long)]
    files: PathBuf,
    #[arg(long)]
    root: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    schemas: Vec<String>,
    sources: Vec<String>,
}

#[derive(Serialize)]
struct FindingLine<'line> {
    column: u64,
    kind: &'static str,
    line: u64,
    message: &'line str,
    path: &'line str,
}

fn read(root: &Path, names: &[String]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    names
        .iter()
        .map(|name| {
            let mut path = root.to_path_buf();
            path.extend(name.split('/'));
            fs::read(path)
                .map(|bytes| (name.clone(), bytes))
                .map_err(|err| format!("cannot read {name}: {err}"))
        })
        .collect()
}

fn run(args: &[String]) -> Result<Vec<String>, String> {
    let cli = Cli::try_parse_from(
        core::iter::once("quality_schema_check").chain(args.iter().map(String::as_str)),
    )
    .map_err(|err| format!("{}\n{USAGE}", dx_clap_errors::first_line(&err)))?;
    let listed: Listed = fs::read(&cli.files)
        .map_err(|err| err.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|err| err.to_string()))
        .map_err(|err| format!("cannot read {}: {err}", cli.files.display()))?;
    let schemas = Schemas::new(&read(&cli.root, &listed.schemas)?);
    let mut lines = Vec::new();
    for (path, bytes) in read(&cli.root, &listed.sources)? {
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

    fn listed(dir: &Path, sources: &[&str], schemas: &[&str]) -> [String; 4] {
        let list = dir.join("files.json");
        let text = serde_json::json!({"schemas": schemas, "sources": sources}).to_string();
        fs::write(&list, text).expect("list");
        [
            "--root".to_owned(),
            dir.display().to_string(),
            "--files".to_owned(),
            list.display().to_string(),
        ]
    }

    #[test]
    fn findings_exit_zero_and_an_unreadable_file_exits_two() {
        let dir = dx_test_scratch::tempdir("quality-schema-check-");
        fs::create_dir_all(dir.path().join("date=2024")).expect("dir");
        for (name, text) in [
            ("s.json", r#"{"type": "object"}"#),
            ("clean.toml", "#:schema s.json\na = 1\n"),
            ("dirty.toml", "#:schema gone.json\na = 1\n"),
            ("date=2024/clean.toml", "#:schema schema=1.json\na = 1\n"),
            ("date=2024/schema=1.json", "{}"),
        ] {
            fs::write(dir.path().join(name), text).expect("file");
        }
        for (source, schema, want) in [
            ("clean.toml", "s.json", Ok(0)),
            ("dirty.toml", "s.json", Ok(1)),
            ("date=2024/clean.toml", "date=2024/schema=1.json", Ok(0)),
            ("absent.toml", "s.json", Err("cannot read absent.toml")),
            ("clean.toml", "absent.json", Err("cannot read absent.json")),
        ] {
            let args = listed(dir.path(), &[source], &[schema]);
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
    fn a_missing_flag_or_a_broken_list_is_an_error() {
        let error = run(&["--root".to_owned(), "x".to_owned()]).expect_err("no list");
        assert!(error.contains("--files"), "{error}");
        assert!(error.contains(USAGE), "{error}");
        let dir = dx_test_scratch::tempdir("quality-schema-check-");
        let args = listed(dir.path(), &[], &[]);
        fs::write(dir.path().join("files.json"), "{").expect("list");
        let broken = run(&args).expect_err("broken list");
        assert!(broken.starts_with("cannot read "), "{broken}");
    }
}
