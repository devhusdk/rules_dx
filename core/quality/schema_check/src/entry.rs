use std::path::Path;

use clap::Parser;
use quality_file_list::{FileList, USAGE};
use serde::Serialize;

use crate::{Schemas, check_file};

#[derive(Parser)]
#[command(disable_help_flag = true)]
struct Cli {
    #[command(flatten)]
    files: FileList,
}

#[derive(Serialize)]
struct FindingLine<'line> {
    column: u64,
    kind: &'static str,
    line: u64,
    message: &'line str,
    path: &'line str,
}

fn run(args: &[String]) -> Result<Vec<String>, String> {
    let cli = Cli::try_parse_from(
        core::iter::once("quality_schema_check").chain(args.iter().map(String::as_str)),
    )
    .map_err(|err| {
        format!(
            "{}\nusage: quality_schema_check {USAGE}",
            dx_clap_errors::first_line(&err)
        )
    })?;
    let listed = cli.files.read("schemas")?;
    let sources = cli.files.read("sources")?;
    let json_sources = sources
        .iter()
        .filter(|(path, _)| Path::new(path).extension().is_some_and(|ext| ext == "json"));
    let schemas = Schemas::new(listed.iter().chain(json_sources));
    let mut lines = Vec::new();
    for (path, bytes) in sources {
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
    use std::fs;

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
    fn a_source_is_a_schema_of_the_other_sources_and_a_listed_schema_wins_its_id() {
        let dir = dx_test_scratch::tempdir("quality-schema-check-");
        for (name, text) in [
            ("a.json", r#"{"$id": "https://x.test/s", "type": "array"}"#),
            ("data.json", r#"{"$schema": "outer.json"}"#),
            (
                "listed.json",
                r#"{"$id": "https://x.test/s", "type": "object"}"#,
            ),
            ("outer.json", r#"{"$ref": "https://x.test/s"}"#),
        ] {
            fs::write(dir.path().join(name), text).expect("file");
        }
        let sources = ["a.json", "data.json", "outer.json"];
        for (schemas, want) in [(vec![], 1), (vec!["listed.json"], 0)] {
            let found = run(&listed(dir.path(), &sources, &schemas)).expect("run");
            assert_eq!(found.len(), want, "{found:?}");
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
