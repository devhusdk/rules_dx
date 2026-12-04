use super::*;
use quality_result::proto::Diagnostic;
use std::fs;

fn tombi_tool() -> RealTool {
    bound_tool("cfg/tombi.toml", b"[format.rules]\nindent-width = 2\n")
}

fn flag_value(argv: &[OsString], flag: &str) -> String {
    argv.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .unwrap_or_else(|| panic!("tombi passes {flag}"))
}

fn assert_tombi_env(cwd: &Path, env: &[(OsString, OsString)]) {
    assert_hermetic(env);
    let value = |key: &str| {
        env.iter()
            .find(|(known, _)| known == key)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| panic!("tombi gets {key}"))
    };
    assert_eq!(value("NO_COLOR"), OsString::from("1"));
    assert!(!value("TOMBI_CACHE_HOME").is_empty());
    assert!(
        cwd.join("tombi.toml").is_file(),
        "tombi runs from the bound config dir, got {}",
        cwd.display()
    );
}

fn tombi_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_tombi_env(cwd, env);
    assert!(
        argv.iter().any(|arg| arg == "--offline"),
        "tombi never fetches"
    );
    let file = last_file(argv);
    let text = fs::read_to_string(&file).expect("checked file is materialized");
    let command = argv[1].to_string_lossy().into_owned();
    let check = argv.iter().any(|arg| arg == "--check");
    if command == "format" && !check {
        fs::write(&file, "a = 1\n").expect("fix writes back");
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let entries = if command == "format" && text.contains("a=1") {
        serde_json::json!([{
            "path": file, "level": "error", "code": "not-formatted",
            "message": "File is not formatted", "range": null,
        }])
    } else if command == "lint" && text.contains("b = \n") {
        serde_json::json!([{
            "path": file, "level": "error", "code": "syntax/expected-value",
            "message": "expected value",
            "range": {"start": {"line": 2_i32, "column": 4_i32}, "end": {"line": 2_i32, "column": 5_i32}},
        }])
    } else {
        serde_json::json!([])
    };
    let dirty = entries.as_array().is_some_and(|list| !list.is_empty());
    fs::write(flag_value(argv, "--diagnostics-file"), entries.to_string()).expect("write report");
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn tombi_garbage(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_tombi_env(cwd, env);
    fs::write(flag_value(argv, "--diagnostics-file"), "not json").expect("write report");
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn tombi_no_report(
    _argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_tombi_env(cwd, env);
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"error: unexpected argument".to_vec(),
    })
}

#[test]
fn tombi_lint_reports_rule_findings_from_the_json_report() {
    let backend = backend_for("tombi", tombi_tool(), tombi_fake);
    let findings = backend
        .diagnose("tombi", "lint", &single("a.toml", "a = 1\nb = \n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "tombi");
    assert_eq!(findings[0].rule_id, "syntax/expected-value");
    assert_eq!(findings[0].message, "expected value");
    assert_eq!(findings[0].path, "a.toml");
    assert_eq!(findings[0].start_byte, Some(9));
    let clean = backend
        .diagnose("tombi", "lint", &single("a.toml", "a = 1\n"))
        .expect("clean");
    assert_eq!(clean, [] as [Diagnostic; 0]);
}

#[test]
fn tombi_format_reports_unformatted_files_and_fix_rewrites_them() {
    let backend = backend_for("tombi", tombi_tool(), tombi_fake);
    let findings = backend
        .diagnose("tombi", "format", &single("a.toml", "a=1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].message, "file is not formatted");
    let fixed = backend
        .apply_fix("tombi", "a.toml", "a=1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "a = 1\n");
}

#[test]
fn tombi_report_outside_the_grammar_fails_the_action() {
    let backend = backend_for("tombi", tombi_tool(), tombi_garbage);
    let err = backend
        .diagnose("tombi", "lint", &single("a.toml", "a = 1\n"))
        .expect_err("grammar fails");
    assert!(
        matches!(
            err,
            RunnerError::ToolOutput {
                tool_id: _,
                detail: _
            }
        ),
        "{err:?}"
    );
    let backend = backend_for("tombi", tombi_tool(), tombi_no_report);
    let err = backend
        .diagnose("tombi", "format", &single("a.toml", "a = 1\n"))
        .expect_err("a missing report fails");
    assert!(
        matches!(
            err,
            RunnerError::ToolExecution {
                tool_id: _,
                detail: _
            }
        ),
        "{err:?}"
    );
}
