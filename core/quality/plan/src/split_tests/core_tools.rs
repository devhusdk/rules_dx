use super::fixtures::{
    Request, Tool, batched_request, check_argv, edited, parsed, plan, plan_fixture, planned_from,
    scratch_path, stable, stage_tool_files, step_run, tool_request,
};
use super::tools::{FORTITUDE, TAPLO};
use quality_exec::schema::{Capture, Plan, Run, SCRATCH, SCRATCH_JSON};
use quality_result::proto::{Convergence, Diagnostic, FileEdits, QualityResult};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const RUSTFMT: Tool = Tool {
    class: "rust",
    file: "src/lib.rs",
    id: "rustfmt",
};
const MARKDOWN: Tool = Tool {
    class: "markdown",
    file: "doc/guide.md",
    id: "markdown_check",
};
const SCHEMA_CHECK: Tool = Tool {
    class: "toml",
    file: "a.toml",
    id: "schema_check",
};
const BUILDIFIER: Tool = Tool {
    class: "starlark",
    file: "a.bzl",
    id: "buildifier",
};
const VALE: Tool = Tool {
    class: "markdown",
    file: "doc.md",
    id: "vale",
};
const GERSEMI: Tool = Tool {
    class: "cmake",
    file: "CMakeLists.txt",
    id: "gersemi",
};
const PSSCRIPTANALYZER: Tool = Tool {
    class: "powershell",
    file: "a.ps1",
    id: "psscriptanalyzer",
};
const TFLINT: Tool = Tool {
    class: "terraform",
    file: "main.tf",
    id: "tflint",
};
const CFN_LINT: Tool = Tool {
    class: "cloudformation",
    file: "stack.yaml",
    id: "cfn_lint",
};
const YAMLLINT: Tool = Tool {
    class: "yaml",
    file: "a.yaml",
    id: "yamllint",
};
const GOFUMPT: Tool = Tool {
    class: "go",
    file: "a.go",
    id: "gofumpt",
};

pub(super) fn staged(rel: &str) -> String {
    scratch_path(SCRATCH, rel)
}

pub(super) fn checked(planned: &Plan, code: i32, stdout: &str, stderr: &str) -> Run {
    Run {
        stderr: stderr.as_bytes().to_vec(),
        stdout: stdout.as_bytes().to_vec(),
        ..step_run(planned, 0, code)
    }
}

fn rechecked(run: Run) -> Run {
    Run {
        recheck: true,
        ..run
    }
}

fn fixed(changed: &[(&str, &str)], runs: Vec<Run>) -> Capture {
    Capture {
        changed: changed
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.to_owned()))
            .collect(),
        rounds: 2,
        ..stable(runs)
    }
}

pub(super) fn mapped(root: &Path, dir: &str, files: &[(&str, &[u8])]) -> serde_json::Value {
    fs::create_dir_all(root.join(dir)).unwrap();
    let entries: Vec<serde_json::Value> = files
        .iter()
        .enumerate()
        .map(|(at, &(rel, bytes))| {
            let exec = root.join(dir).join(at.to_string());
            fs::write(&exec, bytes).unwrap();
            json!({"workspace": rel, "exec": exec.to_str().unwrap()})
        })
        .collect();
    json!(entries)
}

fn rustfmt_request(files: &[(&str, &str)], siblings: &[(&str, &[u8])]) -> Request {
    let made = batched_request(&RUSTFMT, "format", files);
    stage_tool_files(&made.1, &made.2, RUSTFMT.id, &[("rustfmt.toml", "")]);
    let around = mapped(&made.1, "siblings", siblings);
    edited(&made.2, |doc| {
        doc["siblings"] = around;
        doc["tools"][RUSTFMT.id]["config"] = json!("rustfmt.toml");
        doc["tools"][RUSTFMT.id]["edition"] = json!("2024");
    });
    made
}

fn rustfmt_diffs(rels: &[&str]) -> String {
    rels.iter()
        .map(|rel| format!("Diff in {}:1:\n-x  \n+x\n", staged(rel)))
        .collect::<Vec<_>>()
        .concat()
}

fn paths(edits: &[FileEdits]) -> Vec<&str> {
    edits.iter().map(|edit| edit.path.as_str()).collect()
}

fn file_list(planned: &Plan) -> serde_json::Value {
    let command = &planned.stages[0].checks[0].command;
    let [(path, text)] = command.make_files.as_slice() else {
        panic!("{command:?}");
    };
    let argv = check_argv(planned);
    for pair in [["--root", SCRATCH], ["--files", path]] {
        assert!(argv.windows(2).any(|args| *args == pair), "{argv:?}");
    }
    serde_json::from_str(text).unwrap()
}

pub(super) fn refused(made: &Request) -> String {
    let output = made.1.join("plan.json");
    let error = plan(&made.2, output.to_str().unwrap()).unwrap_err();
    assert!(!output.exists());
    error
}

pub(super) fn diagnosed(
    made: Request,
    code: i32,
    stdout: &str,
    stderr: &str,
) -> Result<QualityResult, String> {
    let (fixture, planned) = plan_fixture(made);
    let run = checked(&planned, code, stdout, stderr);
    parsed(&fixture, &stable(vec![run]))
}

#[test]
fn rustfmt_fixes_dirty_files_to_stable() {
    let made = rustfmt_request(&[("src/main.rs", "x  \ny\t")], &[]);
    let (fixture, planned) = plan_fixture(made);
    let result = parsed(
        &fixture,
        &fixed(
            &[("src/main.rs", "x\ny")],
            vec![
                checked(&planned, 1, &rustfmt_diffs(&["src/main.rs"]), ""),
                rechecked(checked(&planned, 0, "", "")),
            ],
        ),
    )
    .unwrap();
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.completed_rounds, 2);
    assert_eq!(result.initial_diagnostics.len(), 1);
    let finding = &result.initial_diagnostics[0];
    assert_eq!(finding.tool_id, "rustfmt");
    assert_eq!(finding.message, "file is not formatted");
    assert!(finding.fixable);
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.replacements.len(), 1);
    let edit = &result.replacements[0].edits[0];
    assert_eq!((edit.start_byte, edit.end_byte), (1, 6));
    assert_eq!(edit.replacement, b"\ny");
}

#[test]
fn rustfmt_makes_every_unformatted_module_fixable_for_every_producer() {
    let mut replaced = Vec::new();
    for producer in [
        "//deploy/private/release:x",
        "//deploy/private/release:x_upstream",
    ] {
        let made = rustfmt_request(
            &[
                ("src/lib.rs", "pub mod candidate;\npub fn f() {}  \n"),
                ("src/candidate.rs", "pub fn candidate() {}  \n"),
            ],
            &[],
        );
        edited(&made.2, |doc| doc["producer"] = json!(producer));
        let (fixture, planned) = plan_fixture(made);
        let dirty = rustfmt_diffs(&["src/lib.rs", "src/candidate.rs"]);
        let result = parsed(
            &fixture,
            &fixed(
                &[
                    ("src/lib.rs", "pub mod candidate;\npub fn f() {}\n"),
                    ("src/candidate.rs", "pub fn candidate() {}\n"),
                ],
                vec![
                    checked(&planned, 1, &dirty, ""),
                    rechecked(checked(&planned, 0, "", "")),
                ],
            ),
        )
        .unwrap();
        assert_eq!(result.producer, producer);
        assert_eq!(result.initial_diagnostics.len(), 2);
        assert!(result.initial_diagnostics.iter().all(|item| item.fixable));
        assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
        assert_eq!(
            paths(&result.replacements),
            ["src/candidate.rs", "src/lib.rs"]
        );
        replaced.push(result.replacements);
    }
    assert_eq!(replaced[0], replaced[1]);
}

#[test]
fn rustfmt_stages_its_supporting_modules_but_never_owns_them() {
    let made = rustfmt_request(
        &[
            ("src/lib.rs", "mod child;  \n"),
            ("shared/util.rs", "pub fn u() {}\n"),
        ],
        &[
            ("src/child.rs", b"mod grand;  \n"),
            ("src/child/grand.rs", b"pub fn g() {}  \n"),
            ("README.md", b"# Readme\n"),
        ],
    );
    let (fixture, planned) = plan_fixture(made);
    assert_eq!(
        planned.context.keys().collect::<Vec<_>>(),
        ["README.md", "src/child.rs", "src/child/grand.rs"]
    );
    assert_eq!(
        planned.stages[0].placeholders,
        [
            "shared/util.rs",
            "src/child.rs",
            "src/child/grand.rs",
            "src/lib.rs"
        ]
    );
    let dirty = rustfmt_diffs(&["src/lib.rs", "src/child.rs", "src/child/grand.rs"]);
    let supporting = rustfmt_diffs(&["src/child.rs", "src/child/grand.rs"]);
    let result = parsed(
        &fixture,
        &fixed(
            &[("src/lib.rs", "mod child;\n")],
            vec![
                checked(&planned, 1, &dirty, ""),
                rechecked(checked(&planned, 1, &supporting, "")),
            ],
        ),
    )
    .unwrap();
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(result.initial_diagnostics[0].path, "src/lib.rs");
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(paths(&result.replacements), ["src/lib.rs"]);
}

#[test]
fn rustfmt_fails_the_check_on_a_missing_module_and_its_fix_does_not_accept_that_exit() {
    let made = rustfmt_request(&[("src/lib.rs", "mod child;\n")], &[]);
    let (fixture, planned) = plan_fixture(made);
    let missing = format!(
        "Error writing files: failed to resolve mod `child`: {} does not exist",
        Path::new("src").join("child.rs").display()
    );
    let stderr = format!("{missing}\n");
    let error = parsed(&fixture, &stable(vec![checked(&planned, 1, "", &stderr)])).unwrap_err();
    let head = format!(
        "pipeline failed: tool execution failed for rustfmt: rustfmt failed with exit 1: {missing}"
    );
    assert!(error.starts_with(&head), "{error}");
    assert!(error.contains("config rustfmt.toml"), "{error}");
    let fix = planned.stages[0].fix.as_ref().unwrap();
    assert!(!fix.accept.contains(&1));
}

#[test]
fn rustfmt_keeps_a_file_with_a_syntax_error_and_reports_it() {
    let made = rustfmt_request(
        &[
            ("src/lib.rs", "mod child;  \n"),
            ("src/child.rs", "fn f( {\n"),
        ],
        &[],
    );
    let (fixture, planned) = plan_fixture(made);
    let unclosed = format!(
        "error: this file contains an unclosed delimiter\n --> {}:1:4\n",
        staged("src/child.rs")
    );
    let result = parsed(
        &fixture,
        &fixed(
            &[("src/lib.rs", "mod child;\n")],
            vec![
                checked(&planned, 1, &rustfmt_diffs(&["src/lib.rs"]), &unclosed),
                rechecked(checked(&planned, 1, "", &unclosed)),
            ],
        ),
    )
    .unwrap();
    assert_eq!(result.convergence, i32::from(Convergence::Stable));
    assert_eq!(paths(&result.replacements), ["src/lib.rs"]);
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert_eq!(result.terminal_diagnostics[0].path, "src/child.rs");
    assert!(
        result.terminal_diagnostics[0]
            .message
            .contains("unclosed delimiter")
    );
}

#[test]
fn rustfmt_fails_on_a_supporting_module_it_cannot_parse() {
    let made = rustfmt_request(
        &[("src/lib.rs", "mod child;\n")],
        &[("src/child.rs", b"fn f( {\n")],
    );
    let unclosed = format!(
        "error: this file contains an unclosed delimiter\n --> {}:1:4\n",
        staged("src/child.rs")
    );
    let error = diagnosed(made, 1, "", &unclosed).unwrap_err();
    assert!(
        error.contains("rustfmt cannot parse supporting file src/child.rs"),
        "{error}"
    );
}

#[test]
fn tools_that_need_an_edition_have_no_plan_without_one() {
    let rustfmt = rustfmt_request(&[("src/main.rs", "fn main() {}\n")], &[]);
    edited(&rustfmt.2, |doc| {
        doc["tools"][RUSTFMT.id]["edition"] = serde_json::Value::Null;
    });
    let gofumpt = tool_request(&GOFUMPT, "format", "package a\n");
    for (made, message) in [
        (rustfmt, "request tool edition"),
        (gofumpt, "--tool-edition"),
    ] {
        let error = refused(&made);
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn gofumpt_checks_and_fixes_with_the_lang_of_its_caller() {
    let (_dir, root, request) = tool_request(&GOFUMPT, "format", "package a\n");
    edited(&request, |doc| {
        doc["tools"][GOFUMPT.id]["edition"] = json!("go1.26");
    });
    let (_path, planned) = planned_from(&root, &request);
    let fix = planned.stages[0].fix.as_ref().unwrap();
    assert_eq!(check_argv(&planned)[1], "-lang=go1.26");
    assert_eq!(fix.command.argv[1], "-lang=go1.26");
}

#[test]
fn vale_reports_without_rewriting() {
    let made = tool_request(&VALE, "lint", "aaa cotton bbb\n");
    stage_tool_files(
        &made.1,
        &made.2,
        VALE.id,
        &[("vdir/.vale.ini", "StylesPath = styles\n")],
    );
    edited(&made.2, |doc| {
        doc["tools"][VALE.id]["config"] = json!("vdir/.vale.ini");
    });
    let (fixture, planned) = plan_fixture(made);
    assert!(planned.stages[0].fix.is_none());
    let alerts = json!({scratch_path(SCRATCH_JSON, VALE.file): [{
        "Action": {"Name": "", "Params": null},
        "Span": [5, 10],
        "Check": "Test.Cotton",
        "Description": "",
        "Link": "",
        "Message": "Avoid cotton.",
        "Severity": "error",
        "Match": "cotton",
        "Line": 1,
    }]});
    let result = parsed(
        &fixture,
        &stable(vec![checked(&planned, 1, &alerts.to_string(), "")]),
    )
    .unwrap();
    assert_eq!(result.completed_rounds, 1);
    assert_eq!(result.initial_diagnostics.len(), 1);
    let finding = &result.initial_diagnostics[0];
    assert_eq!(finding.rule_id, "Test.Cotton");
    assert_eq!((finding.start_byte, finding.end_byte), (Some(4), Some(10)));
    assert!(!finding.fixable);
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
}

fn markdown_request(
    files: &[(&str, &str)],
    siblings: &[(&str, &[u8])],
    resolves: &[(&str, &[u8])],
) -> Request {
    let made = batched_request(&MARKDOWN, "lint", files);
    let around = mapped(&made.1, "siblings", siblings);
    let targets = mapped(&made.1, "resolves", resolves);
    edited(&made.2, |doc| {
        doc["siblings"] = around;
        doc["resolves"] = targets;
    });
    made
}

#[test]
fn markdown_check_passes_any_number_of_files_in_one_short_command() {
    const WINDOWS_COMMAND: usize = 32_000;
    let names: Vec<String> = (0..WINDOWS_COMMAND / 20)
        .map(|index| format!("some/directory/page={index}.md"))
        .collect();
    let files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), "# Page\n"))
        .collect();
    let (_fixture, planned) = plan_fixture(markdown_request(&files, &[], &[]));
    assert!(check_argv(&planned).concat().len() < WINDOWS_COMMAND);
    assert_eq!(file_list(&planned)["sources"], json!(names));
}

#[test]
fn markdown_check_reports_workspace_keyed_findings_without_rewriting() {
    let made = markdown_request(
        &[
            ("README.md", "# Readme\n"),
            ("doc/guide.md", "# Guide\n\nBROKEN\n"),
        ],
        &[],
        &[],
    );
    let (fixture, planned) = plan_fixture(made);
    assert!(planned.stages[0].fix.is_none());
    let finding = json!({
        "path": "doc/guide.md",
        "line": 2i32,
        "kind": "heading-hierarchy",
        "message": "link target nope.md does not match a checked source",
    });
    let result = parsed(
        &fixture,
        &stable(vec![checked(&planned, 0, &format!("{finding}\n"), "")]),
    )
    .unwrap();
    assert_eq!(result.completed_rounds, 1);
    assert_eq!(result.initial_diagnostics.len(), 1);
    let found = &result.initial_diagnostics[0];
    assert_eq!(found.tool_id, "markdown_check");
    assert_eq!(found.rule_id, "heading-hierarchy");
    assert_eq!(found.path, "doc/guide.md");
    assert_eq!((found.start_byte, found.end_byte), (Some(8), Some(8)));
    assert!(!found.fixable);
    assert_eq!(result.terminal_diagnostics.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
}

#[test]
fn schema_check_passes_any_number_of_files_in_one_short_command() {
    const WINDOWS_COMMAND: usize = 32_000;
    let names: Vec<String> = (0..WINDOWS_COMMAND / 20)
        .map(|index| format!("some/directory/file_{index}.toml"))
        .collect();
    let files: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), "a = 1\n"))
        .collect();
    let (_fixture, planned) = plan_fixture(batched_request(&SCHEMA_CHECK, "typecheck", &files));
    assert!(check_argv(&planned).concat().len() < WINDOWS_COMMAND);
    let list = file_list(&planned);
    assert_eq!(list["sources"].as_array().unwrap().len(), names.len());
}

#[test]
fn schema_check_reads_every_listed_schema_and_reports_one_position() {
    let made = batched_request(
        &SCHEMA_CHECK,
        "typecheck",
        &[
            ("a/[id].toml", "#:schema ../s.json\na = 1\n"),
            ("date=2024/x.toml", "a = 1\n"),
        ],
    );
    let schemas = mapped(
        &made.1,
        "resolves",
        &[("s.json", b"{}"), ("v=1/s.json", b"{}")],
    );
    edited(&made.2, |doc| {
        doc["resolves"] = schemas;
    });
    let (fixture, planned) = plan_fixture(made);
    assert!(planned.stages[0].fix.is_none());
    let list = file_list(&planned);
    assert_eq!(list["sources"], json!(["a/[id].toml", "date=2024/x.toml"]));
    assert_eq!(list["schemas"], json!(["s.json", "v=1/s.json"]));
    let finding = json!({
        "column": 5i32,
        "kind": "schema-mismatch",
        "line": 2i32,
        "message": "/a: 1 is not of type \"string\"",
        "path": "a/[id].toml",
    });
    let result = parsed(
        &fixture,
        &stable(vec![checked(&planned, 0, &format!("{finding}\n"), "")]),
    )
    .unwrap();
    assert_eq!(result.initial_diagnostics.len(), 1);
    let found = &result.initial_diagnostics[0];
    assert_eq!(found.tool_id, "schema_check");
    assert_eq!(found.rule_id, "schema-mismatch");
    assert_eq!(found.path, "a/[id].toml");
    assert_eq!((found.start_byte, found.end_byte), (Some(23), Some(23)));
}

#[test]
fn schema_check_lists_a_schema_that_is_also_a_source() {
    let made = batched_request(
        &SCHEMA_CHECK,
        "typecheck",
        &[("a.json", "{}"), ("s.json", "{}")],
    );
    let listed = format!("s.json\t{}\n", made.1.join("s.json").display());
    edited(&made.2, |doc| {
        doc["lists"] = json!({"list-0": listed});
        doc["resolve_lists"] = json!([{"extensions": [], "list": "list-0"}]);
    });
    let (_fixture, planned) = plan_fixture(made);
    let list = file_list(&planned);
    assert_eq!(list["sources"], json!(["a.json", "s.json"]));
    assert_eq!(list["schemas"], json!(["s.json"]));
}

#[test]
fn markdown_check_fails_the_action_on_any_other_exit() {
    let made = markdown_request(&[("doc/guide.md", "# Guide\n")], &[], &[]);
    let error = diagnosed(made, 2, "", "markdown_check: bad usage").unwrap_err();
    assert!(
        error.contains("invalid tool output for markdown_check"),
        "{error}"
    );
    assert!(error.contains("findings exist only on exit 0"), "{error}");
}

#[test]
fn siblings_and_resolves_are_staged_but_never_become_quality_sources() {
    let made = markdown_request(
        &[("doc/guide.md", "# Guide\n")],
        &[("LICENSE", b"license\n")],
        &[("doc/target.md", b"# Target\n")],
    );
    let (fixture, planned) = plan_fixture(made);
    assert_eq!(
        planned.context.keys().collect::<Vec<_>>(),
        ["LICENSE", "doc/target.md"]
    );
    assert_eq!(planned.stages[0].files, ["doc/guide.md"]);
    let argv = check_argv(&planned);
    assert!(!argv.iter().any(|arg| arg == "--sibling"), "{argv:?}");
    let result = parsed(&fixture, &stable(vec![checked(&planned, 0, "", "")])).unwrap();
    assert_eq!(result.initial_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.terminal_diagnostics, Vec::<Diagnostic>::new());
    assert_eq!(result.original_snapshot.len(), 1);
    assert_eq!(result.original_snapshot[0].path, "doc/guide.md");
    assert_eq!(result.terminal_snapshot.len(), 1);
    assert_eq!(result.replacements, Vec::<FileEdits>::new());
}

#[test]
fn supporting_files_named_twice_are_refused() {
    let guide = [("doc/guide.md", "# Guide\n")];
    let license: [(&str, &[u8]); 1] = [("LICENSE", b"license\n")];
    let twice: [(&str, &[u8]); 2] = [("doc/target.md", b"first"), ("doc/target.md", b"second")];
    let source: [(&str, &[u8]); 1] = [("doc/guide.md", b"other\n")];
    for (made, message) in [
        (
            markdown_request(&guide, &source, &[]),
            r#"invalid request: sibling "doc/guide.md" shadows a checked source"#,
        ),
        (
            markdown_request(&guide, &license, &license),
            r#"invalid request: resolve "LICENSE" shadows a checked source"#,
        ),
        (
            markdown_request(&guide, &license, &source),
            r#"invalid request: resolve "doc/guide.md" shadows a checked source"#,
        ),
        (
            markdown_request(&guide, &[], &twice),
            r#"invalid request: duplicate resolve "doc/target.md""#,
        ),
    ] {
        assert_eq!(refused(&made), message);
    }
}

#[test]
fn a_linked_file_may_be_binary() {
    let guide = [("doc/guide.md", "# Guide\n")];
    let binary: [(&str, &[u8]); 1] = [("doc/logo.png", b"\xff")];
    for made in [
        markdown_request(&guide, &binary, &[]),
        markdown_request(&guide, &[], &binary),
    ] {
        let result = diagnosed(made, 0, "", "").unwrap();
        assert_eq!(result.initial_diagnostics, Vec::<Diagnostic>::new());
    }
}

#[test]
fn a_stage_that_names_a_sibling_is_refused() {
    let made = markdown_request(
        &[("doc/guide.md", "# Guide\n")],
        &[("LICENSE", b"license text\n")],
        &[],
    );
    edited(&made.2, |doc| {
        doc["stages"][0]["sources"] = json!(["doc/guide.md", "LICENSE"]);
    });
    assert_eq!(
        refused(&made),
        r#"invalid request: stage source "LICENSE" has no declared source input"#
    );
}

#[test]
fn a_stage_tool_without_an_entry_is_refused() {
    let made = tool_request(&TAPLO, "format", "a = 1\n");
    edited(&made.2, |doc| {
        doc["tools"] = json!({});
    });
    assert_eq!(
        refused(&made),
        r#"invalid request: stage tool "taplo" has no declared tool entry"#
    );
}

#[test]
fn a_tool_that_does_not_exist_is_refused() {
    let tool = Tool {
        id: "custom",
        ..TAPLO
    };
    assert_eq!(
        refused(&tool_request(&tool, "format", "a = 1\n")),
        r#"invalid request: unknown tool "custom": want a real adapter tool"#
    );
}

fn buildifier_report(formatted: bool, valid: bool, warnings: &serde_json::Value) -> String {
    json!({"success": false, "files": [{
        "filename": scratch_path(SCRATCH_JSON, BUILDIFIER.file),
        "formatted": formatted,
        "valid": valid,
        "warnings": warnings,
    }]})
    .to_string()
}

fn docstring_warning(line: u32) -> serde_json::Value {
    json!([{
        "start": {"line": line, "column": 1i32},
        "end": {"line": line, "column": 2i32},
        "category": "module-docstring",
        "message": "The file has no module docstring.",
    }])
}

#[test]
fn buildifier_keeps_the_findings_of_its_capability() {
    for (capability, rule, message) in [
        (
            "lint",
            "module-docstring",
            "The file has no module docstring.",
        ),
        ("format", "", "file is not formatted"),
    ] {
        let result = diagnosed(
            tool_request(&BUILDIFIER, capability, "x = 1\n"),
            4,
            &buildifier_report(false, true, &docstring_warning(1)),
            "",
        )
        .unwrap();
        let found: Vec<(&str, &str)> = result
            .initial_diagnostics
            .iter()
            .map(|item| (item.rule_id.as_str(), item.message.as_str()))
            .collect();
        assert_eq!(found, [(rule, message)], "{capability}");
        if capability == "lint" {
            assert_eq!(result.initial_diagnostics[0].start_byte, Some(0));
        }
    }
}

#[test]
fn buildifier_reports_a_syntax_error_for_both_capabilities() {
    for capability in ["lint", "format"] {
        let result = diagnosed(
            tool_request(&BUILDIFIER, capability, "load(\n"),
            4,
            &buildifier_report(false, false, &json!([])),
            &format!(
                "{}:3:1: syntax error near unexpected token\n",
                staged(BUILDIFIER.file)
            ),
        )
        .unwrap();
        assert_eq!(result.initial_diagnostics.len(), 1, "{capability}");
        let finding = &result.initial_diagnostics[0];
        assert!(finding.message.contains("syntax error"), "{capability}");
        assert_eq!(finding.start_byte, Some(5), "{capability}");
    }
}

#[test]
fn buildifier_runs_from_the_directory_of_its_config() {
    let (_dir, root, request) = tool_request(&BUILDIFIER, "lint", "x = 1\n");
    stage_tool_files(
        &root,
        &request,
        BUILDIFIER.id,
        &[("cfg/.buildifier.json", "{}")],
    );
    edited(&request, |doc| {
        doc["tools"][BUILDIFIER.id]["config"] = json!("cfg/.buildifier.json");
    });
    let (_path, planned) = planned_from(&root, &request);
    assert_eq!(planned.stages[0].checks[0].command.cwd, "cfg");
}

#[test]
fn path_patterns_start_at_a_nested_config_and_else_at_the_workspace_root() {
    for (tool, capability) in [(FORTITUDE, "lint"), (TAPLO, "format"), (TAPLO, "lint")] {
        for (owner, wanted) in [("stages", "sub"), ("tools", "")] {
            let (_dir, root, request) = tool_request(&tool, capability, "");
            stage_tool_files(&root, &request, tool.id, &[("sub/config.toml", "")]);
            edited(&request, |doc| {
                let entry = if owner == "stages" {
                    &mut doc["stages"][0]
                } else {
                    &mut doc["tools"][tool.id]
                };
                entry["config"] = json!("sub/config.toml");
            });
            let (_path, planned) = planned_from(&root, &request);
            let stage = &planned.stages[0];
            let commands = stage
                .checks
                .iter()
                .map(|check| &check.command)
                .chain(stage.fix.iter().map(|fix| &fix.command));
            for command in commands {
                assert_eq!(command.cwd, wanted, "{} {capability} {owner}", tool.id);
            }
        }
    }
}

#[test]
fn a_stage_can_read_every_source_of_the_target() {
    for (tool, capability) in [
        (CFN_LINT, "lint"),
        (GERSEMI, "format"),
        (PSSCRIPTANALYZER, "format"),
        (PSSCRIPTANALYZER, "lint"),
        (TFLINT, "lint"),
        (YAMLLINT, "lint"),
    ] {
        let template = "AWSTemplateFormatVersion: \"2010-09-09\"\nResources: {}\n";
        let sources = [(tool.file, template), ("other/file", "")];
        let (_dir, root, request) = batched_request(&tool, capability, &sources);
        stage_tool_files(&root, &request, tool.id, &[("sub/config", "")]);
        edited(&request, |doc| {
            doc["stages"][0]["config"] = json!("sub/config");
            doc["stages"][0]["sources"] = json!([tool.file]);
        });
        let (_path, planned) = planned_from(&root, &request);
        let stage = &planned.stages[0];
        let staged: BTreeSet<&str> = stage
            .tool_files
            .iter()
            .map(|pair| pair.0.as_str())
            .collect();
        for (path, _) in sources {
            assert!(staged.contains(path), "{} {capability} {path}", tool.id);
        }
        assert_eq!(stage.files, [tool.file], "{} {capability}", tool.id);
    }
}

#[test]
fn output_a_tool_never_writes_fails_the_action() {
    let taplo = |text| tool_request(&TAPLO, "lint", text);
    let buildifier = || tool_request(&BUILDIFIER, "lint", "x = 1\n");
    for (made, code, stdout, stderr, message) in [
        (
            buildifier(),
            0,
            "[]".to_owned(),
            "",
            "invalid tool output for buildifier",
        ),
        (
            taplo("a = 1\n"),
            1,
            String::new(),
            "unexpected taplo output",
            "invalid tool output for taplo",
        ),
        (
            buildifier(),
            4,
            buildifier_report(true, true, &docstring_warning(99)),
            "",
            "unplaceable finding for buildifier",
        ),
    ] {
        let error = diagnosed(made, code, &stdout, stderr).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn taplo_lint_reports_a_syntax_block() {
    let block = format!(
        "error: invalid TOML\n  \u{250c}\u{2500} {}:2:5\n  \u{2502}  \n2 \u{2502}   b = \n  \u{2502} \u{256d}\u{2500}\u{2500}\u{2500}\u{2500}^\n  \u{2502} \u{2570}^ expected value\n",
        staged(TAPLO.file)
    );
    let result = diagnosed(tool_request(&TAPLO, "lint", "a = 1\nb = \n"), 1, "", &block).unwrap();
    let found: BTreeMap<&str, &str> = result
        .initial_diagnostics
        .iter()
        .map(|item| (item.tool_id.as_str(), item.path.as_str()))
        .collect();
    assert_eq!(result.initial_diagnostics.len(), 1);
    assert_eq!(found, BTreeMap::from([("taplo", TAPLO.file)]));
}
