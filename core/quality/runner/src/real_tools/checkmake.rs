use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const CHECKMAKE_DIRTY: &str = "all:\n\t@true\n";

fn checkmake_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("checkmake always gets --config");
    PathBuf::from(&argv[at + 1])
}

fn checkmake_report(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    confirm_config: bool,
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches checkmake"),
        )?;
    }
    fake_check(
        argv[1..4] == ["--debug", "--output", "json"],
        "checkmake must request json output",
    )?;
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == "--",
        "checkmake argv must separate the file with --",
    )?;
    let dirty = std::fs::read_to_string(&file)?.contains("all:");
    let stdout = if dirty {
        serde_json::json!([{
            "rule": "minphony",
            "violation": "Required target \"all\" must be declared PHONY.",
            "file_name": file,
            "line_number": 1,
        }])
        .to_string()
    } else {
        String::new()
    };
    let stderr = if confirm_config {
        format!(
            "2026/10/28 00:00:00 Using configuration file: {:?}\n",
            checkmake_config_arg(argv)
        )
    } else {
        "2026/10/28 00:00:00 Unable to parse config file \"checkmake.ini\", running with defaults\n"
            .to_owned()
    };
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn checkmake_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = checkmake_config_arg(argv);
    fake_check(
        config.ends_with("cfg/checkmake.ini"),
        &format!("checkmake reads the bound config, got {config:?}"),
    )?;
    fake_check(
        std::fs::read(&config)?.is_empty(),
        "default checkmake config is not empty",
    )?;
    checkmake_report(argv, env, true)
}

fn checkmake_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = checkmake_config_arg(argv);
    fake_check(
        config.ends_with("cfg/checkmake.ini"),
        &format!("{config:?}"),
    )?;
    fake_check(
        std::fs::read(&config)? == b"[default]\n",
        "bound checkmake config was not staged",
    )?;
    checkmake_report(argv, env, true)
}

fn checkmake_ignores_config(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    checkmake_report(argv, env, false)
}

#[test]
fn checkmake_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "checkmake",
        bound_tool("cfg/checkmake.ini", b""),
        checkmake_defaults,
    );
    let findings = backend
        .diagnose("checkmake", "lint", &single("Makefile", CHECKMAKE_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "checkmake");
    assert_eq!(findings[0].rule_id, "minphony");
    assert_eq!(findings[0].path, "Makefile");
    assert_eq!(
        backend
            .diagnose("checkmake", "lint", &single("Makefile", "X = 1\n"))
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("checkmake", "Makefile", CHECKMAKE_DIRTY, "lint")
            .expect("check-only"),
        CHECKMAKE_DIRTY
    );
}

#[test]
fn checkmake_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/checkmake.ini".to_owned()),
        tool_files: vec![("cfg/checkmake.ini".to_owned(), b"[default]\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("checkmake", tool, checkmake_bound);
    let findings = backend
        .diagnose("checkmake", "lint", &single("Makefile", CHECKMAKE_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
}

#[test]
fn checkmake_config_fallback_is_an_error_not_a_clean_run() {
    let backend = backend_for("checkmake", plain_tool(), checkmake_ignores_config);
    let _unused_1 = backend
        .diagnose("checkmake", "lint", &single("Makefile", "X = 1\n"))
        .unwrap_err();
}
