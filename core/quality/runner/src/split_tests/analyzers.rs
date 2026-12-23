use super::core_tools::{checked, diagnosed, mapped, refused, staged};
use super::fixtures::{
    Request, Tool, edited, joined, parsed, plan_fixture, scratch_path, stable, stage_tool_files,
    tool_request,
};
use quality_exec::schema::{EXECROOT, Run, SCRATCH, SCRATCH_JSON};
use quality_result::proto::Diagnostic;
use serde_json::{Value, json};

const ASCIIDOCTOR: Tool = Tool {
    class: "asciidoc",
    file: "doc/a.adoc",
    id: "asciidoctor",
};
const DART: Tool = Tool {
    class: "dart",
    file: "a.dart",
    id: "dart",
};
const MIX_FORMAT: Tool = Tool {
    class: "elixir",
    file: "lib/a.ex",
    id: "mix_format",
};
const OPA: Tool = Tool {
    class: "rego",
    file: "app/app.rego",
    id: "opa",
};
const PERLCRITIC: Tool = Tool {
    class: "perl",
    file: "a.pl",
    id: "perlcritic",
};
const PERLTIDY: Tool = Tool {
    class: "perl",
    file: "a.pm",
    id: "perltidy",
};
const REGAL: Tool = Tool {
    class: "rego",
    file: "p/a.rego",
    id: "regal",
};
const TINYMIST: Tool = Tool {
    class: "typst",
    file: "a.typ",
    id: "tinymist",
};

const XML_CHECK: Tool = Tool {
    class: "xml",
    file: "a.xml",
    id: "xml_check",
};

const DART_OPTIONS: &str = "analysis_options.yaml";
const DART_REPORT: &str = ".dx-dart-report.json";

pub(super) fn bound(tool: &Tool, capability: &str, text: &str, config: (&str, &str)) -> Request {
    let made = tool_request(tool, capability, text);
    stage_tool_files(&made.1, &made.2, tool.id, &[config]);
    edited(&made.2, |doc| {
        doc["tools"][tool.id]["config"] = json!(config.0);
    });
    made
}

pub(super) fn seen(found: &[Diagnostic]) -> Vec<(&str, &str)> {
    found
        .iter()
        .map(|item| (item.path.as_str(), item.rule_id.as_str()))
        .collect()
}

pub(super) fn found(
    made: Request,
    code: i32,
    stdout: &str,
    stderr: &str,
) -> Result<Vec<Diagnostic>, String> {
    diagnosed(made, code, stdout, stderr).map(|result| result.initial_diagnostics)
}

pub(super) fn json_file(rel: &str) -> String {
    scratch_path(SCRATCH_JSON, rel)
}

fn dart_finding(rel: &str, code: &str, severity: &str, kind: &str) -> Value {
    json!({
        "code": code,
        "severity": severity,
        "type": kind,
        "location": {
            "file": json_file(rel),
            "range": {
                "start": {"offset": 0i32, "line": 1i32, "column": 1i32},
                "end": {"offset": 1i32, "line": 1i32, "column": 2i32},
            },
        },
        "problemMessage": "msg.",
    })
}

fn dart_report(findings: &[Value]) -> String {
    json!({"version": 1i32, "diagnostics": findings}).to_string()
}

fn dart_reports() -> [(i32, String); 4] {
    let unused = || dart_finding(DART.file, "unused_import", "WARNING", "HINT");
    [
        (0i32, dart_report(&[])),
        (
            3i32,
            dart_report(&[
                unused(),
                dart_finding(
                    DART.file,
                    "invalid_assignment",
                    "ERROR",
                    "COMPILE_TIME_ERROR",
                ),
            ]),
        ),
        (
            3i32,
            dart_report(&[dart_finding(
                DART_OPTIONS,
                "undefined_lint",
                "ERROR",
                "COMPILE_TIME_ERROR",
            )]),
        ),
        (0i32, dart_report(&[unused()])),
    ]
}

fn dart_with_summaries(capability: &str) -> Request {
    let made = tool_request(&DART, capability, "x\n");
    edited(&made.2, |doc| {
        let entry = &mut doc["tools"][DART.id];
        entry["args"] = json!(["bin/summary_analyzer"]);
        entry["search_paths"] = json!(["sums/sdk.sum", "sums/flutter.sum", "sums/meta.sum"]);
    });
    made
}

fn dart_summary_run(
    capability: &str,
    code: i32,
    report: Option<&str>,
    stderr: &str,
) -> Result<Vec<Diagnostic>, String> {
    let (fixture, planned) = plan_fixture(dart_with_summaries(capability));
    let run = Run {
        files: report
            .map(|text| (joined(DART_REPORT), text.as_bytes().to_vec()))
            .into_iter()
            .collect(),
        ..checked(&planned, code, "", stderr)
    };
    parsed(&fixture, &stable(vec![run])).map(|result| result.initial_diagnostics)
}

#[test]
fn dart_analyzes_against_its_summaries() {
    let (_fixture, planned) = plan_fixture(dart_with_summaries("typecheck"));
    let command = &planned.stages[0].checks[0].command;
    let summary = |rel: &str| scratch_path(EXECROOT, rel);
    let list: String = [
        "--sdk-summary".to_owned(),
        summary("sums/sdk.sum"),
        "--summary".to_owned(),
        summary("sums/flutter.sum"),
        "--summary".to_owned(),
        summary("sums/meta.sum"),
    ]
    .map(|line| format!("{line}\n"))
    .concat();
    assert_eq!(command.make_files, [(joined(".dx-dart-summaries"), list)]);
    assert_eq!(command.argv[0], "bin/summary_analyzer");
    assert_eq!(
        command.argv[1..9],
        [
            "analyze".to_owned(),
            "--project".to_owned(),
            SCRATCH.to_owned(),
            format!("@{}", joined(".dx-dart-summaries")),
            "--json".to_owned(),
            joined(DART_REPORT),
            "--no-plugins".to_owned(),
            "--".to_owned(),
        ]
    );
    assert_eq!(command.argv[9], joined(DART_OPTIONS));
    assert_eq!(command.outputs, [joined(DART_REPORT)]);
}

#[test]
fn dart_reads_the_json_report_its_summary_analyzer_writes() {
    let [clean, both, options, _] = dart_reports();
    let read = |capability: &str, case: &(i32, String)| {
        dart_summary_run(capability, case.0, Some(&case.1), "")
    };
    assert_eq!(read("typecheck", &clean).unwrap(), []);
    assert_eq!(
        seen(&read("lint", &both).unwrap()),
        [("a.dart", "unused_import")]
    );
    assert_eq!(
        seen(&read("typecheck", &both).unwrap()),
        [("a.dart", "invalid_assignment")]
    );
    let unusable = read("lint", &options).unwrap_err();
    assert!(
        unusable.contains("analysis_options.yaml is unusable: undefined_lint"),
        "{unusable}"
    );
    let failed =
        dart_summary_run("typecheck", 4, None, "analyzer refused the project").unwrap_err();
    assert!(failed.contains("exit Some(4)"), "{failed}");
    assert!(failed.contains("analyzer refused the project"), "{failed}");
}

#[test]
fn dart_analyze_splits_lint_from_typecheck_and_never_trusts_a_bad_run() {
    let [clean, both, options, mismatch] = dart_reports();
    let read = |capability: &str, text: &str, case: &(i32, String)| {
        found(tool_request(&DART, capability, text), case.0, &case.1, "")
    };
    let (_fixture, planned) = plan_fixture(tool_request(&DART, "lint", "x\n"));
    assert!(planned.stages[0].fix.is_none());
    assert_eq!(
        planned.stages[0].checks[0].command.argv[2..6],
        [
            "analyze".to_owned(),
            "--format=json".to_owned(),
            format!("--cache={}", joined(".dx-dart-analysis")),
            joined(DART_OPTIONS),
        ]
    );
    assert_eq!(read("lint", "x\n", &clean).unwrap(), []);
    assert_eq!(
        seen(&read("lint", "x\n", &both).unwrap()),
        [("a.dart", "unused_import")]
    );
    assert_eq!(
        seen(&read("typecheck", "x\n", &both).unwrap()),
        [("a.dart", "invalid_assignment")]
    );
    assert_eq!(
        seen(&read("lint", "// ignore_for_file: avoid_print\n", &clean).unwrap()),
        [("a.dart", "guard/ignore_for_file")]
    );
    let unusable = read("lint", "x\n", &options).unwrap_err();
    assert!(unusable.contains("undefined_lint"), "{unusable}");
    let hidden = read("typecheck", "x\n", &mismatch).unwrap_err();
    assert!(hidden.contains("dart"), "{hidden}");
}

#[test]
fn xml_check_reports_parse_errors_and_never_trusts_a_failed_run() {
    let read = |text: &str, readable: bool| {
        let bytes = text.as_bytes().to_vec();
        let (mut stdout, mut stderr) = (String::new(), String::new());
        let code = quality_xml_check::run_cli(
            &[staged(XML_CHECK.file)],
            &|_| {
                if readable {
                    Ok(bytes.clone())
                } else {
                    Err(std::io::Error::other("boom"))
                }
            },
            &mut |line| {
                stdout.push_str(line);
                stdout.push('\n');
            },
            &mut |line| {
                stderr.push_str(line);
                stderr.push('\n');
            },
        );
        found(
            tool_request(&XML_CHECK, "lint", text),
            code,
            &stdout,
            &stderr,
        )
    };
    assert_eq!(read("<a/>\n", true).unwrap(), []);
    assert_eq!(
        seen(&read("<a/><b/>\n", true).unwrap()),
        [(XML_CHECK.file, "syntax")]
    );
    let error = read("<a/>\n", false).unwrap_err();
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn tinymist_reports_findings_and_never_trusts_a_failed_run() {
    let read = |code: i32, stderr: &str| {
        found(
            tool_request(&TINYMIST, "lint", "#broken\n"),
            code,
            "",
            stderr,
        )
    };
    assert_eq!(read(0, "").unwrap(), []);
    let broken = format!(
        "{}:1:1: error: unknown variable: broken\n",
        staged(TINYMIST.file)
    );
    assert_eq!(
        seen(&read(1, &broken).unwrap()),
        [("a.typ", "tinymist/lint")]
    );
    let error = read(2, "error: boom\n").unwrap_err();
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn asciidoctor_reports_warnings_and_never_trusts_a_crash() {
    let read = |code: i32, stderr: &str| {
        found(
            tool_request(&ASCIIDOCTOR, "lint", "broken\n"),
            code,
            "<p>converted</p>",
            stderr,
        )
    };
    assert_eq!(read(0, "").unwrap(), []);
    let warned = read(
        1,
        "asciidoctor: WARNING: a.adoc: line 1: unterminated listing block\n",
    )
    .unwrap();
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].path, "doc/a.adoc");
    assert_eq!(warned[0].message, "unterminated listing block");
    let error = read(1, "Error: boom\n").unwrap_err();
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn perltidy_compares_its_output_and_reports_a_syntax_error() {
    let read = |text: &str, code: i32, stdout: &str, stderr: &str| {
        found(
            tool_request(&PERLTIDY, "format", text),
            code,
            stdout,
            stderr,
        )
    };
    assert_eq!(read("sub f {}\n", 0, "sub f {}\n", "").unwrap(), []);
    let dirty = read("sub f{}\n", 0, "sub f {}\n", "").unwrap();
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].message, "file is not formatted");
    let broken = "sub f { broken\n";
    let stderr = format!("{}:1: final indentation level: 1\n", staged(PERLTIDY.file));
    assert_eq!(
        seen(&read(broken, 2, broken, &stderr).unwrap()),
        [("a.pm", "syntax")]
    );
}

#[test]
fn perltidy_reads_no_profile_and_its_fix_keeps_a_file_it_could_not_parse() {
    let (_fixture, planned) = plan_fixture(tool_request(&PERLTIDY, "format", "sub f{}\n"));
    let stage = &planned.stages[0];
    assert_eq!(stage.check_budget, Some(0));
    assert_eq!(stage.checks[0].command.argv[1], "--noprofile");
    let fix = stage.fix.as_ref().unwrap();
    assert_eq!(fix.command.argv[1..3], ["--noprofile", "-b"]);
    assert_eq!(fix.accept, [0]);
    let refusal = b"a.pm:1: final indentation level: 1\n";
    assert_eq!(fix.results.crash(2, &[refusal], &stage.files), None);
}

#[test]
fn perlcritic_never_trusts_an_exit_that_disagrees_with_its_output() {
    let config = ("cfg/config.perlcriticrc", "severity = 1\n");
    let request = || bound(&PERLCRITIC, "lint", "# no strict\n", config);
    let (_fixture, planned) = plan_fixture(request());
    assert_eq!(
        planned.stages[0].checks[0].command.argv[1..3],
        ["--profile".to_owned(), staged(config.0)]
    );
    let read = |code: i32, stdout: &str| found(request(), code, stdout, "");
    assert_eq!(read(0, "").unwrap(), []);
    let line = format!(
        "dx\t{}\t1\t1\t5\tTestingAndDebugging::RequireUseStrict\tCode before strictures are enabled\n",
        staged(PERLCRITIC.file)
    );
    assert_eq!(
        seen(&read(2, &line).unwrap()),
        [("a.pl", "TestingAndDebugging::RequireUseStrict")]
    );
    for (code, stdout) in [(2i32, ""), (0i32, line.as_str()), (3i32, "")] {
        let error = read(code, stdout).unwrap_err();
        assert!(error.contains("perlcritic"), "{error}");
    }
}

#[test]
fn perlcritic_without_a_bound_profile_has_no_plan() {
    let error = refused(&tool_request(&PERLCRITIC, "lint", "use strict;\n"));
    assert!(error.contains("perlcritic needs a config path"), "{error}");
}

#[test]
fn opa_format_reports_unformatted_files_and_parse_errors() {
    let formatted = "package a\n\nx := 1\n";
    let read = |text: &str, code: i32, stdout: &str, stderr: &str| {
        found(tool_request(&OPA, "format", text), code, stdout, stderr)
    };
    assert_eq!(read(formatted, 0, formatted, "").unwrap(), []);
    let dirty = read("package a\n\nx   := 1\n", 0, formatted, "").unwrap();
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].message, "file is not formatted");
    let stderr = format!(
        "failed to format Rego source file: 1 error occurred:\n{}:2: rego_parse_error: unexpected assign token\n",
        staged(OPA.file)
    );
    assert_eq!(
        seen(&read("package a\nx := := 1\n", 2, "", &stderr).unwrap()),
        [(OPA.file, "rego_parse_error")]
    );
}

#[test]
fn opa_fix_rewrites_the_file_in_place() {
    let (_fixture, planned) = plan_fixture(tool_request(&OPA, "format", "x   := 1\n"));
    let fix = planned.stages[0].fix.as_ref().unwrap();
    assert_eq!(fix.command.argv[1..3], ["fmt", "-w"]);
    assert_eq!(fix.accept, [0]);
}

fn opa_errors(errors: &[(&str, &str, u32)]) -> String {
    let listed: Vec<Value> = errors
        .iter()
        .map(|&(rel, code, row)| {
            json!({
                "message": "refused",
                "code": code,
                "location": {"file": json_file(rel), "row": row, "col": 1i32},
            })
        })
        .collect();
    json!({"errors": listed}).to_string()
}

#[test]
fn opa_typecheck_reports_errors_and_never_counts_noise_as_clean() {
    let read = |code: i32, stderr: &str| {
        found(
            tool_request(&OPA, "typecheck", "package a\n\nx := data.lib.missing(1)\n"),
            code,
            "",
            stderr,
        )
    };
    assert_eq!(read(0, "").unwrap(), []);
    let report = opa_errors(&[(OPA.file, "rego_type_error", 3)]);
    assert_eq!(
        seen(&read(1, &report).unwrap()),
        [(OPA.file, "rego_type_error")]
    );
    let error = read(0, "warning: noise\n").unwrap_err();
    assert!(error.contains("noise"), "{error}");
}

#[test]
fn opa_typecheck_is_never_clean_when_only_a_dependency_is_broken() {
    let request = || {
        let made = tool_request(&OPA, "typecheck", "package app\nx\n");
        let resolves = mapped(&made.1, "deps", &[("lib/base.rego", b"package lib\ny\n")]);
        edited(&made.2, |doc| doc["resolves"] = resolves);
        made
    };
    let (_fixture, planned) = plan_fixture(request());
    let argv = &planned.stages[0].checks[0].command.argv;
    for rel in [OPA.file, "lib/base.rego"] {
        assert!(argv.contains(&staged(rel)), "{argv:?}");
    }
    assert_eq!(found(request(), 0, "", "").unwrap(), []);
    let dependency = ("lib/base.rego", "rego_parse_error", 2);
    let error = found(request(), 1, "", &opa_errors(&[dependency])).unwrap_err();
    assert!(error.contains("lib/base.rego"), "{error}");
    let both = opa_errors(&[(OPA.file, "rego_parse_error", 2), dependency]);
    assert_eq!(
        seen(&found(request(), 1, "", &both).unwrap()),
        [(OPA.file, "rego_parse_error")]
    );
}

fn regal_report(level: &str) -> String {
    json!({
        "violations": [{
            "title": "use-assignment-operator",
            "description": "Prefer :=",
            "category": "style",
            "level": level,
            "location": {"file": REGAL.file, "row": 3i32, "col": 3i32},
        }],
        "summary": {
            "files_scanned": 1i32,
            "files_failed": 1i32,
            "rules_skipped": 0i32,
            "num_violations": 1i32,
        },
    })
    .to_string()
}

fn regal_request() -> Request {
    let made = bound(
        &REGAL,
        "lint",
        "package p\n\nx = 1\n",
        (".regal/config.yaml", ""),
    );
    edited(&made.2, |doc| {
        doc["tools"][REGAL.id]["env"] =
            json!([{"key": "REGAL_DISABLE_VERSION_CHECK", "value": "1"}]);
    });
    made
}

#[test]
fn regal_runs_on_relative_paths_with_a_config_file() {
    let (_fixture, planned) = plan_fixture(regal_request());
    let stage = &planned.stages[0];
    let command = &stage.checks[0].command;
    assert_eq!(command.make_dirs, [joined(".regal")]);
    assert!(
        command
            .argv
            .windows(2)
            .any(|pair| pair == ["--config-file".to_owned(), staged(".regal/config.yaml")]),
        "{:?}",
        command.argv
    );
    assert_eq!(command.argv.last().map(String::as_str), Some(REGAL.file));
    assert!(
        command
            .env
            .contains(&("REGAL_DISABLE_VERSION_CHECK".to_owned(), "1".to_owned())),
        "{:?}",
        command.env
    );
    assert!(
        stage
            .tool_files
            .iter()
            .any(|item| item.0 == ".regal/config.yaml"),
        "{:?}",
        stage.tool_files
    );
}

#[test]
fn regal_reports_errors_and_warnings_and_never_counts_noise_as_clean() {
    let clean = r#"{"violations":[],"summary":{"files_scanned":1,"files_failed":0,"rules_skipped":0,"num_violations":0}}"#;
    assert_eq!(found(regal_request(), 0, clean, "").unwrap(), []);
    for (code, level) in [(3i32, "error"), (2i32, "warning")] {
        let reported = found(regal_request(), code, &regal_report(level), "").unwrap();
        assert_eq!(
            seen(&reported),
            [(REGAL.file, "style/use-assignment-operator")]
        );
    }
    for (code, stdout, stderr) in [
        (0i32, regal_report("error"), ""),
        (0i32, "not json".to_owned(), ""),
        (1i32, r#"{"errors":["parse failure"]}"#.to_owned(), "boom\n"),
    ] {
        let error = found(regal_request(), code, &stdout, stderr).unwrap_err();
        assert!(error.contains("regal"), "{error}");
    }
}

#[test]
fn mix_format_reads_only_the_bound_formatter_file() {
    let config = (
        "core/quality/configs/mix_format/config.exs",
        "[line_length: 98]\n",
    );
    let request = || bound(&MIX_FORMAT, "format", "x = 1\n", config);
    let (_fixture, planned) = plan_fixture(request());
    let stage = &planned.stages[0];
    let named = ["--dot-formatter".to_owned(), staged(config.0)];
    for argv in [
        &stage.checks[0].command.argv,
        &stage.fix.as_ref().unwrap().command.argv,
    ] {
        assert!(argv.windows(2).any(|pair| pair == named), "{argv:?}");
    }
    let rels: Vec<&str> = stage
        .tool_files
        .iter()
        .map(|item| item.0.as_str())
        .collect();
    assert_eq!(rels, [config.0]);
    assert_eq!(found(request(), 0, "", "").unwrap(), []);
}

#[test]
fn mix_format_reports_files_relative_to_its_working_directory() {
    let read = |text: &str, stderr: &str| {
        found(tool_request(&MIX_FORMAT, "format", text), 1, "", stderr).unwrap()
    };
    let dirty = read(
        "x=1\n",
        &format!(
            "** (Mix) mix format failed due to --check-formatted.\nThe following files are not formatted:\n\n\u{1b}[1m\u{1b}[31m{}\n\u{1b}[0m\n1   -|x=1\n  1 +|x = 1\n",
            staged(MIX_FORMAT.file)
        ),
    );
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].path, "lib/a.ex");
    assert_eq!(dirty[0].message, "file is not formatted");
    let syntax = read(
        "x = 1\ny *\n",
        "mix format failed for file: lib/a.ex\n** (SyntaxError) invalid syntax found on lib/a.ex:2:3:\n    error: syntax error before: '*'\n",
    );
    assert_eq!(seen(&syntax), [("lib/a.ex", "syntax")]);
    assert_eq!(syntax[0].message, "syntax error before: '*'");
    assert_eq!(syntax[0].start_byte, Some(8));
}
