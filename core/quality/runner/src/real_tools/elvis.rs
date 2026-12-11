use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const ELVIS_DIRTY: &str = "-module(a).\nf() -> io:format(\"x\").\n";

fn elvis_report(argv: &[OsString], cwd: &Path, config_tail: &str) -> io::Result<ChildOutput> {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("elvis always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        config.is_file(),
        &format!("the elvis config is staged: {config:?}"),
    )?;
    fake_check(
        argv[at + 2..at + 5]
            == [
                OsString::from("--output-format"),
                OsString::from("parsable"),
                OsString::from("rock"),
            ],
        "elvis must request parsable output",
    )?;
    let file = PathBuf::from(&argv[argv.len() - 1]);
    fake_check(
        file.is_relative(),
        &format!("elvis globs match cwd-relative paths: {file:?}"),
    )?;
    let text = std::fs::read_to_string(cwd.join(&file))?;
    if !text.contains("io:format") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!(
            "{}:2:no_debug_call:At line 2, column 6, an unexpected debug call to 'io:format/1' was found.\n",
            file.display()
        )
        .into_bytes(),
        stderr: b"Elvis: linting failed\n".to_vec(),
    })
}

fn elvis_defaults(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("elvis defaults got no --config"))?;
    let staged = std::fs::read_to_string(&argv[at + 1])?;
    fake_check(staged.contains("\"**/*.erl\""), &staged)?;
    elvis_report(argv, cwd, "cfg/elvis.config")
}

fn elvis_bound(
    argv: &[OsString],
    cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    elvis_report(argv, cwd, "cfg/elvis.config")
}

#[test]
fn elvis_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "elvis",
        bound_tool(
            "cfg/elvis.config",
            b"[{config, [#{files => [\"**/*.erl\"], ruleset => erl_files}]}].\n",
        ),
        elvis_defaults,
    );
    let findings = backend
        .diagnose("elvis", "lint", &single("lib/src/sub/a.erl", ELVIS_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "elvis");
    assert_eq!(findings[0].rule_id, "no_debug_call");
    assert_eq!(findings[0].path, "lib/src/sub/a.erl");
    assert_eq!(
        backend
            .diagnose("elvis", "lint", &single("lib/src/a.erl", "-module(a).\n"))
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("elvis", "lib/src/a.erl", ELVIS_DIRTY, "lint")
            .expect("check-only"),
        ELVIS_DIRTY
    );
}

#[test]
fn elvis_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/elvis.config".to_owned()),
        tool_files: vec![(
            "cfg/elvis.config".to_owned(),
            b"[{config, [#{files => [\"**/*.erl\"], ruleset => erl_files}]}].\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("elvis", tool, elvis_bound);
    let findings = backend
        .diagnose("elvis", "lint", &single("src/a.erl", ELVIS_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "src/a.erl");
}
