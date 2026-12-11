use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;
use core::fmt::Write as _;

#[test]
fn typos_lint_reports_and_fix_corrects() {
    let backend = backend_for("typos", plain_tool(), typos_behavior);
    let misspelled = format!("say {MISSPELLED} word\n");
    let findings = backend
        .diagnose("typos", "lint", &single("notes.txt", &misspelled))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "typos");
    assert_eq!(
        findings[0].message,
        format!("`{MISSPELLED}` should be `the`")
    );
    assert_eq!(findings[0].path, "notes.txt");
    assert_eq!(
        backend
            .diagnose("typos", "lint", &single("notes.txt", "say the word\n"))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("typos", "notes.txt", &misspelled, "lint")
        .expect("fixed");
    assert_eq!(fixed, "say the word\n");
}

fn lychee_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    let at = argv
        .iter()
        .position(|arg| arg == "--root-dir")
        .ok_or_else(|| io::Error::other("lychee got no --root-dir"))?;
    let root = argv[at + 1].to_string_lossy().replace('\\', "/");
    let mut broken = String::new();
    for file in &argv[at + 2..] {
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            let name = file.to_string_lossy().replace('\\', "/");
            let slashes = if root.starts_with('/') { "//" } else { "///" };
            write!(broken, "\"{name}\":[{{\"url\":\"file:{slashes}{root}/gone.md\",\"status\":{{\"text\":\"File not found\"}},\"span\":{{\"line\":2,\"column\":3}}}}]",
name = json_escape(&name), root = json_escape(&root)).map_err(io::Error::other)?;
        }
    }
    let code = if broken.is_empty() { 0 } else { 2 };
    Ok(ChildOutput {
        code: Some(code),
        stdout: format!("{{\"error_map\":{{{broken}}},\"timeout_map\":{{}}}}").into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn lychee_reports_broken_links_with_scratch_free_messages() {
    let backend = backend_for("lychee", plain_tool(), lychee_fake);
    let findings = backend
        .diagnose("lychee", "lint", &single("docs/a.md", "# a\nsee BROKEN\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "lychee");
    assert_eq!(findings[0].path, "docs/a.md");
    assert_eq!(findings[0].message, "gone.md: File not found");
    assert_eq!(
        backend
            .diagnose("lychee", "lint", &single("docs/a.md", "fine\n"))
            .expect("diagnosed"),
        []
    );
}

fn actionlint_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = argv
        .last()
        .ok_or_else(|| io::Error::other("checker got no file argument"))?;
    let text = std::fs::read_to_string(file)?;
    let name = file.to_string_lossy().replace('\\', "/");
    if text.contains("env.foo") {
        return Ok(ChildOutput {
            code: Some(1),
            stdout: format!(
                "[{{\"message\":\"property \\\"foo\\\" is not defined in object type {{}}\",\"filepath\":\"{name}\",\"line\":7,\"column\":14,\"kind\":\"expression\"}}]",
name = json_escape(&name)
            )
            .into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"null".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn actionlint_reports_an_undefined_context_property() {
    let backend = backend_for("actionlint", plain_tool(), actionlint_fake);
    let path = ".github/workflows/ci.yml";
    let findings = backend
        .diagnose("actionlint", "lint", &single(path, "name: ci\non: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - run: ${{ env.foo }}\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "actionlint");
    assert_eq!(findings[0].path, path);
    assert_eq!(findings[0].rule_id, "expression");
    assert!(
        findings[0]
            .message
            .contains("property \"foo\" is not defined in object type")
    );
    assert_eq!(
        backend
            .diagnose("actionlint", "lint", &single(path, "name: ci\n"))
            .expect("diagnosed"),
        []
    );
}

fn zizmor_fake(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    let file = argv
        .last()
        .ok_or_else(|| io::Error::other("checker got no file argument"))?;
    let text = std::fs::read_to_string(file)?;
    let name = file.to_string_lossy().replace('\\', "/");
    if text.contains("actions/checkout@v4") {
        return Ok(ChildOutput {
            code: Some(11),
            stdout: format!(
                "[{{\"ident\":\"unpinned-uses\",\"desc\":\"unpinned action reference\",\"url\":\"u\",\"determinations\":{{\"confidence\":\"High\",\"severity\":\"Medium\"}},\"locations\":[{{\"symbolic\":{{\"key\":{{\"Local\":{{\"prefix\":\"/w\",\"given_path\":\"{name}\"}}}},\"annotation\":\"a\",\"kind\":\"Primary\"}},\"concrete\":{{\"location\":{{\"start_point\":{{\"row\":6,\"column\":14}},\"end_point\":{{\"row\":6,\"column\":35}}}},\"feature\":\"f\",\"comments\":[]}}}}],\"ignored\":false}}]",
name = json_escape(&name)
            )
            .into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn zizmor_reports_an_unpinned_action() {
    let backend = backend_for("zizmor", plain_tool(), zizmor_fake);
    let path = ".github/workflows/ci.yml";
    let dirty = "name: ci\non: push\njobs:\n  a:\n    runs-on: x\n    steps:\n      - uses: actions/checkout@v4\n";
    let findings = backend
        .diagnose("zizmor", "lint", &single(path, dirty))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].tool_id, "zizmor");
    assert_eq!(findings[0].path, path);
    assert_eq!(findings[0].rule_id, "unpinned-uses");
    assert_eq!(
        backend
            .diagnose("zizmor", "lint", &single(path, "name: ci\n"))
            .expect("diagnosed"),
        []
    );
}

fn lychee_online_fake(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(
        !argv.iter().any(|arg| arg == "--offline"),
        &format!("{argv:?}"),
    )?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"{\"error_map\":{},\"timeout_map\":{}}".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn lychee_goes_online_when_the_request_sets_the_env() {
    let mut tool = plain_tool();
    tool.extra_env = vec![("DX_LINT_ONLINE".to_owned(), "1".to_owned())];
    let backend = backend_for("lychee", tool, lychee_online_fake);
    assert_eq!(
        backend
            .diagnose("lychee", "lint", &single("docs/a.md", "fine\n"))
            .expect("diagnosed"),
        []
    );
}
