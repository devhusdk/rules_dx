use super::must_not_spawn;
use crate::real::RealTool;
use crate::real::real_fixtures::{
    backend_for, delegated_tool, roslyn_exit_key, single, upstream_file,
};
use std::path::{Path, PathBuf};

const ROSLYN_CLEAN: &str =
    r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"csc"}},"results":[]}]}"#;

const ROSLYN_SOURCE: &str = "a\nb\nc\n";

const FSC_ERROR: &str = "/work/root/src/a.fs(2,1): error FS0001: boom\n";

const ERLC_SOURCE: &str = "-module(a).\n\n\n\n    f(X) -> ok.\n";

const ERLC_LOG: &str = "src/a.erl:5:9: Warning: variable 'X' is unused\n";

const ELIXIRC_SOURCE: &str = "defmodule A do\n  def f(x), do: :ok\nend\n";

const ELIXIRC_LOG: &str = "    warning: variable \"x\" is unused (if the variable is not meant to be used, prefix it with an underscore)\n    \u{2502}\n  2 \u{2502}   def f(x), do: :ok\n    \u{2502}         ~\n    \u{2502}\n    \u{2514}\u{2500} lib/a.ex:2:9: A.f/1\n";

#[test]
fn delegated_roslyn_fails_closed_without_the_csc_exit_status() {
    for exit in [None, Some("oops")] {
        let report = upstream_file("roslyn", ROSLYN_CLEAN);
        let mut tool = delegated_tool(report.path().to_path_buf());
        tool.tool_files = exit
            .map(|text| vec![(roslyn_exit_key(report.path()), text.as_bytes().to_vec())])
            .unwrap_or_default();
        let backend = backend_for("roslyn", tool, must_not_spawn);
        let error = backend
            .diagnose("roslyn", "lint", &single("src/a.cs", "x\n"))
            .expect_err("missing exit status");
        assert!(error.to_string().contains("csc exit status"), "{error}");
    }
}

#[test]
fn delegated_roslyn_reports_a_nonzero_exit_without_errors() {
    let report = upstream_file("roslyn", ROSLYN_CLEAN);
    let mut tool = delegated_tool(report.path().to_path_buf());
    tool.tool_files = vec![(roslyn_exit_key(report.path()), b"1\r\n".to_vec())];
    let backend = backend_for("roslyn", tool, must_not_spawn);
    let error = backend
        .diagnose("roslyn", "lint", &single("src/a.cs", "x\n"))
        .expect_err("incomplete");
    assert!(error.to_string().contains("csc exit 1"), "{error}");
}

fn roslyn_result(rule: &str, line: u32, message: &str) -> String {
    format!(
        r#"{{"ruleId":"{rule}","level":"warning","message":{{"text":"{message}"}},"locations":[{{"physicalLocation":{{"artifactLocation":{{"uri":"src/a.cs"}},"region":{{"startLine":{line},"startColumn":1,"endLine":{line},"endColumn":2}}}}}}]}}"#
    )
}

pub(super) fn roslyn_sarif(results: &[String]) -> String {
    format!(
        r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"csc"}}}},"results":[{}]}}]}}"#,
        results.join(",")
    )
}

pub(super) fn roslyn_pivots(scratch: &Path, pivots: &[(&str, &str, Option<&str>)]) -> RealTool {
    let mut tool = delegated_tool(PathBuf::new());
    tool.upstream_diagnostics.clear();
    tool.tool_files.clear();
    for &(tfm, sarif, exit) in pivots {
        let path = scratch.join(format!("{tfm}.sarif"));
        std::fs::write(&path, sarif).expect("write pivot SARIF");
        if let Some(text) = exit {
            tool.tool_files
                .push((format!("dx-roslyn/{tfm}/exit"), text.as_bytes().to_vec()));
        }
        tool.upstream_diagnostics.push(path);
    }
    tool
}

#[test]
fn delegated_roslyn_reports_a_finding_shared_by_every_framework_once() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let shared = roslyn_sarif(&[roslyn_result("CA1822", 1, "shared")]);
    let tool = roslyn_pivots(
        scratch.path(),
        &[
            ("net8.0", &shared, Some("0")),
            ("net10.0", &shared, Some("0")),
        ],
    );
    let findings = backend_for("roslyn", tool, must_not_spawn)
        .diagnose("roslyn", "lint", &single("src/a.cs", ROSLYN_SOURCE))
        .expect("merged findings");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].message, "shared");
}
#[test]
fn delegated_roslyn_marks_a_finding_with_the_frameworks_that_report_it() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let net8 = roslyn_sarif(&[
        roslyn_result("CA1822", 1, "shared"),
        roslyn_result("CA1822", 2, "only net8"),
    ]);
    let net10 = roslyn_sarif(&[roslyn_result("CA1822", 1, "shared")]);
    let tool = roslyn_pivots(
        scratch.path(),
        &[("net8.0", &net8, Some("0")), ("net10.0", &net10, Some("0"))],
    );
    let findings = backend_for("roslyn", tool, must_not_spawn)
        .diagnose("roslyn", "lint", &single("src/a.cs", ROSLYN_SOURCE))
        .expect("merged findings");
    let mut messages: Vec<&str> = findings
        .iter()
        .map(|found| found.message.as_str())
        .collect();
    messages.sort_unstable();
    assert_eq!(messages, ["only net8 [net8.0]", "shared"]);
}

#[test]
fn delegated_roslyn_fails_closed_without_a_framework_exit_status() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = roslyn_pivots(
        scratch.path(),
        &[
            ("net8.0", ROSLYN_CLEAN, Some("0")),
            ("net10.0", ROSLYN_CLEAN, None),
        ],
    );
    let error = backend_for("roslyn", tool, must_not_spawn)
        .diagnose("roslyn", "lint", &single("src/a.cs", ROSLYN_SOURCE))
        .expect_err("missing net10.0 exit status");
    assert!(
        error.to_string().contains("exit status for net10.0"),
        "{error}"
    );
}

#[test]
fn delegated_roslyn_clean_framework_never_hides_a_failed_one() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = roslyn_pivots(
        scratch.path(),
        &[
            ("net8.0", ROSLYN_CLEAN, Some("1")),
            ("net10.0", ROSLYN_CLEAN, Some("0")),
        ],
    );
    let error = backend_for("roslyn", tool, must_not_spawn)
        .diagnose("roslyn", "lint", &single("src/a.cs", ROSLYN_SOURCE))
        .expect_err("net8.0 csc failed");
    assert!(error.to_string().contains("csc exit 1"), "{error}");
}

#[test]
fn delegated_roslyn_fails_closed_on_one_malformed_framework_log() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = roslyn_pivots(
        scratch.path(),
        &[
            ("net8.0", "{<error", Some("0")),
            ("net10.0", ROSLYN_CLEAN, Some("0")),
        ],
    );
    let _unused = backend_for("roslyn", tool, must_not_spawn)
        .diagnose("roslyn", "lint", &single("src/a.cs", ROSLYN_SOURCE))
        .unwrap_err();
}
#[test]
fn delegated_csc_keeps_compiler_diagnostics_and_drops_analyzers() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let sarif = roslyn_sarif(&[
        roslyn_result("CS0029", 1, "cannot convert"),
        roslyn_result("CA1822", 2, "static"),
    ]);
    let tool = roslyn_pivots(scratch.path(), &[("net8.0", &sarif, Some("0"))]);
    let findings = backend_for("csc", tool, must_not_spawn)
        .diagnose("csc", "typecheck", &single("src/a.cs", ROSLYN_SOURCE))
        .expect("compiler findings");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].message, "cannot convert");
}

#[test]
fn delegated_csc_requires_the_exit_status() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let sarif = roslyn_sarif(&[]);
    let tool = roslyn_pivots(scratch.path(), &[("net8.0", &sarif, None)]);
    let error = backend_for("csc", tool, must_not_spawn)
        .diagnose("csc", "typecheck", &single("src/a.cs", ROSLYN_SOURCE))
        .expect_err("missing exit");
    assert!(error.to_string().contains("csc"), "{error}");
}

fn fsc_pivots(scratch: &Path, pivots: &[(&str, &str, Option<&str>)]) -> RealTool {
    let mut tool = delegated_tool(PathBuf::new());
    tool.upstream_diagnostics.clear();
    tool.tool_files.clear();
    for &(tfm, log, exit) in pivots {
        let path = scratch.join(format!("{tfm}.log"));
        std::fs::write(&path, log).expect("write fsc log");
        if let Some(text) = exit {
            tool.tool_files
                .push((format!("dx-fsc/{tfm}/exit"), text.as_bytes().to_vec()));
        }
        tool.upstream_diagnostics.push(path);
    }
    tool
}

#[test]
fn delegated_fsc_reports_errors_reanchored_to_the_staged_source() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = fsc_pivots(scratch.path(), &[("net10.0", FSC_ERROR, Some("1"))]);
    let findings = backend_for("fsc", tool, must_not_spawn)
        .diagnose("fsc", "typecheck", &single("src/a.fs", ROSLYN_SOURCE))
        .expect("compiler findings");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].rule_id, "FS0001");
    assert!(findings[0].path.ends_with("src/a.fs"), "{:?}", findings[0]);
}

#[test]
fn delegated_fsc_requires_the_exit_status() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = fsc_pivots(scratch.path(), &[("net10.0", "", None)]);
    let error = backend_for("fsc", tool, must_not_spawn)
        .diagnose("fsc", "typecheck", &single("src/a.fs", ROSLYN_SOURCE))
        .expect_err("missing exit");
    assert!(error.to_string().contains("fsc exit status"), "{error}");
}

#[test]
fn delegated_fsc_merges_frameworks_and_fails_on_a_silent_failure() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let tool = fsc_pivots(
        scratch.path(),
        &[
            ("net8.0", FSC_ERROR, Some("1")),
            ("net10.0", FSC_ERROR, Some("1")),
        ],
    );
    let findings = backend_for("fsc", tool, must_not_spawn)
        .diagnose("fsc", "typecheck", &single("src/a.fs", ROSLYN_SOURCE))
        .expect("merged");
    assert_eq!(findings.len(), 1, "{findings:?}");
    let silent = fsc_pivots(
        scratch.path(),
        &[("net8.0", FSC_ERROR, Some("1")), ("net10.0", "", Some("1"))],
    );
    let _unused = backend_for("fsc", silent, must_not_spawn)
        .diagnose("fsc", "typecheck", &single("src/a.fs", ROSLYN_SOURCE))
        .unwrap_err();
}

#[test]
fn delegated_erlc_reports_warnings_reanchored_to_the_staged_source() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("beam_files.log");
    std::fs::write(&log, ERLC_LOG).expect("write erlc log");
    let mut tool = delegated_tool(log);
    tool.tool_files.clear();
    tool.tool_files
        .push(("dx-erlc/beam_files/exit".to_owned(), b"0".to_vec()));
    let findings = backend_for("erlc", tool, must_not_spawn)
        .diagnose("erlc", "typecheck", &single("src/a.erl", ERLC_SOURCE))
        .expect("compiler findings");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].message, "variable 'X' is unused");
    assert!(findings[0].path.ends_with("src/a.erl"), "{:?}", findings[0]);
}

#[test]
fn delegated_erlc_requires_the_exit_status() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("beam_files.log");
    std::fs::write(&log, ERLC_LOG).expect("write erlc log");
    let mut tool = delegated_tool(log);
    tool.tool_files.clear();
    let error = backend_for("erlc", tool, must_not_spawn)
        .diagnose("erlc", "typecheck", &single("src/a.erl", ERLC_SOURCE))
        .expect_err("missing exit");
    assert!(error.to_string().contains("erlc exit status"), "{error}");
}

#[test]
fn delegated_elixirc_reports_warnings_reanchored_to_the_staged_source() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("beam_files.log");
    std::fs::write(&log, ELIXIRC_LOG).expect("write elixirc log");
    let mut tool = delegated_tool(log);
    tool.tool_files.clear();
    tool.tool_files
        .push(("dx-elixirc/beam_files/exit".to_owned(), b"0".to_vec()));
    let findings = backend_for("elixirc", tool, must_not_spawn)
        .diagnose("elixirc", "typecheck", &single("lib/a.ex", ELIXIRC_SOURCE))
        .expect("compiler findings");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert!(findings[0].message.starts_with("variable \"x\" is unused"));
    assert!(findings[0].path.ends_with("lib/a.ex"), "{:?}", findings[0]);
}

#[test]
fn delegated_elixirc_requires_the_exit_status() {
    let scratch = dx_test_scratch::tempdir("dx-quality-");
    let log = scratch.path().join("beam_files.log");
    std::fs::write(&log, ELIXIRC_LOG).expect("write elixirc log");
    let mut tool = delegated_tool(log);
    tool.tool_files.clear();
    let error = backend_for("elixirc", tool, must_not_spawn)
        .diagnose("elixirc", "typecheck", &single("lib/a.ex", ELIXIRC_SOURCE))
        .expect_err("missing exit");
    assert!(error.to_string().contains("elixirc exit status"), "{error}");
}
