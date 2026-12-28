use super::analyzers::{bound, found, json_file, seen};
use super::core_tools::{checked, refused, staged};
use super::fixtures::{
    Request, Tool, batched_request, edited, parsed, plan_fixture, scratch_path, slashed, stable,
    stage_tool_files, tool_request,
};
use super::shard::{env_value, made_file};
use super::tool_case::arguments;
use quality_exec::schema::{EXECROOT, Run, SCRATCH};
use quality_result::proto::{Diagnostic, Severity};
use serde_json::json;

const DART: Tool = Tool {
    class: "dart",
    file: "a.dart",
    id: "dart",
};
const ERLFMT: Tool = Tool {
    class: "erlang",
    file: "a.erl",
    id: "erlfmt",
};
const FORTITUDE: Tool = Tool {
    class: "fortran",
    file: "a.f90",
    id: "fortitude",
};
const HLINT: Tool = Tool {
    class: "haskell",
    file: "A.hs",
    id: "hlint",
};
const JSONNET_LINT: Tool = Tool {
    class: "jsonnet",
    file: "a.jsonnet",
    id: "jsonnet_lint",
};
const JULIALINT: Tool = Tool {
    class: "julia",
    file: "a.jl",
    id: "julialint",
};
const PKL_LSP: Tool = Tool {
    class: "pkl",
    file: "a.pkl",
    id: "pkl_lsp",
};
const ZANUDA: Tool = Tool {
    class: "ocaml",
    file: "pkg/a.ml",
    id: "zanuda",
};
const ZIG_AST_CHECK: Tool = Tool {
    class: "zig",
    file: "a.zig",
    id: "zig_ast_check",
};

const JULIALINT_REPORT: &str = ".dx-julialint/report.json";
const ZANUDA_REPORT: &str = "dx-zanuda/out.jsonl";

fn with_report(
    made: Request,
    report: (&str, Option<&str>),
    code: i32,
    stderr: &str,
) -> Result<Vec<Diagnostic>, String> {
    let (fixture, planned) = plan_fixture(made);
    let run = Run {
        files: report
            .1
            .map(|text| (scratch_path(SCRATCH, report.0), text.as_bytes().to_vec()))
            .into_iter()
            .collect(),
        ..checked(&planned, code, "", stderr)
    };
    parsed(&fixture, &stable(vec![run])).map(|result| result.initial_diagnostics)
}

#[test]
fn erlfmt_fix_writes_in_place() {
    let (_fixture, planned) = plan_fixture(tool_request(&ERLFMT, "format", "-module( a ).\n"));
    let fix = planned.stages[0].fix.as_ref().unwrap();
    assert_eq!(fix.command.argv[1], "--write");
}

#[test]
fn jsonnet_lint_reports_problems_and_never_trusts_a_failed_run() {
    let read = |code: i32, stderr: &str| {
        found(
            tool_request(&JSONNET_LINT, "lint", "local x = 1; {}\n"),
            code,
            "",
            stderr,
        )
    };
    assert_eq!(read(0, "").unwrap(), []);
    let warned = read(
        2,
        &format!(
            "{}:1:7-17 Unused variable: x\n\nlocal x = 1;\n\n\nProblems found!\n",
            staged(JSONNET_LINT.file)
        ),
    )
    .unwrap();
    assert_eq!(warned.len(), 1);
    assert_eq!(warned[0].message, "Unused variable: x");
    let error = read(1, "ERROR: boom\n").unwrap_err();
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn fortitude_is_clean_on_an_empty_report_and_never_trusts_a_failed_run() {
    let read = |code: i32, stdout: &str| {
        found(
            tool_request(&FORTITUDE, "lint", "program p\nend program p\n"),
            code,
            stdout,
            "",
        )
    };
    assert_eq!(read(0, "[]").unwrap(), []);
    let error = read(2, "error: boom\n").unwrap_err();
    assert!(error.contains("fortitude"), "{error}");
}

fn zanuda_request(files: &[(&str, &str)], trees: &[&str]) -> Request {
    let made = batched_request(&ZANUDA, "lint", files);
    let entries: Vec<(&str, &str)> = trees.iter().map(|&rel| (rel, "cmt")).collect();
    stage_tool_files(&made.1, &made.2, ZANUDA.id, &entries);
    edited(&made.2, |doc| {
        doc["tools"][ZANUDA.id]["env"] =
            json!([{"key": "OCAMLLIB", "value": "external/ocaml/lib/ocaml"}]);
    });
    made
}

const IMPL_TREE: &str = "dx-zanuda/impl/pkg/a.ml.cmt";
const INTF_TREE: &str = "dx-zanuda/intf/pkg/a.mli.cmti";
const OTHER_TREE: &str = "dx-zanuda/impl/pkg/other.ml.cmt";

#[test]
fn zanuda_lists_the_typed_trees_of_its_batch_only() {
    let row = |kind: &str, source: &str, tree: &str| {
        format!("{kind}\t${{scratch}}/{source}\t${{scratch}}/{tree}\n")
    };
    let implementation = row("impl", "pkg/a.ml", IMPL_TREE);
    let interface = row("intf", "pkg/a.mli", INTF_TREE);
    let both: &[(&str, &str)] = &[("pkg/a.ml", "x\n"), ("pkg/a.mli", "y\n")];
    for (files, want) in [
        (&both[..1], vec![&implementation]),
        (both, vec![&implementation, &interface]),
    ] {
        let (_fixture, planned) =
            plan_fixture(zanuda_request(files, &[IMPL_TREE, INTF_TREE, OTHER_TREE]));
        let command = &planned.stages[0].checks[0].command;
        assert_eq!(command.make_files.len(), 1);
        let mut rows: Vec<String> = made_file(command, "${scratch}/dx-zanuda/list.tsv")
            .split_inclusive('\n')
            .map(slashed)
            .collect();
        rows.sort();
        assert_eq!(rows.iter().collect::<Vec<_>>(), want);
        let args = arguments(command);
        assert_eq!(
            args[..4],
            [
                "-cmt-list",
                "${scratch}/dx-zanuda/list.tsv",
                "-no-top_file_license",
                "-no-check-filesystem",
            ]
        );
        assert_eq!(
            args[args.len() - 2..],
            [
                "-ordjsonl".to_owned(),
                format!("${{scratch}}/{ZANUDA_REPORT}")
            ]
        );
        for kept in ["-no-camel_cased_types", "-no-exc_error_swallowing"] {
            assert!(!command.argv.iter().any(|arg| arg == kept), "{kept}");
        }
        assert_eq!(
            env_value(command, "OCAMLLIB").as_deref(),
            Some("${execroot}/external/ocaml/lib/ocaml")
        );
    }
}

#[test]
fn zanuda_turns_off_the_lints_that_its_config_does_not_name() {
    let disabled = |config: Option<&str>| {
        let made = tool_request(&ZANUDA, "lint", "x\n");
        let files = [
            (IMPL_TREE, "cmt"),
            ("cfg/zanuda.txt", config.unwrap_or_default()),
        ];
        stage_tool_files(&made.1, &made.2, ZANUDA.id, &files);
        if config.is_some() {
            edited(&made.2, |doc| {
                doc["tools"][ZANUDA.id]["config"] = json!(files[1].0);
            });
        }
        let (_fixture, planned) = plan_fixture(made);
        let args = arguments(&planned.stages[0].checks[0].command);
        ["-no-exc_failwith", "-no-mutability_check", "-no-if_bool"]
            .map(|flag| args.iter().any(|arg| arg == flag))
    };
    assert_eq!(disabled(None), [true, true, false]);
    assert_eq!(disabled(Some("exc_failwith\n")), [false, true, true]);
}

#[test]
fn zanuda_reads_its_report_and_never_trusts_a_failed_run() {
    let read = |code: i32, report: &str, stderr: &str| {
        let made = zanuda_request(&[("pkg/a.ml", "let x = 1\nsmells\n")], &[IMPL_TREE]);
        with_report(made, (ZANUDA_REPORT, Some(report)), code, stderr)
    };
    assert_eq!(read(0, "", "").unwrap(), []);
    let smell = json!({
        "message": "smells bad\n",
        "location": {
            "path": json_file("pkg/a.ml"),
            "range": {"start": {"line": 2i32, "column": 1i32}},
        },
        "severity": "INFO",
        "code": {"value": "if_bool", "url": "u"},
    });
    assert_eq!(
        seen(&read(0, &format!("{smell}\n"), "").unwrap()),
        [("pkg/a.ml", "if_bool")]
    );
    let error = read(1, "", "cannot read cmt\n").unwrap_err();
    assert!(error.contains("cannot read cmt"), "{error}");
}

#[test]
fn zanuda_without_a_typed_tree_fails_the_action() {
    let made = zanuda_request(&[("pkg/missing.ml", "let y = 2\n")], &[IMPL_TREE]);
    let error = refused(&made);
    assert!(error.contains("-no-bin-annot"), "{error}");
}

#[test]
fn hlint_reports_findings_with_the_bound_hints_and_never_trusts_a_failed_run() {
    let config = ("cfg/hlint.yaml", "");
    let request = || bound(&HLINT, "lint", "f = redundant\n", config);
    let (_fixture, planned) = plan_fixture(request());
    assert_eq!(
        planned.stages[0].checks[0].command.argv[1..4],
        [
            "--json".to_owned(),
            format!("--hint={}", staged(config.0)),
            "--".to_owned(),
        ]
    );
    let rels: Vec<&str> = planned.stages[0]
        .tool_files
        .iter()
        .map(|item| item.0.as_str())
        .collect();
    assert_eq!(rels, [config.0]);
    let read = |code: i32, stdout: &str| found(request(), code, stdout, "");
    assert_eq!(read(0, "[]").unwrap(), []);
    let hint = json!([{
        "module": [], "decl": [], "severity": "Warning", "hint": "Use id",
        "file": json_file(HLINT.file),
        "startLine": 1i32, "startColumn": 5i32, "endLine": 1i32, "endColumn": 12i32,
        "from": "x", "to": "id", "note": [], "refactorings": "[]",
    }]);
    assert_eq!(
        seen(&read(1, &hint.to_string()).unwrap()),
        [("A.hs", "Use id")]
    );
    let error = read(1, "").unwrap_err();
    assert!(error.contains("hlint"), "{error}");
}

fn zig_error(rel: &str) -> String {
    format!(
        "{}:1:1: error: unused local variable\nunused\n^\n",
        staged(rel)
    )
}

#[test]
fn zig_ast_check_reports_errors_and_never_trusts_a_failed_run() {
    let read = |code: i32, stderr: &str| {
        found(
            tool_request(&ZIG_AST_CHECK, "lint", "unused\n"),
            code,
            "",
            stderr,
        )
    };
    assert_eq!(read(0, "").unwrap(), []);
    assert_eq!(
        seen(&read(1, &zig_error("a.zig")).unwrap()),
        [("a.zig", "ast_check")]
    );
    let error = read(
        1,
        "error: unable to open file 'x' for ast-check: FileNotFound\n",
    )
    .unwrap_err();
    assert!(error.contains("FileNotFound"), "{error}");
}

#[test]
fn zig_ast_check_runs_one_process_per_file() {
    let rels = ["a.zig", "b.zig"];
    let (fixture, planned) = plan_fixture(batched_request(
        &ZIG_AST_CHECK,
        "lint",
        &rels.map(|rel| (rel, "unused\n")),
    ));
    let stage = &planned.stages[0];
    assert_eq!(stage.check_budget, Some(0));
    assert_eq!(stage.checks[0].command.argv[1], "ast-check");
    let runs = rels
        .iter()
        .map(|&rel| Run {
            batch: vec![rel.to_owned()],
            ..checked(&planned, 1, "", &zig_error(rel))
        })
        .collect();
    let result = parsed(&fixture, &stable(runs)).unwrap();
    assert_eq!(
        seen(&result.initial_diagnostics),
        [("a.zig", "ast_check"), ("b.zig", "ast_check")]
    );
}

#[test]
fn zig_ast_check_runs_the_guard() {
    let read = |text: &str| found(tool_request(&ZIG_AST_CHECK, "lint", text), 0, "", "").unwrap();
    let banned = read("fn f() void {\n    g() catch unreachable;\n}\n");
    assert_eq!(seen(&banned), [("a.zig", "catch_unreachable")]);
    assert_eq!(banned[0].severity, i32::from(Severity::Error));
    assert_eq!(read("fn f() !void {\n    try g();\n}\n"), []);
}

#[test]
fn julialint_reads_its_report_and_never_trusts_a_failed_run() {
    let request = || tool_request(&JULIALINT, "lint", "f() = missing\n");
    let (_fixture, planned) = plan_fixture(request());
    assert!(planned.stages[0].fix.is_none());
    let command = &planned.stages[0].checks[0].command;
    assert_eq!(
        command.argv[1..7],
        [
            "--root".to_owned(),
            SCRATCH.to_owned(),
            "--scratch".to_owned(),
            staged(".dx-julialint"),
            "--report".to_owned(),
            staged(JULIALINT_REPORT),
        ]
    );
    let read = |code: i32, report: Option<&str>| {
        with_report(request(), (JULIALINT_REPORT, report), code, "")
    };
    let line = |file: &str| {
        let finding = json!({
            "v": 1i32, "file": file, "line": 1i32, "col": 3i32, "severity": "error",
            "rule": "missing-reference", "message": "Missing reference: x",
        });
        format!("{finding}\n")
    };
    assert_eq!(read(0, Some("")).unwrap(), []);
    assert_eq!(
        seen(&read(0, Some(&line(&json_file(JULIALINT.file)))).unwrap()),
        [("a.jl", "julialint/missing-reference")]
    );
    let stray = line("/elsewhere/b.jl");
    for (code, report) in [(2i32, None), (0i32, Some(stray.as_str()))] {
        let error = read(code, report).unwrap_err();
        assert!(error.contains("julialint"), "{error}");
    }
}

fn pkl_lsp_request() -> Request {
    let made = tool_request(&PKL_LSP, "lint", "local unused = 1\n");
    edited(&made.2, |doc| {
        doc["tools"][PKL_LSP.id]["path_tools"] = json!([
            {"name": "java", "binary": "jdk/bin/java"},
            {"name": "pkl-lsp.jar", "binary": "jars/pkl-lsp.jar"},
            {"name": "pkl-lsp-natives.jar", "binary": "jars/natives.jar"},
        ]);
    });
    made
}

#[test]
fn pkl_lsp_starts_java_with_a_pinned_home_and_class_path() {
    let (_fixture, planned) = plan_fixture(pkl_lsp_request());
    let stage = &planned.stages[0];
    assert!(stage.fix.is_none());
    let command = &stage.checks[0].command;
    for name in ["USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        assert!(
            command
                .env
                .iter()
                .any(|entry| entry.0 == name && entry.1.contains(".dx-pkl-lsp")),
            "{name}: {:?}",
            command.env
        );
    }
    let argv = arguments(command);
    let at = argv.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(argv[at + 1], "${execroot}/jdk/bin/java");
    let resolved: Vec<String> = command
        .resolve_args
        .iter()
        .map(|arg| slashed(arg))
        .collect();
    assert_eq!(resolved, [argv[at + 1].as_str()]);
    assert!(argv[at + 2].starts_with("-Duser.home="), "{argv:?}");
    assert_eq!(
        argv[at + 3..at + 7],
        [
            "-XX:+UseSerialGC",
            "-XX:TieredStopAtLevel=1",
            "--enable-native-access=ALL-UNNAMED",
            "-cp",
        ]
    );
    for jar in ["jars/pkl-lsp.jar", "jars/natives.jar"] {
        assert!(
            argv[at + 7].contains(&format!("{EXECROOT}/{jar}")),
            "{argv:?}"
        );
    }
    assert_eq!(argv[at + 8], "org.pkl.lsp.cli.Main");
}

#[test]
fn pkl_lsp_maps_findings_and_never_trusts_a_failed_run() {
    let read = |code: i32, stdout: &str| found(pkl_lsp_request(), code, stdout, "");
    let finding = json!({
        "file": json_file(PKL_LSP.file), "line": 1i32, "col": 7i32, "severity": 2i32,
        "code": "unused", "message": "Unused local",
    });
    assert_eq!(
        seen(&read(1, &format!("{finding}\n")).unwrap()),
        [("a.pkl", "unused")]
    );
    let error = read(2, "").unwrap_err();
    assert!(error.contains("pkl_lsp"), "{error}");
}

#[test]
fn dart_formats_without_a_home_and_never_trusts_a_silent_exit() {
    let request = || tool_request(&DART, "format", "void main() { }\n");
    let (_fixture, planned) = plan_fixture(request());
    let stage = &planned.stages[0];
    let command = &stage.checks[0].command;
    assert_eq!(command.argv[1..3], ["--suppress-analytics", "format"]);
    assert!(
        command
            .env
            .contains(&("DART_SUPPRESS_ANALYTICS".to_owned(), "true".to_owned())),
        "{:?}",
        command.env
    );
    assert!(
        !command.env.iter().any(|entry| entry.0 == "HOME"),
        "{:?}",
        command.env
    );
    let fix = stage.fix.as_ref().unwrap();
    assert_eq!(
        fix.command.argv[1..4],
        ["--suppress-analytics", "format", "--output=write"]
    );
    assert_eq!(fix.accept, [0]);

    let read = |code: i32, stdout: &str, stderr: &str| found(request(), code, stdout, stderr);
    let unchanged = "Formatted 1 file (0 changed) in 0.00 seconds.\n";
    assert_eq!(read(0, unchanged, "").unwrap(), []);
    let changed = format!(
        "Changed {}\nFormatted 1 file (1 changed) in 0.00 seconds.\n",
        staged(DART.file)
    );
    let dirty = read(1, &changed, "").unwrap();
    assert_eq!(dirty.len(), 1);
    assert_eq!(dirty[0].message, "file is not formatted");
    let refusal = format!(
        "Could not format because the source could not be parsed:\n\nline 1, column 1 of {}: Expected an identifier.\n",
        staged(DART.file)
    );
    let broken = read(65, "Formatted no files in 0.00 seconds.\n", &refusal).unwrap();
    assert_eq!(seen(&broken), [("a.dart", "syntax")]);
    assert_eq!(
        fix.results.crash(65, &[refusal.as_bytes()], &stage.files),
        None
    );
    let error = read(1, unchanged, "").unwrap_err();
    assert!(error.contains("dart"), "{error}");
}
