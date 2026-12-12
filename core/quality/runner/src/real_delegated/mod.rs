mod analyzers;
mod compile_check;
mod dotnet_beam;
mod formatters;
mod jvm_go;

use crate::real::REAL_TOOLS;
use crate::real::real_fixtures::{
    assert_hermetic, assert_hermetic_scratch_home, backend_for, bound_tool, delegated_tool,
    gofumpt_tool, last_file, plain_tool, single, upstream_file,
};
use quality_commands::exec::ChildOutput;
use std::ffi::OsString;
use std::io;
use std::path::Path;

#[test]
fn delegated_diagnostics_fail_closed_when_missing_or_malformed() {
    for tool_id in [
        "clippy",
        "rustc",
        "roslyn",
        "csc",
        "fsc",
        "fsharplint",
        "qmllint",
        "govet",
        "gotype",
        "errcheck",
        "staticcheck",
        "clang_tidy",
        "rubocop",
        "shellcheck",
        "yamllint",
        "hadolint",
        "deadnix",
        "kubeconform",
        "checkmake",
    ] {
        let scratch = dx_test_scratch::tempdir("dx-quality-");
        let tool = delegated_tool(scratch.path().join("missing"));
        let backend = backend_for(tool_id, tool, must_not_spawn);
        let capability = if tool_id == "rustc" || tool_id == "gotype" {
            "typecheck"
        } else {
            "lint"
        };
        let error = backend
            .diagnose(tool_id, capability, &single("src/a.txt", "x\n"))
            .expect_err("missing diagnostics");
        assert!(
            error.to_string().contains("upstream diagnostics"),
            "{tool_id}: {error}"
        );
        let report = upstream_file(tool_id, "{<error malformed");
        let report_backend = backend_for(
            tool_id,
            delegated_tool(report.path().to_path_buf()),
            must_not_spawn,
        );
        assert!(
            report_backend
                .diagnose(tool_id, capability, &single("src/a.txt", "x\n"))
                .is_err(),
            "{tool_id}"
        );
    }
}

#[test]
fn delegated_findings_are_reanchored_to_the_staged_source() {
    for (tool_id, report) in [
        (
            "qmllint",
            r#"{"files":[{"filename":"src/a.scala","success":false,"warnings":[{"column":1,"id":"demo","line":1,"message":"finding","type":"warning"}]}],"revision":6}"#,
        ),
        (
            "roslyn",
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[{"ruleId":"CA1822","level":"warning","message":{"text":"finding"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.scala"},"region":{"startLine":1,"startColumn":1,"endLine":1,"endColumn":2}}}]}]}]}"#,
        ),
        ("shellcheck", "src/a.scala:1:1: warning: finding [SC2086]\n"),
        (
            "checkmake",
            r#"[{"rule":"minphony","violation":"finding","file_name":"src/a.scala","line_number":1}]"#,
        ),
        (
            "hadolint",
            r#"[{"code":"DL4006","column":1,"file":"src/a.scala","level":"warning","line":1,"message":"finding"}]"#,
        ),
        (
            "deadnix",
            r#"{"file":"src/a.scala","results":[{"column":1,"endColumn":2,"line":1,"message":"Unused let binding: finding"}]}"#,
        ),
        (
            "kubeconform",
            r#"{"resources":[{"filename":"src/a.scala","kind":"Pod","name":"a","version":"v1","status":"statusInvalid","msg":"finding","validationErrors":[{"path":"/spec","msg":"finding"}]}]}"#,
        ),
        (
            "yamllint",
            "src/a.scala:1:1: [warning] finding (trailing-spaces)\n",
        ),
        (
            "govet",
            r#"{"p":{"printf":[{"posn":"src/a.scala:1:1","message":"finding"}]}}"#,
        ),
        (
            "errcheck",
            r#"{"p":{"errcheck":[{"posn":"src/a.scala:1:1","message":"finding"}]}}"#,
        ),
        (
            "clang_tidy",
            "1 warning generated.\nsrc/a.scala:1:1: warning: finding [demo-check]\n  x\n  ^\nSuppressed 1 warnings (1 in non-user code).\n",
        ),
        (
            "staticcheck",
            r#"{"code":"S1000","severity":"warning","location":{"file":"src/a.scala","line":1,"column":1},"message":"finding"}"#,
        ),
        (
            "fsharplint",
            r#"{"path":"src/a.scala","startLine":1,"startColumn":1,"endLine":1,"endColumn":2,"rule":"Rule","message":"finding"}"#,
        ),
    ] {
        let upstream = upstream_file(tool_id, report);
        let backend = backend_for(
            tool_id,
            delegated_tool(upstream.path().to_path_buf()),
            must_not_spawn,
        );
        let findings = backend
            .diagnose(tool_id, "lint", &single("src/a.scala", "xx\n"))
            .expect("delegated finding");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].path, "src/a.scala");
    }
}

fn empty_report(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    empty_report_unchecked(argv, cwd)
}

fn empty_report_unchecked(argv: &[OsString], _cwd: &Path) -> io::Result<ChildOutput> {
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn empty_report_scratch_home(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic_scratch_home(env);
    empty_report_unchecked(argv, cwd)
}

pub(super) fn must_not_spawn(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(must_not_spawn_output(argv, env))
}

fn must_not_spawn_output(argv: &[OsString], env: &[(OsString, OsString)]) -> ChildOutput {
    assert_hermetic(env);
    panic!("delegated tool spawned: {argv:?}");
}

#[test]
fn staticcheck_reads_the_unitchecker_report_of_the_go_aspect() {
    let report = r#"{"p":{"S1000":[{"posn":"src/a.go:1:1","message":"finding"}]}}"#;
    let upstream = upstream_file("staticcheck", report);
    let backend = backend_for(
        "staticcheck",
        delegated_tool(upstream.path().to_path_buf()),
        must_not_spawn,
    );
    let findings = backend
        .diagnose("staticcheck", "lint", &single("src/a.go", "xx\n"))
        .expect("delegated finding");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "src/a.go");
}

#[test]
pub(super) fn every_real_tool_reaches_a_check_arm() {
    for &tool_id in REAL_TOOLS {
        let spawn = if matches!(tool_id, "bicep" | "latexindent") {
            empty_report_scratch_home
        } else {
            empty_report
        };
        let backend = backend_for(tool_id, plain_tool(), spawn);
        for capability in ["lint", "format"] {
            match backend.diagnose(tool_id, capability, &single("a.txt", "x\n")) {
                Ok(_) => {}
                Err(err) => assert!(
                    !err.to_string().contains("unsupported real tool"),
                    "{tool_id} fell through the dispatch: {err}"
                ),
            }
        }
    }
}

#[test]
pub(super) fn every_real_fix_tool_reaches_a_fix_round() {
    for tool_id in [
        "buf",
        "clang_format",
        "cue",
        "csharpier",
        "dart",
        "djlint",
        "docstrfmt",
        "erlfmt",
        "fantomas",
        "gersemi",
        "gofumpt",
        "jsonnetfmt",
        "julia_format",
        "latexindent",
        "mbake",
        "mix_format",
        "modfmt",
        "nixfmt",
        "ormolu",
        "opa",
        "perltidy",
        "pkl",
        "psscriptanalyzer",
        "qmlformat",
        "scalafmt",
        "shfmt",
        "stylua",
        "swift_format",
        "terraform",
        "topiary",
        "typstyle",
        "yamlfmt",
        "zig_fmt",
    ] {
        let tool = match tool_id {
            "gofumpt" => gofumpt_tool(),
            "scalafmt" => bound_tool(".scalafmt.conf", b""),
            "gersemi" => bound_tool(".gersemirc", b""),
            "docstrfmt" => bound_tool("docstrfmt.toml", b"[tool.docstrfmt]\n"),
            "mbake" => bound_tool(".bake.toml", b""),
            _ => plain_tool(),
        };
        let spawn = if tool_id == "latexindent" {
            empty_report_scratch_home
        } else {
            empty_report
        };
        let backend = backend_for(tool_id, tool, spawn);
        let fixed = backend
            .apply_fix(tool_id, "a.txt", "x\n", "format")
            .expect("fix round reaches the tool");
        assert_eq!(fixed, "x\n");
    }
}

#[test]
pub(super) fn delegated_tools_read_diagnostics_without_spawning() {
    for (tool_id, report) in [
        ("clang_tidy", ""),
        ("djlint", ""),
        ("errcheck", "{}"),
        ("fsharplint", ""),
        ("gotype", "{}"),
        ("govet", "{}"),
        ("keep_sorted", ""),
        (
            "qmllint",
            r#"{"files":[{"filename":"a.txt","success":true,"warnings":[]}],"revision":6}"#,
        ),
        (
            "roslyn",
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[]}]}"#,
        ),
        ("rubocop", r#"{"files":[{"path":"a.txt","offenses":[]}]}"#),
        ("shellcheck", ""),
        ("hadolint", "[]"),
        ("deadnix", ""),
        ("kubeconform", r#"{"resources":[]}"#),
        ("checkmake", ""),
        ("staticcheck", ""),
        ("yamllint", ""),
    ] {
        let upstream = upstream_file(tool_id, report);
        let tool = delegated_tool(upstream.path().to_path_buf());
        let backend = backend_for(tool_id, tool, must_not_spawn);
        let found = backend
            .diagnose(tool_id, "lint", &single("a.txt", "x\n"))
            .unwrap_or_else(|err| panic!("{tool_id}: {err}"));
        assert!(found.is_empty(), "{tool_id}");
    }
}
