use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

fn detekt_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let value = |flag: &str| {
        argv.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| pair[1].to_string_lossy().into_owned())
            .ok_or_else(|| io::Error::other(format!("detekt passes {flag}")))
    };
    let config = value("--config")?;
    fake_check(
        Path::new(&config).ends_with("cfg/detekt.yml"),
        &format!("detekt reads the bound config, got {config:?}"),
    )?;
    fake_check(Path::new(&config).is_file(), "bound config is materialized")?;
    let report = value("--report")?;
    let report = report
        .strip_prefix("xml:")
        .ok_or_else(|| io::Error::other("detekt report has no xml: prefix"))?;
    let input = value("--input")?;
    let unused = std::fs::read_to_string(&input)?.contains("private fun unused");
    let body = if unused {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"{input}\">\n\t<error line=\"2\" column=\"13\" severity=\"info\" message=\"Private function `unused` is unused.\" source=\"detekt.UnusedPrivateMember\" />\n</file>\n</checkstyle>\n"
        )
    } else {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n</checkstyle>\n"
            .to_owned()
    };
    std::fs::write(report, body)?;
    Ok(ChildOutput {
        code: Some(if unused { 2 } else { 0 }),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn detekt_reports_an_unused_private_function_as_warning() {
    let backend = backend_for("detekt", bound_tool("cfg/detekt.yml", b""), detekt_fake);
    let findings = backend
        .diagnose(
            "detekt",
            "lint",
            &single("src/A.kt", "package a\nprivate fun unused() {}\n"),
        )
        .expect("detekt diagnose");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "UnusedPrivateMember");
    assert_eq!(
        findings[0].severity,
        quality_result::proto::Severity::Warning as i32
    );
    let clean = backend
        .diagnose("detekt", "lint", &single("src/A.kt", "package a\n"))
        .expect("detekt clean");
    assert_eq!(clean, []);
}

fn credo_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let [_, flag, config_arg, ..] = argv else {
        return Err(io::Error::other("credo got too few arguments"));
    };
    fake_check(
        *flag == "--config-file",
        "credo must pass --config-file first",
    )?;
    let config = PathBuf::from(config_arg);
    fake_check(
        config.ends_with("cfg/.credo.exs"),
        &format!("credo reads the bound config, got {config:?}"),
    )?;
    let file = last_file(argv);
    fake_check(
        !Path::new(&file).is_absolute(),
        "credo gets cwd-relative paths",
    )?;
    let text = std::fs::read_to_string(cwd.join(&file))?;
    let (issues, invalid) = if text.contains("broken") {
        (
            String::new(),
            format!(
                r#"{{"path":"{file}","line":2,"column":8,"message":"missing terminator: )"}}"#,
                file = json_escape(&file)
            ),
        )
    } else if text.contains("IO.inspect") {
        (
            format!(
                r#"{{"category":"warning","check":"Credo.Check.Warning.IoInspect","column":3,"filename":"{file}","line_no":2,"message":"There should be no calls to `IO.inspect/1`."}}"#,
                file = json_escape(&file)
            ),
            String::new(),
        )
    } else {
        (String::new(), String::new())
    };
    let code = i32::from(!issues.is_empty() || !invalid.is_empty());
    Ok(ChildOutput {
        code: Some(code),
        stdout: format!(r#"{{"issues":[{issues}]}}"#).into_bytes(),
        stderr: format!("dx-credo: {{\"invalid\":[{invalid}]}}\n").into_bytes(),
    })
}

#[test]
fn credo_reports_findings_as_warnings_with_the_bound_config() {
    let backend = backend_for("credo", bound_tool("cfg/.credo.exs", b""), credo_fake);
    let findings = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "x\nIO.inspect(1)\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "lib/a.ex");
    assert_eq!(findings[0].rule_id, "credo/Warning.IoInspect");
    let clean = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "ok\n"))
        .expect("clean");
    assert_eq!(clean, []);
}

#[test]
fn credo_reports_a_file_it_could_not_parse() {
    let backend = backend_for("credo", bound_tool("cfg/.credo.exs", b""), credo_fake);
    let findings = backend
        .diagnose("credo", "lint", &single("lib/a.ex", "x\nbroken (\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "credo/syntax");
    assert_eq!(findings[0].message, "missing terminator: )");
}

#[test]
fn credo_lint_apply_leaves_bytes_unchanged() {
    let backend = backend_for("credo", plain_tool(), credo_fake);
    assert_eq!(
        backend
            .apply_fix("credo", "lib/a.ex", "IO.inspect(1)\n", "lint")
            .expect("check-only"),
        "IO.inspect(1)\n"
    );
}
