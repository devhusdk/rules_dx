use crate::{Failed, Failure, Output, diagnose, parse_output, replayed};
use quality_exec_schema::schema::Run;
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{Root, tokenized};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;

struct Staged {
    _dir: dx_test_scratch::TempDir,
    execroot: String,
    scratch: Scratch,
}

fn staged() -> Staged {
    let dir = dx_test_scratch::tempdir("quality_parse");
    let scratch = Scratch::create(dir.path()).unwrap();
    Staged {
        _dir: dir,
        execroot: env::current_dir().unwrap().to_str().unwrap().to_owned(),
        scratch,
    }
}

impl Staged {
    fn recorded(&self, bytes: &[u8]) -> Vec<u8> {
        let root = self.scratch.root().to_str().unwrap();
        tokenized(
            bytes,
            &[Root::scratch(root), Root::execroot(&self.execroot)],
        )
    }

    fn xml_finding(&self, rel: &str, line: u64, message: &str) -> String {
        let path = self.scratch.resolve(Path::new(rel)).unwrap();
        let finding = serde_json::json!({
            "column": 1,
            "line": line,
            "message": message,
            "path": path.to_str().unwrap(),
            "rule": "syntax",
        });
        format!("{finding}\n")
    }

    fn diagnosed(
        &self,
        parsers: &[&str],
        runs: &[Run],
        files: &BTreeMap<String, String>,
    ) -> Result<Vec<(String, Option<u64>, String)>, Failed> {
        let parsers: Vec<String> = parsers.iter().map(|&id| id.to_owned()).collect();
        let tool_id = parsers.first().map_or("", String::as_str);
        let found = diagnose(
            tool_id,
            &parsers,
            runs,
            files,
            &self.scratch,
            &self.execroot,
        )?;
        Ok(found
            .into_iter()
            .map(|diagnostic| (diagnostic.path, diagnostic.start_byte, diagnostic.message))
            .collect())
    }
}

fn texts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(rel, text)| (rel.to_owned(), text.to_owned()))
        .collect()
}

fn batch(rels: &[&str]) -> Vec<String> {
    rels.iter().map(|&rel| rel.to_owned()).collect()
}

#[test]
fn each_run_is_parsed_against_its_own_batch_and_placed_on_workspace_files() {
    let staged = staged();
    let files = texts(&[("a.xml", "<a>\n"), ("d/b.xml", "<b/>\n<c\n")]);
    let first = Run {
        batch: batch(&["a.xml"]),
        code: Some(0),
        stdout: staged.recorded(staged.xml_finding("a.xml", 1, "unclosed a").as_bytes()),
        ..Run::default()
    };
    let second = Run {
        batch: batch(&["d/b.xml"]),
        code: Some(0),
        stdout: staged.recorded(staged.xml_finding("d/b.xml", 2, "unclosed c").as_bytes()),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["xml_check"], &[first, second], &files),
        Ok(vec![
            ("a.xml".to_owned(), Some(0), "unclosed a".to_owned()),
            ("d/b.xml".to_owned(), Some(5), "unclosed c".to_owned()),
        ])
    );
}

#[test]
fn a_finding_outside_the_run_batch_is_refused() {
    let staged = staged();
    let files = texts(&[("a.xml", "<a>\n"), ("b.xml", "<b>\n")]);
    let run = Run {
        batch: batch(&["a.xml"]),
        code: Some(0),
        stderr: b"checked\n".to_vec(),
        stdout: staged.recorded(staged.xml_finding("b.xml", 1, "unclosed b").as_bytes()),
        ..Run::default()
    };
    let path = staged.scratch.resolve(Path::new("b.xml")).unwrap();
    assert_eq!(
        staged.diagnosed(&["xml_check"], &[run], &files),
        Err(Failed {
            failure: Failure::Output {
                detail: format!(
                    "xml_check reported an unchecked file: {}",
                    path.to_str().unwrap()
                ),
                tool_id: "xml_check".to_owned(),
            },
            stderr: b"checked\n".to_vec(),
        })
    );
}

#[test]
fn an_incomplete_analysis_is_an_execution_failure_with_its_stderr() {
    let staged = staged();
    let files = texts(&[("a.typ", "= A\n")]);
    let run = Run {
        batch: batch(&["a.typ"]),
        code: Some(2),
        stderr: b"error: cannot parse a.typ\n".to_vec(),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["typstyle"], &[run], &files),
        Err(Failed {
            failure: Failure::Execution {
                detail: "typstyle analysis was incomplete: error: cannot parse a.typ".to_owned(),
                tool_id: "typstyle".to_owned(),
            },
            stderr: b"error: cannot parse a.typ\n".to_vec(),
        })
    );
}

#[test]
fn a_run_for_a_step_without_a_parser_is_refused() {
    let staged = staged();
    let run = Run {
        args: vec!["--version".to_owned()],
        step: 1,
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["xml_check"], &[run], &BTreeMap::new()),
        Err(Failed {
            failure: Failure::Output {
                detail: r#"capture run ["--version"] has no parser for step 1"#.to_owned(),
                tool_id: "xml_check".to_owned(),
            },
            stderr: Vec::new(),
        })
    );
    let unknown = Run {
        code: Some(0),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["nope"], &[unknown], &BTreeMap::new()),
        Err(Failed {
            failure: Failure::Output {
                detail: "no parser named nope".to_owned(),
                tool_id: "nope".to_owned(),
            },
            stderr: Vec::new(),
        })
    );
}

#[test]
fn replaying_restores_the_files_a_run_wrote_under_the_scratch() {
    let staged = staged();
    let root = staged.scratch.root().to_str().unwrap();
    let report = staged
        .scratch
        .resolve(Path::new("out/report.json"))
        .unwrap();
    let run = Run {
        code: Some(1),
        files: BTreeMap::from([(
            String::from_utf8(staged.recorded(report.to_str().unwrap().as_bytes())).unwrap(),
            staged.recorded(format!("[{:?}]", report.to_str().unwrap()).as_bytes()),
        )]),
        stdout: staged.recorded(root.as_bytes()),
        ..Run::default()
    };
    let out = replayed("xml_check", &run, root, &staged.execroot).unwrap();
    assert_eq!(out.code, Some(1));
    assert_eq!(out.stdout, root.as_bytes());
    assert_eq!(
        fs::read_to_string(&report).unwrap(),
        format!("[{:?}]", report.to_str().unwrap())
    );
}

#[test]
fn graphql_eslint_exiting_past_its_finding_codes_is_an_execution_failure() {
    let out = Output {
        code: Some(2i32),
        stderr: b"config not found\n".to_vec(),
        stdout: Vec::new(),
    };
    assert_eq!(
        parse_output("graphql_eslint", "graphql_eslint", &out, &[], Path::new("")),
        Err(Failure::Execution {
            detail: "exit 2: config not found".to_owned(),
            tool_id: "graphql_eslint".to_owned(),
        })
    );
}

#[test]
fn vale_reads_its_failure_from_stderr_when_stdout_is_an_empty_report() {
    let out = Output {
        code: Some(2i32),
        stderr: br#"{"Code":"E201","Text":"asciidoctor not found"}"#.to_vec(),
        stdout: b"{}\n".to_vec(),
    };
    assert!(matches!(
        parse_output("vale", "vale", &out, &[], Path::new("")),
        Err(Failure::Execution { detail, .. }) if detail.contains("asciidoctor not found")
    ));
}
