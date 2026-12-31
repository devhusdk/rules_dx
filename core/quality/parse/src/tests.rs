use crate::clippy_fixes::ClippyFixes;
use crate::delegated;
use crate::{
    Batch, Failed, Failure, Output, clamp_to_text, diagnose, parse_output, replayed,
    without_scratch_root,
};
use core::slice;
use dx_host::Os;
use quality_adapter::{PlacementText, line_col_to_byte};
use quality_exec_schema::schema::{ParseStage, Run, UpstreamReports};
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{Root, tokenized};
use quality_finding::common::{FileFinding, ParseError, unplaced};
use quality_finding::{ColumnEncoding, Finding, Place, TextPosition, ToolSeverity};
use quality_plan_types::{
    DART_REPORT_REL, JET_REPORT_REL, JULIALINT_REPORT_REL, LUALS_REPORT_REL, TOMBI_REPORT_REL,
    ZANUDA_REPORT_REL,
};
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
        let stage = ParseStage {
            tool: parsers.first().cloned().unwrap_or_default(),
            parsers,
            ..ParseStage::default()
        };
        self.diagnosed_in(&stage, runs, files)
    }

    fn diagnosed_in(
        &self,
        stage: &ParseStage,
        runs: &[Run],
        files: &BTreeMap<String, String>,
    ) -> Result<Vec<(String, Option<u64>, String)>, Failed> {
        let found = diagnose(
            stage,
            runs,
            files,
            &BTreeMap::new(),
            &self.scratch,
            &self.execroot,
        )?;
        Ok(found
            .into_iter()
            .map(|diagnostic| (diagnostic.path, diagnostic.start_byte, diagnostic.message))
            .collect())
    }
}

fn context(files: &BTreeMap<String, String>) -> BTreeMap<&str, &[u8]> {
    files
        .iter()
        .map(|(rel, text)| (rel.as_str(), text.as_bytes()))
        .collect()
}

fn paths(found: Result<Vec<(String, Option<u64>, String)>, Failed>) -> Result<Vec<String>, Failed> {
    found.map(|found| found.into_iter().map(|each| each.0).collect())
}

fn texts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(rel, text)| (rel.to_owned(), text.to_owned()))
        .collect()
}

fn unchecked() -> Batch<'static> {
    Batch {
        argv: &[],
        around: &[],
        config: None,
        cwd: Path::new(""),
        docs: &[],
        names: &[],
        recheck: false,
        rels: &[],
        staged: &[],
        subject: None,
        texts: &[],
    }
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
        stderr: b"socket ${short_tmp}/s".to_vec(),
        stdout: staged.recorded(root.as_bytes()),
        ..Run::default()
    };
    let out = replayed("xml_check", &run, root, &staged.execroot).unwrap();
    assert_eq!(out.code, Some(1));
    assert_eq!(out.stderr, format!("socket {root}/s").as_bytes());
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
        parse_output("graphql_eslint", "graphql_eslint", &out, &unchecked()),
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
        parse_output("vale", "vale", &out, &unchecked()),
        Err(Failure::Execution { detail, .. }) if detail.contains("asciidoctor not found")
    ));
}

#[test]
fn a_hadolint_run_also_guards_the_input_text_of_each_file_it_checked() {
    let staged = staged();
    let files = texts(&[("Dockerfile", "FROM busybox:1.36\n")]);
    let run = Run {
        batch: batch(&["Dockerfile"]),
        code: Some(0),
        stdout: b"[]".to_vec(),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["hadolint"], &[run], &files),
        Ok(vec![(
            "Dockerfile".to_owned(),
            Some(0),
            "`FROM busybox:1.36` has no `@sha256:` digest; pin the base image by digest".to_owned(),
        )])
    );
}

#[test]
fn a_checkmake_run_also_guards_the_input_text_of_each_file_it_checked() {
    let staged = staged();
    let files = texts(&[
        (
            "Makefile",
            "ifdef A
all:
",
        ),
        (
            "rules.mk", "endif
",
        ),
    ]);
    let run = Run {
        batch: batch(&["Makefile", "rules.mk"]),
        code: Some(0),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["checkmake"], &[run], &files),
        Ok(vec![
            ("Makefile".to_owned(), Some(0), "missing 'endif'".to_owned()),
            (
                "rules.mk".to_owned(),
                Some(0),
                "extraneous 'endif'".to_owned()
            ),
        ])
    );
}

#[test]
fn checkmake_must_confirm_loading_the_config_the_plan_names() {
    let staged = staged();
    let files = texts(&[("Makefile", "all:\n")]);
    let stage = ParseStage {
        config: Some("conf/checkmake.ini".to_owned()),
        parsers: vec!["checkmake".to_owned()],
        tool: "checkmake".to_owned(),
        ..ParseStage::default()
    };
    let config = staged
        .scratch
        .resolve(Path::new("conf/checkmake.ini"))
        .unwrap();
    let loading = |path: &Path| Run {
        batch: batch(&["Makefile"]),
        code: Some(0),
        stderr: staged.recorded(
            format!("Using configuration file: {:?}\n", path.to_str().unwrap()).as_bytes(),
        ),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed_in(&stage, &[loading(&config)], &files),
        Ok(Vec::new())
    );
    let defaults = staged.scratch.resolve(Path::new("checkmake.ini")).unwrap();
    assert!(matches!(
        staged.diagnosed_in(&stage, &[loading(&defaults)], &files),
        Err(Failed { failure: Failure::Output { detail, .. }, .. })
            if detail.contains("did not confirm loading the config")
    ));
}

#[test]
fn a_per_file_tool_names_the_file_its_failed_run_checked() {
    let staged = staged();
    let files = texts(&[("a.hs", "main = pure ()\n")]);
    let run = Run {
        batch: batch(&["a.hs"]),
        code: Some(0),
        stderr: b"Loaded config\n".to_vec(),
        ..Run::default()
    };
    let path = staged.scratch.resolve(Path::new("a.hs")).unwrap();
    assert_eq!(
        staged.diagnosed(&["ormolu"], &[run], &files),
        Err(Failed {
            failure: Failure::Output {
                detail: format!(
                    "{}: {}",
                    path.to_str().unwrap(),
                    ParseError::shape("ormolu", "exit 0 with output")
                ),
                tool_id: "ormolu".to_owned(),
            },
            stderr: b"Loaded config\n".to_vec(),
        })
    );
    let batched = Run {
        batch: batch(&["a.hs", "b.hs"]),
        code: Some(0),
        ..Run::default()
    };
    let both = texts(&[("a.hs", "main = pure ()\n"), ("b.hs", "main = pure ()\n")]);
    assert_eq!(
        staged.diagnosed(&["ormolu"], &[batched], &both),
        Err(Failed {
            failure: Failure::Execution {
                detail: "ormolu checks one file per run, not 2".to_owned(),
                tool_id: "ormolu".to_owned(),
            },
            stderr: Vec::new(),
        })
    );
}

#[test]
fn tombi_reads_the_report_its_run_wrote_under_the_scratch() {
    let staged = staged();
    let files = texts(&[("a.toml", "a=1\n")]);
    let checked = staged.scratch.resolve(Path::new("a.toml")).unwrap();
    let report = staged.scratch.resolve(Path::new(TOMBI_REPORT_REL)).unwrap();
    let entries = serde_json::json!([{
        "code": "not-formatted",
        "message": "not formatted",
        "path": checked.to_str().unwrap(),
        "range": null,
    }]);
    let wrote = Run {
        batch: batch(&["a.toml"]),
        code: Some(1),
        files: BTreeMap::from([(
            String::from_utf8(staged.recorded(report.to_str().unwrap().as_bytes())).unwrap(),
            staged.recorded(entries.to_string().as_bytes()),
        )]),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed(&["tombi"], &[wrote], &files)),
        Ok(vec!["a.toml".to_owned()])
    );
    let fresh = self::staged();
    let silent = Run {
        batch: batch(&["a.toml"]),
        code: Some(2),
        stderr: b"panicked\n".to_vec(),
        ..Run::default()
    };
    assert!(matches!(
        fresh.diagnosed(&["tombi"], &[silent], &files),
        Err(Failed { failure: Failure::Execution { detail, .. }, .. })
            if detail.starts_with("no diagnostics file (exit Some(2)): ")
                && detail.ends_with(": panicked")
    ));
}

#[test]
fn prettier_findings_by_workspace_rel_land_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[("a.js", "a;\n"), ("d/b.js", "b ;\n")]);
    let run = Run {
        batch: batch(&["a.js", "d/b.js"]),
        code: Some(1),
        stderr: b"[warn] d/b.js\n[warn] Code style issues found in the above file. Run Prettier with --write to fix.\n".to_vec(),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed(&["prettier"], &[run], &files)),
        Ok(vec!["d/b.js".to_owned()])
    );
}

#[test]
fn biome_findings_named_from_its_config_directory_land_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[("web/a.js", "debugger;\n")]);
    let stage = ParseStage {
        config: Some("web/biome.json".to_owned()),
        parsers: vec!["biome".to_owned()],
        tool: "biome".to_owned(),
        ..ParseStage::default()
    };
    let report = serde_json::json!({
        "command": "lint",
        "diagnostics": [{
            "category": "lint/suspicious/noDebugger",
            "location": {
                "end": {"column": 10, "line": 1},
                "path": Path::new("a.js").to_str().unwrap(),
                "start": {"column": 1, "line": 1},
            },
            "message": "This is an unexpected use of the debugger statement.",
            "severity": "error",
        }],
    });
    let run = Run {
        batch: batch(&["web/a.js"]),
        code: Some(1),
        stdout: report.to_string().into_bytes(),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed_in(&stage, &[run], &files)),
        Ok(vec!["web/a.js".to_owned()])
    );
}

#[test]
fn tombi_findings_named_from_its_config_directory_land_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[("web/a.toml", "a=1\n")]);
    let stage = ParseStage {
        config: Some("web/tombi.toml".to_owned()),
        parsers: vec!["tombi".to_owned()],
        tool: "tombi".to_owned(),
        ..ParseStage::default()
    };
    let report = staged.scratch.resolve(Path::new(TOMBI_REPORT_REL)).unwrap();
    let entries = serde_json::json!([{
        "code": "not-formatted",
        "message": "not formatted",
        "path": "a.toml",
        "range": null,
    }]);
    let run = Run {
        batch: batch(&["web/a.toml"]),
        code: Some(1),
        files: BTreeMap::from([(
            String::from_utf8(staged.recorded(report.to_str().unwrap().as_bytes())).unwrap(),
            staged.recorded(entries.to_string().as_bytes()),
        )]),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed_in(&stage, &[run], &files)),
        Ok(vec!["web/a.toml".to_owned()])
    );
}

#[test]
fn scalafix_may_run_no_rule_only_on_the_recheck() {
    let staged = staged();
    let files = texts(&[("A.scala", "object A\n")]);
    let stage = ParseStage {
        parsers: vec!["scalafix".to_owned()],
        tool: "scalafix".to_owned(),
        ..ParseStage::default()
    };
    let run = |recheck: bool| Run {
        batch: batch(&["A.scala"]),
        code: Some(256),
        recheck,
        stdout: b"No rules requested to run\n".to_vec(),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed_in(&stage, &[run(true)], &files)),
        Ok(Vec::new())
    );
    assert!(matches!(
        staged.diagnosed_in(&stage, &[run(false)], &files),
        Err(Failed { failure: Failure::Output { detail, .. }, .. })
            if detail.contains("set rules")
    ));
}

#[test]
fn a_failing_batch_is_read_from_the_per_file_reruns_that_follow_it() {
    let staged = staged();
    let files = texts(&[("a.toml", "a = 1\n"), ("b.toml", "b=1\n")]);
    let stage = ParseStage {
        parsers: vec!["taplo_format".to_owned()],
        per_file_on_failure: true,
        tool: "taplo".to_owned(),
        ..ParseStage::default()
    };
    let unnamed = Run {
        batch: batch(&["a.toml", "b.toml"]),
        code: Some(1),
        ..Run::default()
    };
    let rerun = |rel: &str, code: i32| Run {
        batch: batch(&[rel]),
        code: Some(code),
        optional: true,
        ..Run::default()
    };
    let reruns = [unnamed.clone(), rerun("a.toml", 0), rerun("b.toml", 1)];
    assert_eq!(
        paths(staged.diagnosed_in(&stage, &reruns, &files)),
        Ok(vec!["b.toml".to_owned()])
    );
    assert!(matches!(
        staged.diagnosed_in(&stage, &[unnamed], &files),
        Err(Failed { failure: Failure::Output { detail, .. }, .. })
            if detail.contains("names no file for every input")
    ));
}

#[test]
fn a_batch_cut_short_by_one_broken_file_keeps_the_other_files_findings() {
    let staged = staged();
    let files = texts(&[("a.jsonnet", "{a:1}\n"), ("b.jsonnet", "{\n")]);
    let stage = ParseStage {
        parsers: vec!["jsonnetfmt".to_owned()],
        per_file_on_failure: true,
        tool: "jsonnetfmt".to_owned(),
        ..ParseStage::default()
    };
    let on = |rel: &str| {
        staged
            .scratch
            .resolve(Path::new(rel))
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let broken = format!("{}:2:1 Unexpected end of file\n", on("b.jsonnet"));
    let cut_short = Run {
        batch: batch(&["b.jsonnet", "a.jsonnet"]),
        code: Some(1),
        stderr: staged.recorded(broken.as_bytes()),
        ..Run::default()
    };
    let unformatted = Run {
        batch: batch(&["a.jsonnet"]),
        code: Some(2),
        optional: true,
        stdout: staged.recorded(format!("{}\n", on("a.jsonnet")).as_bytes()),
        ..Run::default()
    };
    let failing = Run {
        batch: batch(&["b.jsonnet"]),
        code: Some(1),
        optional: true,
        stderr: staged.recorded(broken.as_bytes()),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed_in(&stage, &[cut_short, unformatted, failing], &files)),
        Ok(vec!["a.jsonnet".to_owned(), "b.jsonnet".to_owned()])
    );
}

#[test]
fn tinymist_checking_one_file_reports_on_every_file_of_the_stage() {
    let staged = staged();
    let files = texts(&[("a.typ", "#import \"b.typ\"\n"), ("b.typ", "#x\n")]);
    let imported = staged.scratch.resolve(Path::new("b.typ")).unwrap();
    let run = Run {
        batch: batch(&["a.typ"]),
        code: Some(1),
        stdout: staged.recorded(
            format!("{}:1:2: error: unknown variable: x\n", imported.display()).as_bytes(),
        ),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed(&["tinymist"], &[run], &files)),
        Ok(vec!["b.typ".to_owned()])
    );
}

#[test]
fn buildifier_keeps_its_capability_half_and_a_syntax_error_at_the_end_of_the_text() {
    let staged = staged();
    let text = "x = 1\ny = \"\u{1F600}\u{e9}\"";
    let files = texts(&[("BUILD.bazel", text)]);
    let checked = staged.scratch.resolve(Path::new("BUILD.bazel")).unwrap();
    let report = |valid: bool, warnings: serde_json::Value| Run {
        batch: batch(&["BUILD.bazel"]),
        code: Some(if valid { 4 } else { 1 }),
        stdout: staged.recorded(
            serde_json::json!({"files": [{
                "filename": checked.to_str().unwrap(),
                "formatted": false,
                "valid": valid,
                "warnings": warnings,
            }]})
            .to_string()
            .as_bytes(),
        ),
        stderr: if valid {
            Vec::new()
        } else {
            staged
                .recorded(format!("{}:99:1: syntax error near EOF\n", checked.display()).as_bytes())
        },
        ..Run::default()
    };
    let warned = serde_json::json!([{
        "category": "load",
        "end": {"column": 2, "line": 1},
        "message": "Loaded symbol is unused.",
        "start": {"column": 1, "line": 1},
    }]);
    let kinds = |parser: &str, run: Run| {
        staged
            .diagnosed(&[parser], &[run], &files)
            .map(|found| found.into_iter().map(|each| each.2).collect::<Vec<_>>())
    };
    let lint = kinds("buildifier", report(true, warned.clone())).unwrap();
    let format = kinds("buildifier_format", report(true, warned)).unwrap();
    assert_eq!(lint.len(), 1, "{lint:?}");
    assert!(lint[0].contains("unused"), "{lint:?}");
    assert_eq!(format.len(), 1, "{format:?}");
    assert!(!format[0].contains("unused"), "{format:?}");
    for parser in ["buildifier", "buildifier_format"] {
        let found = staged
            .diagnosed(&[parser], &[report(false, serde_json::json!([]))], &files)
            .unwrap();
        assert_eq!(
            found.iter().map(|each| each.1).collect::<Vec<_>>(),
            vec![Some(u64::try_from(text.len()).unwrap())],
            "{parser}: {found:?}"
        );
    }
}

#[test]
fn clamp_lands_past_a_non_ascii_last_line_in_every_column_encoding() {
    let text = "x = 1\ny = \"\u{1F600}\u{e9}\"\t\r";
    for (encoding, column) in [
        (ColumnEncoding::Utf16, 12),
        (ColumnEncoding::Scalars, 11),
        (ColumnEncoding::Utf8, 15),
        (ColumnEncoding::ScalarsTabs { width: 4 }, 14),
    ] {
        let mut found = FileFinding {
            file: "BUILD.bazel".to_owned(),
            finding: Finding {
                tool_id: "buildifier".to_owned(),
                rule_id: String::new(),
                message: "unexpected end of file".to_owned(),
                severity: ToolSeverity::Error,
                start: TextPosition {
                    line: 99,
                    column: 1,
                },
                end: None,
                suggestions: Vec::new(),
                encoding,
                related: Vec::new(),
            },
        };
        clamp_to_text(
            &mut found.finding,
            text,
            &PlacementText::new(text).expect("placeable"),
        );
        let start = found.finding.start;
        assert_eq!((start.line, start.column), (2, column), "{encoding:?}");
        assert_eq!(
            line_col_to_byte(text, start.line, start.column, encoding),
            Some(u64::try_from(text.len()).unwrap()),
            "{encoding:?}"
        );
    }
}

#[test]
fn clamp_leaves_a_finding_on_the_whole_file() {
    let mut found = unplaced(
        "buildifier",
        &["BUILD.bazel"],
        String::new(),
        "unreadable".to_owned(),
        ToolSeverity::Error,
    )
    .unwrap();
    clamp_to_text(
        &mut found.finding,
        "x = 1\n",
        &PlacementText::new("x = 1\n").expect("placeable"),
    );
    assert_eq!(found.finding.place(), Place::File);
}

#[test]
fn fantomas_findings_by_workspace_rel_land_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[("fs/A.fs", "let a = 1\n"), ("fs/B.fs", "let  b = 1\n")]);
    let run = Run {
        batch: batch(&["fs/A.fs", "fs/B.fs"]),
        code: Some(99),
        stdout: br#"{"files": [{"path": "fs/A.fs", "status": "unchanged"}, {"path": "fs/B.fs", "status": "needs-formatting"}]}"#.to_vec(),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed(&["fantomas"], &[run], &files)),
        Ok(vec!["fs/B.fs".to_owned()])
    );
}

#[test]
fn dart_reads_its_view_of_the_report_from_stdout_or_the_summary_file() {
    let staged = staged();
    let files = texts(&[("dart/a.dart", "import 'b.dart';\n")]);
    let checked = staged.scratch.resolve(Path::new("dart/a.dart")).unwrap();
    let scratch_file = |rel: &str| staged.scratch.resolve(Path::new(rel)).unwrap();
    let diagnostic = |code: &str, severity: &str, kind: &str, message: String| {
        serde_json::json!({
            "code": code,
            "severity": severity,
            "type": kind,
            "location": {"file": checked.to_str().unwrap(), "range": {
                "start": {"offset": 0, "line": 1, "column": 1},
                "end": {"offset": 1, "line": 1, "column": 2},
            }},
            "problemMessage": message,
        })
    };
    let report = staged.recorded(
        serde_json::json!({"version": 1, "diagnostics": [
            diagnostic(
                "unused_import",
                "WARNING",
                "HINT",
                format!("Unused import: '{}'.", scratch_file("dart/b.dart").display()),
            ),
            diagnostic(
                "invalid_assignment",
                "ERROR",
                "COMPILE_TIME_ERROR",
                "A value can't be assigned.".to_owned(),
            ),
        ]})
        .to_string()
        .as_bytes(),
    );
    let printed = Run {
        batch: batch(&["dart/a.dart"]),
        code: Some(3),
        stdout: report.clone(),
        ..Run::default()
    };
    let written = Run {
        files: BTreeMap::from([(
            String::from_utf8(
                staged.recorded(scratch_file(DART_REPORT_REL).to_str().unwrap().as_bytes()),
            )
            .unwrap(),
            report,
        )]),
        stdout: Vec::new(),
        ..printed.clone()
    };
    let messages = |parser: &str, run: &Run| {
        staged
            .diagnosed(&[parser], slice::from_ref(run), &files)
            .map(|found| found.into_iter().map(|each| each.2).collect::<Vec<_>>())
    };
    for (lint, typecheck, run) in [
        ("dart_lint", "dart_typecheck", &printed),
        ("dart_summaries_lint", "dart_summaries_typecheck", &written),
    ] {
        let linted = messages(lint, run).unwrap();
        assert_eq!(linted.len(), 1, "{lint}: {linted:?}");
        let separator = std::path::MAIN_SEPARATOR;
        assert!(
            linted[0].contains(&format!("'dart{separator}b.dart'")),
            "{lint}: {linted:?}"
        );
        let typed = messages(typecheck, run).unwrap();
        assert_eq!(typed.len(), 1, "{typecheck}: {typed:?}");
        assert!(
            typed[0].contains("can't be assigned"),
            "{typecheck}: {typed:?}"
        );
    }
    fs::remove_file(scratch_file(DART_REPORT_REL)).unwrap();
    assert!(matches!(
        messages("dart_summaries_lint", &printed),
        Err(Failed { failure: Failure::Execution { detail, .. }, .. }) if detail.contains("no diagnostics file")
    ));
}

#[test]
fn gplint_findings_and_messages_name_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[
        ("f/a.feature", "Feature:\n"),
        ("f/b.feature", "Feature: b\n"),
    ]);
    let checked = staged.scratch.resolve(Path::new("f/a.feature")).unwrap();
    let clean = staged.scratch.resolve(Path::new("f/b.feature")).unwrap();
    let report = serde_json::json!([{
        "filePath": clean.to_str().unwrap(),
        "errors": [],
    }, {
        "filePath": checked.to_str().unwrap(),
        "errors": [{
            "level": 2,
            "message": format!("Missing Feature name in {}", checked.display()),
            "rule": "no-unnamed-features",
            "line": 1,
            "column": 1,
        }],
    }]);
    let run = Run {
        batch: batch(&["f/a.feature", "f/b.feature"]),
        code: Some(1),
        stdout: staged.recorded(report.to_string().as_bytes()),
        ..Run::default()
    };
    let found = staged
        .diagnosed(&["gplint"], slice::from_ref(&run), &files)
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "f/a.feature");
    assert!(found[0].2.contains("in f/a.feature"), "{found:?}");
    let silent = Run {
        stdout: Vec::new(),
        stderr: b"Error running gplint\n".to_vec(),
        ..run
    };
    assert!(matches!(
        staged.diagnosed(&["gplint"], &[silent], &files),
        Err(Failed { failure: Failure::Execution { detail, .. }, .. }) if detail.contains("printed no report")
    ));
}

#[test]
fn ruff_places_a_notebook_cell_finding_in_the_notebook_text() {
    let staged = staged();
    let notebook = r#"{"cells": [{"cell_type": "code", "execution_count": null, "metadata": {}, "outputs": [], "source": ["import os\n"]}], "metadata": {"language_info": {"name": "python"}}, "nbformat": 4, "nbformat_minor": 5}"#;
    let files = texts(&[("n.ipynb", notebook), ("x.py", "import sys\n")]);
    let name = |rel: &str| {
        staged
            .scratch
            .resolve(Path::new(rel))
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let unused = |code: &str, file: String, cell: Option<u64>, module: &str| {
        serde_json::json!({
            "cell": cell,
            "code": code,
            "end_location": {"column": 8 + module.len(), "row": 1},
            "filename": file,
            "location": {"column": 8, "row": 1},
            "message": format!("`{module}` imported but unused"),
            "severity": "error",
        })
    };
    for (parser, code) in [("ruff", "F401"), ("ruff_format", "unformatted")] {
        let report = serde_json::json!([
            unused(code, name("n.ipynb"), Some(1), "os"),
            unused(code, name("x.py"), None, "sys"),
        ]);
        let run = Run {
            batch: batch(&["n.ipynb", "x.py"]),
            code: Some(1),
            stdout: staged.recorded(report.to_string().as_bytes()),
            ..Run::default()
        };
        let found = staged
            .diagnosed(&[parser], slice::from_ref(&run), &files)
            .unwrap();
        let in_cell = notebook.find("import os").unwrap() + "import ".len();
        assert_eq!(
            found,
            [
                (
                    "n.ipynb".to_owned(),
                    Some(u64::try_from(in_cell).unwrap()),
                    "cell 1, line 1: `os` imported but unused".to_owned()
                ),
                (
                    "x.py".to_owned(),
                    Some(7),
                    "`sys` imported but unused".to_owned()
                ),
            ],
            "{parser}"
        );
    }
}

#[test]
fn notebook_outputs_findings_land_on_the_notebooks_the_run_checked() {
    let staged = staged();
    let notebook = r#"{"cells": [], "metadata": {}, "nbformat": 4, "nbformat_minor": 5}"#;
    let files = texts(&[("n.ipynb", notebook)]);
    let checked = staged.scratch.resolve(Path::new("n.ipynb")).unwrap();
    let line = serde_json::json!({
        "cell": 1,
        "column": 1,
        "line": 1,
        "message": "cell 1 has outputs",
        "path": checked.to_str().unwrap(),
        "rule": "cell-outputs",
    });
    let run = Run {
        batch: batch(&["n.ipynb"]),
        code: Some(1),
        stdout: staged.recorded(format!("{line}\n").as_bytes()),
        ..Run::default()
    };
    let found = staged
        .diagnosed(&["notebook_outputs"], &[run], &files)
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, "n.ipynb");
}

#[test]
fn markdown_check_findings_by_workspace_rel_land_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[
        ("README.md", "# Readme\n"),
        ("doc/guide.md", "# Guide\n\n### Deep\n"),
    ]);
    let run = Run {
        batch: batch(&["README.md", "doc/guide.md"]),
        code: Some(0),
        stdout: br#"{"path":"doc/guide.md","line":3,"kind":"heading-hierarchy","message":"heading skips a level"}"#
            .to_vec(),
        ..Run::default()
    };
    assert_eq!(
        paths(staged.diagnosed(&["markdown_check"], &[run], &files)),
        Ok(vec!["doc/guide.md".to_owned()])
    );
}

#[test]
fn php_reports_keep_the_findings_on_the_files_the_run_checked() {
    let staged = staged();
    let files = texts(&[("p/a.php", "<?php\nf();\n"), ("p/clean.php", "<?php\n")]);
    let checked = staged.scratch.resolve(Path::new("p/a.php")).unwrap();
    let name = checked.to_str().unwrap();
    let phpcs = serde_json::json!({
        "totals": {"errors": 1, "warnings": 0, "fixable": 1},
        "files": {name: {"errors": 1, "warnings": 0, "messages": [{
            "message": "Header blocks must be separated by a single blank line",
            "source": "PSR12.Files.FileHeader.SpacingAfterTagBlock",
            "severity": 5,
            "fixable": true,
            "type": "ERROR",
            "line": 2,
            "column": 1,
        }]}},
    });
    let phpstan = serde_json::json!({
        "totals": {"errors": 0, "file_errors": 2},
        "files": {
            name: {"errors": 1, "messages": [{
                "message": "Method f() should return int.",
                "line": 2,
                "ignorable": true,
                "identifier": "return.type",
            }]},
            "/elsewhere/dep.php": {"errors": 1, "messages": [{"message": "x", "line": 1, "ignorable": true}]},
        },
        "errors": [],
    });
    for (parser, report) in [("phpcs", phpcs), ("phpstan", phpstan)] {
        let run = Run {
            batch: batch(&["p/a.php", "p/clean.php"]),
            code: Some(1),
            stdout: staged.recorded(report.to_string().as_bytes()),
            ..Run::default()
        };
        assert_eq!(
            paths(staged.diagnosed(&[parser], &[run], &files)),
            Ok(vec!["p/a.php".to_owned()]),
            "{parser}"
        );
    }
}

#[test]
fn rustfmt_keeps_stage_findings_once_and_fails_on_a_supporting_file_it_cannot_parse() {
    let staged = staged();
    let text = "mod m;\nfn  a(){b();}\nfn b() {\n    m!(1 2   \n    3);\n}\n";
    let files = texts(&[("src/lib.rs", text)]);
    let sibling = "src/m.rs".to_owned();
    let lib = staged.scratch.resolve(Path::new("src/lib.rs")).unwrap();
    let m = staged.scratch.resolve(Path::new(&sibling)).unwrap();
    let stage = ParseStage {
        parsers: vec!["rustfmt".to_owned()],
        tool: "rustfmt".to_owned(),
        ..ParseStage::default()
    };
    let diagnosed = |stdout: String, stderr: String| {
        let run = Run {
            batch: batch(&["src/lib.rs"]),
            code: Some(1),
            stderr: staged.recorded(stderr.as_bytes()),
            stdout: staged.recorded(stdout.as_bytes()),
            ..Run::default()
        };
        diagnose(
            &stage,
            &[run],
            &files,
            &BTreeMap::from([(sibling.as_str(), [].as_slice())]),
            &staged.scratch,
            &staged.execroot,
        )
        .map(|found| {
            found
                .into_iter()
                .map(|each| (each.path, each.start_byte))
                .collect::<Vec<_>>()
        })
        .map_err(|failed| failed.failure)
    };
    let diff = format!(
        "Diff in {}:1:\n mod m;\n-fn  a(){{b();}}\n+fn a() {{\n+    b();\n+}}\n fn b() {{\n     m!(1 2   \n     3);\n",
        lib.display()
    );
    assert_eq!(
        diagnosed(diff.repeat(2), String::new()),
        Ok(vec![("src/lib.rs".to_owned(), Some(0))])
    );
    assert_eq!(
        diagnosed(
            String::new(),
            format!("error: unclosed delimiter\n --> {}:1:3\n", m.display())
        ),
        Err(Failure::Execution {
            detail: "rustfmt cannot parse supporting file src/m.rs: error: unclosed delimiter"
                .to_owned(),
            tool_id: "rustfmt".to_owned(),
        })
    );
    assert_eq!(
        diagnosed(
            diff,
            format!(
                "error[internal]: left behind trailing whitespace\n --> {}:3:3:5\n\nerror[internal]: left behind trailing whitespace\n --> {}:6:6:11\n",
                m.display(),
                lib.display()
            )
        ),
        Ok(vec![
            ("src/lib.rs".to_owned(), Some(0)),
            (
                "src/lib.rs".to_owned(),
                text.find("   \n")
                    .and_then(|start| u64::try_from(start).ok())
            ),
        ])
    );
    let stray = staged.scratch.resolve(Path::new("src/other.rs")).unwrap();
    assert_eq!(
        diagnosed(
            format!("Diff in {}:1:\n", stray.display()),
            "warning: done\n".to_owned()
        ),
        Err(Failure::Execution {
            detail: format!(
                "rustfmt failed with exit 1: rustfmt reported an unchecked file: {}; warning: done",
                Path::new("src").join("other.rs").display()
            ),
            tool_id: "rustfmt".to_owned(),
        })
    );
}

#[test]
fn lychee_messages_drop_the_scratch_file_url() {
    let staged = staged();
    let files = texts(&[("docs/a.md", "[x](b.md)\n")]);
    let checked = staged.scratch.resolve(Path::new("docs/a.md")).unwrap();
    let root = staged.scratch.root().to_str().unwrap().replace('\\', "/");
    let url = format!("file:///{}/docs/b.md", root.trim_start_matches('/'));
    let report = serde_json::json!({
        "error_map": {
            checked.to_str().unwrap(): [{
                "url": url,
                "status": {"text": "Cannot find file"},
                "span": {"line": 1, "column": 1},
            }],
        },
    });
    let run = Run {
        batch: batch(&["docs/a.md"]),
        code: Some(2),
        stdout: report.to_string().into_bytes(),
        ..Run::default()
    };
    let found = staged.diagnosed(&["lychee"], &[run], &files).unwrap();
    assert_eq!(
        found
            .into_iter()
            .map(|each| (each.0, each.2))
            .collect::<Vec<_>>(),
        [(
            "docs/a.md".to_owned(),
            "docs/b.md: Cannot find file".to_owned()
        )]
    );
}

#[test]
fn lychee_findings_of_a_made_page_have_the_place_in_the_source() {
    let staged = staged();
    let files = texts(&[("docs/a.rst", "Title\n\n`x <b.rst>`_ and `y <gone.rst>`_\n")]);
    let page = staged
        .scratch
        .resolve(Path::new("docs/a.rst.dx-links.html"))
        .unwrap();
    let report = |line: u64| Run {
        batch: batch(&["docs/a.rst"]),
        code: Some(2),
        stdout: serde_json::json!({
            "error_map": {
                page.to_str().unwrap(): [{
                    "url": "gone.rst",
                    "status": {"text": "Cannot find file"},
                    "span": {"line": line, "column": 1},
                }],
            },
        })
        .to_string()
        .into_bytes(),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["lychee"], &[report(2)], &files).unwrap(),
        [(
            "docs/a.rst".to_owned(),
            Some(28),
            "gone.rst: Cannot find file".to_owned()
        )]
    );
    let _missing = staged
        .diagnosed(&["lychee"], &[report(3)], &files)
        .unwrap_err();
}

#[test]
fn preflight_findings_land_beside_the_findings_of_the_runs_over_the_rest() {
    let staged = staged();
    let template = "AWSTemplateFormatVersion: \"2010-09-09\"\nResources:\n  Bucket:\n    Type: AWS::S3::Bucket\n    Properties:\n      Bogus: x\n";
    let files = texts(&[("a.yaml", template), ("b.yaml", "plain: 1\n")]);
    let linted = staged.scratch.resolve(Path::new("a.yaml")).unwrap();
    let report = serde_json::json!([{
        "Filename": linted.to_str().unwrap(),
        "Level": "Error",
        "Location": {"End": {"ColumnNumber": 12, "LineNumber": 6}, "Path": null, "Start": {"ColumnNumber": 7, "LineNumber": 6}},
        "Message": "Bogus was unexpected",
        "Rule": {"Id": "E3002"},
    }]);
    let run = Run {
        batch: batch(&["a.yaml"]),
        code: Some(2),
        stdout: staged.recorded(report.to_string().as_bytes()),
        ..Run::default()
    };
    let found = staged.diagnosed(&["cfn_lint"], &[run], &files).unwrap();
    let paths: Vec<&str> = found.iter().map(|each| each.0.as_str()).collect();
    assert_eq!(paths, ["b.yaml", "a.yaml"], "{found:?}");
    assert!(
        found[0].2.starts_with("not a CloudFormation template"),
        "{found:?}"
    );
}

#[test]
fn kubeconform_findings_land_on_the_file_whose_document_the_report_names() {
    let staged = staged();
    let files = texts(&[
        (
            "a.yaml",
            "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n",
        ),
        (
            "b.yaml",
            "plain: 1\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n",
        ),
    ]);
    let second = staged
        .scratch
        .resolve(Path::new("dx-kubeconform/docs/1.yaml"))
        .unwrap();
    let report = serde_json::json!({"resources": [{
        "filename": second.to_str().unwrap(),
        "kind": "Deployment",
        "name": "web",
        "version": "apps/v1",
        "status": "statusInvalid",
        "msg": "",
        "validationErrors": [{"path": "/spec", "msg": "missing properties: 'selector'"}],
    }]});
    let run = Run {
        batch: batch(&["a.yaml", "b.yaml"]),
        code: Some(1),
        stdout: staged.recorded(report.to_string().as_bytes()),
        ..Run::default()
    };
    let found = staged.diagnosed(&["kubeconform"], &[run], &files).unwrap();
    let placed: Vec<(&str, &str)> = found
        .iter()
        .map(|each| (each.0.as_str(), each.2.as_str()))
        .collect();
    assert_eq!(
        placed,
        [
            (
                "b.yaml",
                "not a Kubernetes manifest: the document has neither apiVersion nor kind"
            ),
            ("b.yaml", "/spec: missing properties: 'selector'"),
        ]
    );
}

fn bicep_report(results: &[(&Path, &str)]) -> Vec<u8> {
    let results: Vec<serde_json::Value> = results
        .iter()
        .map(|&(file, rule)| {
            serde_json::json!({
                "ruleId": rule,
                "level": "error",
                "message": {"text": format!("message {rule}")},
                "locations": [{"physicalLocation": {
                    "artifactLocation": {"uri": format!("file://{}", file.to_str().unwrap())},
                    "region": {"startLine": 1, "charOffset": 1},
                }}],
            })
        })
        .collect();
    serde_json::json!({"version": "2.1.0", "runs": [{"tool": {"driver": {"name": "bicep"}}, "results": results}]})
        .to_string()
        .into_bytes()
}

#[test]
fn bicep_keeps_the_findings_on_the_checked_file_and_fails_on_a_referenced_module() {
    let staged = staged();
    let files = texts(&[("a.bicep", "param a string\n")]);
    let own = staged.scratch.resolve(Path::new("a.bicep")).unwrap();
    let module = staged.scratch.resolve(Path::new("m.bicep")).unwrap();
    let module_rel = "m.bicep".to_owned();
    let report = |results: &[(&Path, &str)]| Run {
        batch: batch(&["a.bicep"]),
        code: Some(1),
        stdout: staged.recorded(&bicep_report(results)),
        ..Run::default()
    };
    let stage = |parser: &str| ParseStage {
        parsers: vec![parser.to_owned()],
        tool: "bicep".to_owned(),
        ..ParseStage::default()
    };
    let diagnosed = |parser: &str, checked: Run| {
        diagnose(
            &stage(parser),
            &[checked],
            &files,
            &BTreeMap::from([(module_rel.as_str(), [].as_slice())]),
            &staged.scratch,
            &staged.execroot,
        )
        .map(|found| {
            found
                .into_iter()
                .map(|each| (each.path, each.message))
                .collect::<Vec<_>>()
        })
        .map_err(|failed| failed.failure)
    };
    assert_eq!(
        diagnosed("bicep", report(&[(&own, "BCP062"), (&module, "BCP035")])),
        Ok(vec![("a.bicep".to_owned(), "message BCP062".to_owned())])
    );
    assert_eq!(
        diagnosed("bicep", report(&[(&module, "BCP035")])),
        Err(Failure::Execution {
            detail: "bicep lint failed in a module that a.bicep references".to_owned(),
            tool_id: "bicep".to_owned(),
        })
    );
    assert_eq!(
        diagnosed("bicep_syntax", report(&[(&own, "BCP018")])),
        Err(Failure::Execution {
            detail: "a.bicep:1:1 does not parse: BCP018 message BCP018".to_owned(),
            tool_id: "bicep".to_owned(),
        })
    );
    assert_eq!(
        diagnosed("bicep_syntax", report(&[(&own, "BCP062")])),
        Ok(Vec::new())
    );
}

#[test]
fn scratch_root_is_dropped_in_the_native_spelling() {
    let root = if Os::host() == Os::Windows {
        r"D:\s\dx-scratch-a"
    } else {
        "/s/dx-scratch-a"
    };
    let sep = std::path::MAIN_SEPARATOR;
    let message = format!("originally at: {root}{sep}m{sep}a.fbs:2");
    assert_eq!(
        without_scratch_root(&message, Path::new(root)),
        format!("originally at: m{sep}a.fbs:2")
    );
}

#[test]
fn verbatim_scratch_root_is_dropped_in_forward_slashes() {
    let root = Path::new(r"\\?\D:\s\dx-scratch-a");
    assert_eq!(
        without_scratch_root("at: //?/D:/s/dx-scratch-a/m/a.fbs:2", root),
        "at: m/a.fbs:2"
    );
}

#[test]
fn schema_typecheck_keeps_errors_and_every_finding_drops_the_scratch_from_its_message() {
    let staged = staged();
    let files = texts(&[("pkg/a.fbs", "table T {\n  Bad: int;\n}\n")]);
    let path = staged.scratch.resolve(Path::new("pkg/a.fbs")).unwrap();
    let name = path.to_str().unwrap();
    let stderr = format!(
        "warning:\n  {name}:2: 3: warning: field names should be lowercase\n\
         error:\n  {name}:1: 9: error: type referenced but not defined, originally at: {name}:1\n"
    );
    let run = Run {
        batch: batch(&["pkg/a.fbs"]),
        code: Some(1),
        stderr: staged.recorded(stderr.as_bytes()),
        stdout: staged.recorded(format!("out/a_generated.h: \\\n {name}\n").as_bytes()),
        ..Run::default()
    };
    let sep = std::path::MAIN_SEPARATOR;
    let error = (
        "pkg/a.fbs".to_owned(),
        Some(8),
        format!("type referenced but not defined, originally at: pkg{sep}a.fbs:1"),
    );
    let warning = (
        "pkg/a.fbs".to_owned(),
        Some(12),
        "field names should be lowercase".to_owned(),
    );
    let errors = staged.diagnosed(&["flatc_errors"], slice::from_ref(&run), &files);
    let all = staged.diagnosed(&["flatc"], &[run], &files);
    assert_eq!(
        (errors, all),
        (Ok(vec![error.clone()]), Ok(vec![warning, error]))
    );
}

#[test]
fn a_schema_include_outside_the_scratch_is_an_execution_failure() {
    let staged = staged();
    let files = texts(&[("pkg/a.thrift", "include \"../b.thrift\"\n")]);
    let path = staged.scratch.resolve(Path::new("pkg/a.thrift")).unwrap();
    let absolute = Path::new(&staged.execroot).join("b.thrift");
    let parent = path.with_file_name("..").join("..").join("b.thrift");
    for outside in [absolute, parent] {
        let stdout = format!(
            "Scanning {} for includes\nScanning {} for includes\n",
            path.display(),
            outside.display()
        );
        let run = Run {
            batch: batch(&["pkg/a.thrift"]),
            code: Some(0),
            stdout: staged.recorded(stdout.as_bytes()),
            ..Run::default()
        };
        assert_eq!(
            staged.diagnosed(&["thrift"], &[run], &files),
            Err(Failed {
                failure: Failure::Execution {
                    detail: format!(
                        "include '{}' is outside the declared inputs of pkg/a.thrift",
                        outside.display()
                    ),
                    tool_id: "thrift".to_owned(),
                },
                stderr: Vec::new(),
            })
        );
    }
}

#[test]
fn an_avdl_import_must_stay_inside_the_scratch() {
    let staged = staged();
    let run = Run {
        batch: batch(&["pkg/a.avdl"]),
        code: Some(0),
        ..Run::default()
    };
    let diagnosed = |source: &str| {
        staged
            .diagnosed(
                &["avro_tools"],
                slice::from_ref(&run),
                &texts(&[("pkg/a.avdl", source)]),
            )
            .map_err(|failed| failed.failure)
    };
    assert_eq!(
        diagnosed("protocol P { import schema \"../b.avsc\"; }\n"),
        Ok(Vec::new())
    );
    let outside = staged.scratch.root().with_file_name("outside.avsc");
    assert_eq!(
        diagnosed("protocol P { import idl \"b.avdl\"; import schema \"../../outside.avsc\"; }\n"),
        Err(Failure::Execution {
            detail: format!(
                "include '{}' is outside the declared inputs of pkg/a.avdl",
                outside.display()
            ),
            tool_id: "avro_tools".to_owned(),
        })
    );
}

#[test]
fn buf_reports_a_copy_on_its_owned_file_and_refuses_a_broken_import() {
    let staged = staged();
    let owned = "syntax = \"proto3\";\n";
    let files = texts(&[("api/a.proto", owned)]);
    let around = texts(&[
        ("gen/api/a.proto", owned),
        ("gen/b.proto", "syntax = \"proto2\";\n"),
    ]);
    let around = context(&around);
    for parser in ["buf_breaking", "buf_build", "buf_lint"] {
        let diagnosed = |rel: &str| {
            let path = staged.scratch.resolve(Path::new(rel)).unwrap();
            let record = serde_json::json!({
                "message": "broken",
                "path": path.to_str().unwrap(),
                "start_column": 1,
                "start_line": 1,
                "type": "COMPILE",
            });
            let report = staged.recorded(format!("{record}\n").as_bytes());
            let (stderr, stdout) = if parser == "buf_build" {
                (report, Vec::new())
            } else {
                (Vec::new(), report)
            };
            let run = Run {
                batch: batch(&["api/a.proto"]),
                code: Some(100),
                stderr,
                stdout,
                ..Run::default()
            };
            let stage = ParseStage {
                parsers: vec![parser.to_owned()],
                tool: "buf".to_owned(),
                ..ParseStage::default()
            };
            diagnose(
                &stage,
                &[run],
                &files,
                &around,
                &staged.scratch,
                &staged.execroot,
            )
            .map(|found| found.into_iter().map(|each| each.path).collect::<Vec<_>>())
            .map_err(|failed| failed.failure)
        };
        assert_eq!(
            diagnosed("gen/api/a.proto"),
            Ok(vec!["api/a.proto".to_owned()]),
            "{parser}"
        );
        assert!(
            matches!(
                diagnosed("gen/b.proto"),
                Err(Failure::Execution { detail, .. }) if detail.contains("gen/b.proto:1:1: broken")
            ),
            "{parser}"
        );
    }
}

#[test]
fn buf_breaking_skips_what_the_base_holds_outside_the_batch() {
    let staged = staged();
    let files = texts(&[("api/a.proto", "syntax = \"proto3\";\n")]);
    let around = texts(&[("gen/b.proto", "syntax = \"proto2\";\n")]);
    let around = context(&around);
    let record = |kind: &str, rel: Option<&str>| {
        let path = rel.map(|name| staged.scratch.resolve(Path::new(name)).unwrap());
        let mut record = serde_json::json!({
            "message": "changed",
            "start_column": 1,
            "start_line": 1,
            "type": kind,
        });
        if let Some(path) = path {
            record["path"] = path.to_str().unwrap().into();
        }
        format!("{record}\n")
    };
    let report = [
        record("FILE_NO_DELETE", None),
        record("FIELD_SAME_TYPE", Some("gen/b.proto")),
        record("FIELD_SAME_NAME", Some("api/a.proto")),
    ]
    .concat();
    let run = Run {
        batch: batch(&["api/a.proto"]),
        code: Some(100),
        stdout: staged.recorded(report.as_bytes()),
        ..Run::default()
    };
    let stage = ParseStage {
        parsers: vec!["buf_breaking".to_owned()],
        tool: "buf".to_owned(),
        ..ParseStage::default()
    };
    let found = diagnose(
        &stage,
        &[run],
        &files,
        &around,
        &staged.scratch,
        &staged.execroot,
    )
    .unwrap();
    let rules: Vec<(&str, &str)> = found
        .iter()
        .map(|each| (each.path.as_str(), each.rule_id.as_str()))
        .collect();
    assert_eq!(rules, [("api/a.proto", "FIELD_SAME_NAME")]);
}

#[test]
fn redocly_preflight_findings_replace_a_report_the_tool_could_not_write() {
    let staged = staged();
    let root = "openapi: 3.1.0\ncomponents:\n  schemas:\n    A:\n      $ref: b.yaml\n";
    let files = texts(&[("a.yaml", root)]);
    let stage = ParseStage {
        parsers: vec!["redocly".to_owned()],
        tool: "redocly".to_owned(),
        ..ParseStage::default()
    };
    let diagnosed = |around: &BTreeMap<String, String>| {
        let run = Run {
            batch: batch(&["a.yaml"]),
            code: Some(1),
            stderr: b"boom\n".to_vec(),
            ..Run::default()
        };
        diagnose(
            &stage,
            &[run],
            &files,
            &context(around),
            &staged.scratch,
            &staged.execroot,
        )
        .map(|found| {
            found
                .into_iter()
                .map(|each| (each.path, each.message))
                .collect::<Vec<_>>()
        })
        .map_err(|failed| failed.failure)
    };
    assert_eq!(
        diagnosed(&BTreeMap::new()),
        Ok(vec![(
            "a.yaml".to_owned(),
            "$ref b.yaml names b.yaml, which is not a staged api_spec source, ref or dep"
                .to_owned()
        )])
    );
    assert_eq!(
        diagnosed(&texts(&[("b.yaml", "type: object\n")])),
        Err(Failure::Execution {
            detail: "a.yaml: exit 1: boom".to_owned(),
            tool_id: "redocly".to_owned(),
        })
    );
}

#[test]
fn ty_places_a_cell_script_finding_in_the_notebook_text() {
    let staged = staged();
    let notebook = r#"{"cells": [{"cell_type": "markdown", "metadata": {}, "source": ["x"]}, {"cell_type": "code", "execution_count": null, "metadata": {}, "outputs": [], "source": ["import absent\n"]}], "metadata": {"language_info": {"name": "python"}}, "nbformat": 4, "nbformat_minor": 5}"#;
    let files = texts(&[("n.ipynb", notebook), ("x.py", "import gone\n")]);
    let run = Run {
        batch: batch(&["n.ipynb", "x.py"]),
        code: Some(1),
        stdout: b"n.ipynb.py:2:8: error[unresolved-import] no absent\nx.py:1:8: error[unresolved-import] no gone\nFound 2 diagnostics\n".to_vec(),
        ..Run::default()
    };
    let in_cell = notebook.find("absent").unwrap();
    assert_eq!(
        staged.diagnosed(&["ty"], &[run], &files),
        Ok(vec![
            (
                "n.ipynb".to_owned(),
                Some(u64::try_from(in_cell).unwrap()),
                "cell 2, line 1: no absent".to_owned()
            ),
            ("x.py".to_owned(), Some(7), "no gone".to_owned()),
        ])
    );
}

#[test]
fn helm_places_rendered_findings_on_templates_and_subcharts_on_chart_yaml() {
    let staged = staged();
    let files = texts(&[
        ("c/Chart.yaml", "name: demo\n"),
        ("c/templates/a.yaml", "kind: Pod\n"),
    ]);
    let stage = ParseStage {
        parsers: vec!["helm".to_owned(); 3],
        subject: Some("c".to_owned()),
        tool: "helm".to_owned(),
        ..ParseStage::default()
    };
    let document = staged
        .scratch
        .resolve(Path::new("dx-kubeconform/docs/0.yaml"))
        .unwrap();
    let report = serde_json::json!({"resources": [{
        "filename": document.to_str().unwrap(),
        "kind": "Pod",
        "name": "a",
        "version": "v1",
        "status": "statusInvalid",
        "msg": "",
        "validationErrors": [{"path": "/spec", "msg": "missing"}],
    }]});
    let pod = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: a\n";
    let run = |step: u64, code: i32, stdout: Vec<u8>| Run {
        code: Some(code),
        step,
        stdout,
        ..Run::default()
    };
    let validated = || run(2, 1, staged.recorded(report.to_string().as_bytes()));
    let mut runs = vec![
        run(0, 0, b"1 chart(s) linted, 0 chart(s) failed\n".to_vec()),
        run(
            1,
            0,
            format!(
                "---\n# Source: demo/templates/a.yaml\n{pod}---\n# Source: demo/charts/sub/templates/b.yaml\n{pod}"
            )
            .into_bytes(),
        ),
        validated(),
    ];
    assert_eq!(
        staged
            .diagnosed_in(&stage, &runs, &files)
            .map_err(|failed| failed.failure),
        Err(Failure::Execution {
            detail: "the chart renders 2 document batches, but kubeconform checked 1".to_owned(),
            tool_id: "helm".to_owned(),
        })
    );
    runs.push(validated());
    assert_eq!(
        staged.diagnosed_in(&stage, &runs, &files),
        Ok(vec![
            (
                "c/templates/a.yaml".to_owned(),
                None,
                "/spec: missing".to_owned()
            ),
            (
                "c/Chart.yaml".to_owned(),
                None,
                "rendered charts/sub/templates/b.yaml: /spec: missing".to_owned()
            ),
        ])
    );
}

#[test]
fn helm_reports_a_broken_values_file_with_and_without_a_template_run() {
    let staged = staged();
    let files = texts(&[
        ("c/Chart.yaml", "name: demo\ntype: library\n"),
        ("c/values.yaml", "a: b: c\n"),
    ]);
    let values = staged.scratch.resolve(Path::new("c/values.yaml")).unwrap();
    let run = |step: u64| Run {
        code: Some(1),
        step,
        stderr: format!("Error: failed to parse {}: bad mapping\n", values.display()).into_bytes(),
        ..Run::default()
    };
    let diagnosed = |steps: usize, runs: &[Run]| {
        let stage = ParseStage {
            parsers: vec!["helm".to_owned(); steps],
            subject: Some("c".to_owned()),
            tool: "helm".to_owned(),
            ..ParseStage::default()
        };
        staged.diagnosed_in(&stage, runs, &files)
    };
    let found = Ok(vec![(
        "c/values.yaml".to_owned(),
        None,
        "bad mapping".to_owned(),
    )]);
    assert_eq!(diagnosed(1, &[run(0)]), found);
    assert_eq!(diagnosed(3, &[run(0), run(1)]), found);
    let _unfinished = diagnosed(3, &[run(0)]).unwrap_err();
}

#[test]
fn a_cue_module_error_shows_once_and_a_cycle_on_its_package() {
    let staged = staged();
    let module = "m/cue.mod/module.cue".to_owned();
    let stage = ParseStage {
        tool: "cue".to_owned(),
        parsers: vec!["cue_vet".to_owned(); 2],
        ..ParseStage::default()
    };
    let sources = [("m/a.cue", "package a\n"), ("m/lib/g.cue", "package lib\n")];
    let shown = |stderr: &str, files: &BTreeMap<String, String>| -> Vec<String> {
        let run = |step: u64, rel: &str| Run {
            batch: batch(&[rel]),
            code: Some(1),
            step,
            stderr: stderr.as_bytes().to_vec(),
            ..Run::default()
        };
        diagnose(
            &stage,
            &[run(0, "m/a.cue"), run(1, "m/lib/g.cue")],
            files,
            &BTreeMap::from([(module.as_str(), [].as_slice())]),
            &staged.scratch,
            &staged.execroot,
        )
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.path)
        .collect()
    };
    let undeclared = "no language version declared in module.cue; run 'cue mod fix'\n";
    let borrowed = texts(&sources);
    let mut owned = borrowed.clone();
    let _none = owned.insert(module.clone(), "module: \"x.com/m\"\n".to_owned());
    assert_eq!(shown(undeclared, &owned), [module.as_str()]);
    assert_eq!(shown(undeclared, &borrowed), ["m/a.cue"]);
    assert_eq!(
        shown("#T.l: structural cycle\n", &borrowed),
        ["m/a.cue", "m/lib/g.cue"]
    );
}

#[test]
fn capnp_findings_by_workspace_rel_land_on_the_file_each_run_checked() {
    let staged = staged();
    let files = texts(&[
        (
            "pkg/a.capnp",
            "@0xdbb9ad1f14bf0b36;\nstruct A { b @0 :Nope; }\n",
        ),
        ("pkg/b.capnp", "@0xdbb9ad1f14bf0b37;\n"),
    ]);
    let runs = [
        Run {
            batch: batch(&["pkg/a.capnp"]),
            code: Some(1),
            stderr: b"pkg/a.capnp:2:18-22: error: Not defined: Nope\n".to_vec(),
            ..Run::default()
        },
        Run {
            batch: batch(&["pkg/b.capnp"]),
            code: Some(0),
            ..Run::default()
        },
    ];
    assert_eq!(
        staged.diagnosed(&["capnp"], &runs, &files),
        Ok(vec![(
            "pkg/a.capnp".to_owned(),
            Some(38),
            "Not defined: Nope".to_owned()
        )])
    );
}

#[test]
fn a_schema_tool_exiting_past_its_finding_codes_is_an_execution_failure() {
    let staged = staged();
    let files = texts(&[("a.capnp", "@0xdbb9ad1f14bf0b36;\n")]);
    let run = Run {
        batch: batch(&["a.capnp"]),
        code: Some(2),
        stderr: b"capnp: out of memory\n".to_vec(),
        ..Run::default()
    };
    assert_eq!(
        staged.diagnosed(&["capnp"], &[run], &files),
        Err(Failed {
            failure: Failure::Execution {
                detail: "exit 2: capnp: out of memory".to_owned(),
                tool_id: "capnp".to_owned(),
            },
            stderr: b"capnp: out of memory\n".to_vec(),
        })
    );
}

#[test]
fn findings_by_scratch_relative_name_land_on_the_staged_file() {
    let root = Path::new("/s/scratch");
    let cases = [
        (
            "credo",
            r#"{"issues":[{"category":"readability","check":"Credo.Check.Readability.ModuleDoc","column":11,"filename":"lib/b.ex","line_no":1,"message":"Modules should have a @moduledoc tag.","priority":1,"trigger":"B"}]}"#,
            "dx-credo: {\"invalid\":[]}\n",
            1,
            "credo/Readability.ModuleDoc",
        ),
        (
            "regal",
            r#"{"violations":[{"title":"use-assignment-operator","description":"Prefer := for assignment","category":"style","level":"error","location":{"file":"lib/b.ex","row":4,"col":2}}],"summary":{"files_scanned":2,"files_failed":1,"rules_skipped":0,"num_violations":1}}"#,
            "",
            3,
            "style/use-assignment-operator",
        ),
        (
            "tflint",
            r#"{"issues":[{"rule":{"name":"terraform_typed_variables","severity":"warning","link":"x"},"message":"`z` variable has no type","range":{"filename":"lib/b.ex","start":{"line":3,"column":1},"end":{"line":3,"column":13}},"callers":[],"fixable":false,"fixed":false}],"errors":[]}"#,
            "",
            2,
            "terraform_typed_variables",
        ),
    ];
    let names = ["/s/scratch/lib/a.ex", "/s/scratch/lib/b.ex"];
    for (tool_id, stdout, stderr, code, rule) in cases {
        let found = parse_output(
            tool_id,
            tool_id,
            &Output {
                code: Some(code),
                stderr: stderr.as_bytes().to_vec(),
                stdout: stdout.as_bytes().to_vec(),
            },
            &Batch {
                argv: &[],
                around: &[],
                config: None,
                cwd: root,
                docs: &[],
                names: &names,
                recheck: false,
                rels: &["lib/a.ex", "lib/b.ex"],
                staged: &names,
                subject: None,
                texts: &[],
            },
        )
        .unwrap();
        let placed: Vec<(&str, &str)> = found
            .iter()
            .map(|each| (each.file.as_str(), each.finding.rule_id.as_str()))
            .collect();
        assert_eq!(placed, [("/s/scratch/lib/b.ex", rule)], "{tool_id}");
    }
}

#[test]
fn findings_by_workspace_name_land_on_the_staged_file() {
    let names = ["/s/scratch/src/a.erl"];
    let cases = [
        (
            "dialyzer",
            2i32,
            "src/a.erl:3:1: Function f/0 has no local return\n",
            "Function f/0 has no local return",
        ),
        (
            "weeder",
            228i32,
            "pkg-0.1-inplace: src/a.erl:3:1: f\n",
            "f is unused",
        ),
    ];
    for (tool_id, code, stdout, message) in cases {
        let found = parse_output(
            tool_id,
            tool_id,
            &Output {
                code: Some(code),
                stderr: Vec::new(),
                stdout: stdout.as_bytes().to_vec(),
            },
            &Batch {
                argv: &[],
                around: &[],
                config: None,
                cwd: Path::new("/s/scratch"),
                docs: &[],
                names: &names,
                recheck: false,
                rels: &["src/a.erl"],
                staged: &names,
                subject: None,
                texts: &[],
            },
        )
        .unwrap();
        let placed: Vec<(&str, &str)> = found
            .iter()
            .map(|each| (each.file.as_str(), each.finding.message.as_str()))
            .collect();
        assert_eq!(placed, [("/s/scratch/src/a.erl", message)], "{tool_id}");
    }
}

#[test]
fn dialyzer_passes_when_every_warning_is_in_a_dependency() {
    let found = parse_output(
        "dialyzer",
        "dialyzer",
        &Output {
            code: Some(2i32),
            stderr: Vec::new(),
            stdout: b"deps/x/lib/x.ex:3:1: Function f/0 has no local return\n".to_vec(),
        },
        &Batch {
            argv: &[],
            around: &[],
            config: None,
            cwd: Path::new("/s/scratch"),
            docs: &[],
            names: &["/s/scratch/lib/a.ex"],
            recheck: false,
            rels: &["lib/a.ex"],
            staged: &["/s/scratch/lib/a.ex"],
            subject: None,
            texts: &[],
        },
    )
    .unwrap();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn sqlfluff_refuses_a_file_whose_inline_config_loads_code() {
    let staged = staged();
    let diagnosed = |sql: &str| {
        let run = Run {
            batch: batch(&["a.sql"]),
            code: Some(0),
            stdout: staged.recorded(
                serde_json::json!([{
                    "filepath": staged.scratch.resolve(Path::new("a.sql")).unwrap(),
                    "violations": [],
                }])
                .to_string()
                .as_bytes(),
            ),
            ..Run::default()
        };
        paths(staged.diagnosed(&["sqlfluff"], &[run], &texts(&[("a.sql", sql)])))
    };
    assert_eq!(diagnosed("SELECT 1\n"), Ok(Vec::new()));
    let refused = diagnosed("-- sqlfluff:templater:jinja:library_path:lib\nSELECT 1\n");
    assert!(
        matches!(&refused, Err(Failed { failure: Failure::Execution { detail, .. }, .. }) if detail.contains("library_path") && detail.contains("a.sql")),
        "{refused:?}"
    );
}

#[test]
fn a_report_file_places_its_findings_and_its_absence_fails_the_run() {
    let staged = staged();
    let files = texts(&[("src/a.txt", "a\nb\n"), ("src/b.txt", "a\nb\n")]);
    let checked = staged.scratch.resolve(Path::new("src/b.txt")).unwrap();
    let file = checked.to_str().unwrap();
    let uri = format!(
        "file:///{}",
        file.replace('\\', "/").trim_start_matches('/')
    );
    let start = serde_json::json!({"line": 1, "character": 0, "column": 1});
    let cases = [
        (
            "jet",
            JET_REPORT_REL,
            serde_json::json!({"v": 1, "kind": "UndefVarError", "message": "found", "frames": [{"file": file, "line": 2}]}),
        ),
        (
            "julialint",
            JULIALINT_REPORT_REL,
            serde_json::json!({"v": 1, "file": file, "line": 2, "col": 1, "severity": "error", "rule": "lint", "message": "found"}),
        ),
        (
            "luals",
            LUALS_REPORT_REL,
            serde_json::json!({uri: [{"code": "x", "message": "found", "range": {"start": start}, "severity": 1}]}),
        ),
        (
            "zanuda",
            ZANUDA_REPORT_REL,
            serde_json::json!({"message": "found", "location": {"path": file, "range": {"start": start}}, "code": {"value": "if_bool"}}),
        ),
    ];
    for (tool_id, rel, report) in cases {
        let target = staged.scratch.resolve(Path::new(rel)).unwrap();
        let wrote = Run {
            batch: batch(&["src/a.txt", "src/b.txt"]),
            code: Some(0),
            files: BTreeMap::from([(
                String::from_utf8(staged.recorded(target.to_str().unwrap().as_bytes())).unwrap(),
                staged.recorded(report.to_string().as_bytes()),
            )]),
            ..Run::default()
        };
        assert_eq!(
            paths(staged.diagnosed(&[tool_id], slice::from_ref(&wrote), &files)),
            Ok(vec!["src/b.txt".to_owned()]),
            "{tool_id}"
        );
        fs::remove_file(target).unwrap();
        let silent = Run {
            code: Some(2),
            files: BTreeMap::new(),
            stderr: b"panicked\n".to_vec(),
            ..wrote
        };
        let missing = staged.diagnosed(&[tool_id], &[silent], &files);
        assert!(
            matches!(
                &missing,
                Err(Failed { failure: Failure::Execution { detail, .. }, .. })
                    if detail.starts_with("no report (exit Some(2)): ") && detail.ends_with(": panicked")
            ),
            "{tool_id}: {missing:?}"
        );
    }
}

#[test]
fn a_cue_error_past_the_end_of_the_text_lands_on_its_end() {
    let staged = staged();
    let text = "a: {\n b: 1\n";
    let files = texts(&[("a.cue", text)]);
    let run = Run {
        batch: batch(&["a.cue"]),
        code: Some(1),
        stderr: b"expected '}', found 'EOF':\n    ./a.cue:9:4\n".to_vec(),
        ..Run::default()
    };
    for parser in ["cue", "cue_vet"] {
        let stage = ParseStage {
            tool: "cue".to_owned(),
            parsers: vec![parser.to_owned()],
            ..ParseStage::default()
        };
        assert_eq!(
            staged.diagnosed_in(&stage, slice::from_ref(&run), &files),
            Ok(vec![(
                "a.cue".to_owned(),
                Some(10),
                "expected '}', found 'EOF'".to_owned()
            )]),
            "{parser}"
        );
    }
}

#[test]
fn an_actionlint_column_past_the_line_lands_on_the_end_of_that_line() {
    let staged = staged();
    let head = "on: push\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |";
    let inside = "\n          echo hello\n          echo \"a\" ${{ foo.bar }}\n";
    let run = |line: u64, column: u64| {
        let report = serde_json::json!([{
            "column": column,
            "filepath": "ci.yml",
            "kind": "expression",
            "line": line,
            "message": "undefined variable",
        }]);
        Run {
            batch: batch(&["ci.yml"]),
            code: Some(1),
            stdout: report.to_string().into_bytes(),
            ..Run::default()
        }
    };
    let stage = ParseStage {
        tool: "actionlint".to_owned(),
        parsers: vec!["actionlint".to_owned()],
        ..ParseStage::default()
    };
    for text in [
        format!("{head}{inside}"),
        format!("{head}{inside}").replace('\n', "\r\n"),
    ] {
        let files = texts(&[("ci.yml", &text)]);
        let end = text.find('|').expect("block marker") as u64 + 1;
        let expression = text.find("foo.bar").expect("expression") as u64;
        for (line, column, want) in [(6, 38, end), (8, 24, expression)] {
            assert_eq!(
                staged.diagnosed_in(&stage, slice::from_ref(&run(line, column)), &files),
                Ok(vec![(
                    "ci.yml".to_owned(),
                    Some(want),
                    "undefined variable".to_owned()
                )]),
                "line {line}"
            );
        }
        let _unplaced = staged
            .diagnosed_in(&stage, slice::from_ref(&run(60, 1)), &files)
            .unwrap_err();
    }
}

#[test]
fn a_cue_column_counts_the_bytes_of_the_line() {
    let staged = staged();
    let files = texts(&[("a.cue", "x: \"ééééé\" )\ny: 1\nz: 2\n")]);
    let run = Run {
        batch: batch(&["a.cue"]),
        code: Some(1),
        stderr: b"expected operand, found ')':\n    ./a.cue:1:17\n".to_vec(),
        ..Run::default()
    };
    for parser in ["cue", "cue_vet"] {
        let stage = ParseStage {
            tool: "cue".to_owned(),
            parsers: vec![parser.to_owned()],
            ..ParseStage::default()
        };
        assert_eq!(
            staged.diagnosed_in(&stage, slice::from_ref(&run), &files),
            Ok(vec![(
                "a.cue".to_owned(),
                Some(16),
                "expected operand, found ')'".to_owned()
            )]),
            "{parser}"
        );
    }
}

#[test]
fn only_a_failure_in_dependencies_alone_fails_the_stage() {
    let staged = staged();
    let files = texts(&[("m/a.cue", "a: 1\n"), ("m/b.cue", "b: 1\n")]);
    let module = "m/cue.mod/module.cue".to_owned();
    let dependency = "m/lib/g.cue".to_owned();
    let stage = ParseStage {
        tool: "cue".to_owned(),
        parsers: vec!["cue_vet".to_owned(), "cue_vet".to_owned()],
        ..ParseStage::default()
    };
    let run = |step: u64, rel: &str, stderr: &str| Run {
        batch: batch(&[rel]),
        code: Some(1),
        step,
        stderr: stderr.as_bytes().to_vec(),
        ..Run::default()
    };
    let broken = "import failed:\n    ./lib/g.cue:2:5\n";
    let conflict = "conflict:\n    ./b.cue:1:1\n";
    let diagnosed = |runs: &[Run]| {
        diagnose(
            &stage,
            runs,
            &files,
            &BTreeMap::from([
                (module.as_str(), [].as_slice()),
                (dependency.as_str(), [].as_slice()),
            ]),
            &staged.scratch,
            &staged.execroot,
        )
    };
    let owned: Vec<String> = diagnosed(&[run(0, "m/a.cue", broken), run(1, "m/b.cue", conflict)])
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.path)
        .collect();
    assert_eq!(owned, ["m/b.cue"]);
    for (place, shown) in [("2:5", "m/lib/g.cue:2:5"), ("0:0", "m/lib/g.cue")] {
        let failed = format!("import failed:\n    ./lib/g.cue:{place}\n");
        let runs = [run(0, "m/a.cue", &failed), run(1, "m/b.cue", &failed)];
        assert_eq!(
            diagnosed(&runs).unwrap_err().failure,
            Failure::Execution {
                detail: format!(
                    "cue failed in dependencies before the owned files were checked: {shown}: import failed"
                ),
                tool_id: "cue".to_owned(),
            }
        );
    }
}

#[test]
fn a_delegated_stage_without_what_its_tool_needs_is_refused() {
    let staged = staged();
    let files = texts(&[("a", "text\n")]);
    let report = staged.scratch.root().join("up.log");
    fs::write(&report, "").unwrap();
    let report = report.to_str().unwrap().to_owned();
    for (tool, capability, reports, status, want) in [
        (
            "clang_tidy",
            "lint",
            Vec::new(),
            Vec::new(),
            "requires upstream diagnostics",
        ),
        (
            "staticcheck",
            "lint",
            Vec::new(),
            Vec::new(),
            "requires upstream diagnostics",
        ),
        (
            "djlint",
            "format",
            vec![report.clone()],
            Vec::new(),
            "no delegated mode for format",
        ),
        (
            "rubocop",
            "format",
            vec![report.clone()],
            Vec::new(),
            "no delegated mode for format",
        ),
        (
            "rubocop",
            "lint",
            vec![report.clone()],
            Vec::new(),
            "no delegated mode for lint",
        ),
        (
            "deadnix",
            "lint",
            vec![report.clone()],
            Vec::new(),
            "no delegated mode for lint",
        ),
        (
            "taplo",
            "lint",
            vec![report.clone()],
            Vec::new(),
            "no delegated mode for lint",
        ),
        (
            "rustc",
            "typecheck",
            vec![format!("{report}.absent")],
            Vec::new(),
            "upstream diagnostics: ",
        ),
        (
            "fsc",
            "typecheck",
            vec![report.clone()],
            Vec::new(),
            "needs the fsc exit status for up",
        ),
        (
            "fsc",
            "typecheck",
            vec![report.clone()],
            vec![("dx-fsc/up/exit".to_owned(), format!("{report}.absent"))],
            "read dx-fsc/up/exit: ",
        ),
    ] {
        let planned = UpstreamReports {
            files: status,
            reports,
        };
        let refused = delegated::diagnose(
            tool,
            capability,
            &planned,
            &files,
            &staged.scratch,
            &ClippyFixes::default(),
        );
        let &Err(Failure::Execution {
            ref detail,
            ref tool_id,
        }) = &refused
        else {
            panic!("{tool} {capability}: {refused:?}");
        };
        assert_eq!(tool_id, tool);
        assert!(detail.contains(want), "{tool} {capability}: {detail}");
    }
}

#[test]
fn a_header_finding_that_two_sources_report_is_one_finding() {
    const PLAIN: &str =
        "a.h:2:1: warning: avoid 'pragma once' directive [portability-avoid-pragma-once]\n";
    const ESCALATED: &str = "a.h:2:1: error: avoid 'pragma once' directive [portability-avoid-pragma-once,-warnings-as-errors]\n";
    for (first, second, severity) in [
        (PLAIN, PLAIN, ToolSeverity::Warning),
        (PLAIN, ESCALATED, ToolSeverity::Error),
        (ESCALATED, PLAIN, ToolSeverity::Error),
    ] {
        let staged = staged();
        let reports = [("first", first), ("second", second)]
            .iter()
            .map(|&(name, line)| {
                let report = staged.scratch.root().join(format!("{name}.log"));
                fs::write(&report, line).unwrap();
                report.to_str().unwrap().to_owned()
            })
            .collect();
        let found = delegated::diagnose(
            "clang_tidy",
            "lint",
            &UpstreamReports {
                files: Vec::new(),
                reports,
            },
            &texts(&[("a.h", "abcdefghij\nabcdefghij\n")]),
            &staged.scratch,
            &ClippyFixes::default(),
        )
        .unwrap();
        let rules: Vec<(&str, i32)> = found
            .iter()
            .map(|diagnostic| (diagnostic.rule_id.as_str(), diagnostic.severity))
            .collect();
        assert_eq!(
            rules,
            [("portability-avoid-pragma-once", severity.proto())],
            "{first}{second}"
        );
    }
}

#[test]
fn a_delegated_stage_reports_its_findings_and_its_build_dependencies() {
    let staged = staged();
    let report = staged.scratch.root().join("rustc.json");
    fs::write(
        &report,
        concat!(
            r#"{"$message_type":"dx_crate_deps","package":"p","target":"lib","crate":"lib","deps":{"serde":"@@crates//:serde"}}"#,
            "\n",
            r#"{"$message_type":"diagnostic","message":"external crate `serde` unused in `lib`: remove the dependency or add `use serde as _;`","code":{"code":"unused_crate_dependencies"},"level":"warning","spans":[],"children":[]}"#,
            "\n",
            r#"{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308"},"level":"error","spans":[{"file_name":"a.rs","byte_start":11,"byte_end":13,"is_primary":true,"line_start":2,"line_end":2,"column_start":1,"column_end":3,"suggested_replacement":null,"suggestion_applicability":null}],"children":[],"rendered":"error"}"#,
        ),
    )
    .unwrap();
    let planned = UpstreamReports {
        files: Vec::new(),
        reports: vec![report.to_str().unwrap().to_owned()],
    };
    let files = texts(&[("a.rs", "abcdefghij\nabcdefghij\n")]);
    let found = delegated::diagnose(
        "rustc",
        "typecheck",
        &planned,
        &files,
        &staged.scratch,
        &ClippyFixes::default(),
    )
    .unwrap();
    let seen: Vec<(&str, &str, Option<u64>)> = found
        .iter()
        .map(|each| (&*each.path, &*each.rule_id, each.start_byte))
        .collect();
    assert_eq!(
        seen,
        [
            ("a.rs", "E0308", Some(11u64)),
            ("", "unused_crate_dependencies", None),
        ]
    );
}

#[test]
fn a_report_without_findings_passes_only_with_a_zero_exit() {
    let staged = staged();
    let files = texts(&[("a.sh", "true\n")]);
    let run = |code: i32| Run {
        batch: batch(&["a.sh"]),
        code: Some(code),
        ..Run::default()
    };
    let diagnosed = |code: i32| {
        staged.diagnosed_in(
            &ParseStage {
                parsers: vec!["shellcheck".to_owned()],
                tool: "shellcheck".to_owned(),
                ..ParseStage::default()
            },
            &[run(code)],
            &files,
        )
    };
    assert_eq!(paths(diagnosed(0)), Ok(Vec::new()));
    assert!(matches!(
        diagnosed(1),
        Err(Failed {
            failure: Failure::Execution { .. } | Failure::Output { .. },
            ..
        })
    ));
}

#[test]
fn a_tool_whose_findings_all_belong_elsewhere_passes_its_non_zero_exit() {
    let staged = staged();
    let files = texts(&[
        ("a.swift", "let a = 1\n"),
        ("a.rb", "A\n"),
        ("a.dart", "a\n"),
    ]);
    let scratch_file = |rel: &str| {
        staged
            .scratch
            .resolve(Path::new(rel))
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let formatter_only = format!(
        "{}:1:1: error: [Indentation] unindent by 2 spaces\n",
        scratch_file("a.swift")
    );
    let dependency_only =
        "/elsewhere/dep.rb:3: dependency https://srb.help/7003\nErrors: 1\n".to_owned();
    let type_error_only = serde_json::json!({"version": 1, "diagnostics": [{
        "code": "invalid_assignment",
        "severity": "ERROR",
        "type": "COMPILE_TIME_ERROR",
        "location": {"file": scratch_file("a.dart"), "range": {
            "start": {"offset": 0, "line": 1, "column": 1},
            "end": {"offset": 1, "line": 1, "column": 2},
        }},
        "problemMessage": "A value can't be assigned.",
    }]})
    .to_string();
    for (parser, rel, code, stdout, stderr) in [
        ("swift_lint", "a.swift", 1, "", formatter_only.as_str()),
        ("sorbet", "a.rb", 100, "", dependency_only.as_str()),
        ("dart_lint", "a.dart", 3, type_error_only.as_str(), ""),
    ] {
        let run = Run {
            batch: batch(&[rel]),
            code: Some(code),
            stdout: staged.recorded(stdout.as_bytes()),
            stderr: staged.recorded(stderr.as_bytes()),
            ..Run::default()
        };
        assert_eq!(
            paths(staged.diagnosed(&[parser], &[run], &files)),
            Ok(Vec::new()),
            "{parser}"
        );
    }
}

#[test]
fn a_formatter_that_could_not_parse_one_file_fails_beside_an_unformatted_one() {
    for tool in ["google_java_format", "ktfmt"] {
        let out = Output {
            code: Some(1i32),
            stderr: b"a:2:11: error: expecting ')'\n".to_vec(),
            stdout: b"b\n".to_vec(),
        };
        assert_eq!(
            parse_output(tool, tool, &out, &unchecked()),
            Err(Failure::Execution {
                detail: "exit 1: a:2:11: error: expecting ')'".to_owned(),
                tool_id: tool.to_owned(),
            })
        );
    }
}

#[test]
fn ansible_lint_keeps_only_load_failures_from_dependency_files() {
    let result = |rule: &str, path: &str| {
        format!(
            r#"{{"ruleId":"{rule}","level":"error","message":{{"text":"msg"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"file:///s/{path}"}},"region":{{"startLine":1}}}}}}]}}"#
        )
    };
    let report = |results: &[String]| {
        Output {
        code: Some(2i32),
        stderr: Vec::new(),
        stdout: format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"ansible-lint"}}}},"results":[{}]}}]}}"#,
            results.join(",")
        )
        .into_bytes(),
    }
    };
    let batch = Batch {
        around: &[("/s/roles/web/tasks/main.yml", "roles/web/tasks/main.yml")],
        names: &["/s/site.yml"],
        rels: &["site.yml"],
        staged: &["/s/site.yml"],
        ..unchecked()
    };
    let style = result("name[casing]", "roles/web/tasks/main.yml");
    assert_eq!(
        parse_output(
            "ansible_lint",
            "ansible_lint",
            &report(slice::from_ref(&style)),
            &batch
        ),
        Ok(Vec::new())
    );
    let found = parse_output(
        "ansible_lint",
        "ansible_lint",
        &report(&[
            style,
            result("syntax-check[specific]", "roles/web/tasks/main.yml"),
            result("name[casing]", "site.yml"),
        ]),
        &batch,
    )
    .unwrap();
    let files: Vec<&str> = found.iter().map(|each| each.file.as_str()).collect();
    assert_eq!(files, ["/s/roles/web/tasks/main.yml", "/s/site.yml"]);
}
