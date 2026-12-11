use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const HADOLINT_DIRTY: &str = concat!(
    "FROM ubuntu:24.04@sha256:",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
    "RUN curl -sSL https://example.com/a.tgz | tar xz\n",
);
const HADOLINT_UNPINNED: &str =
    "FROM ubuntu:24.04\nRUN curl -sSL https://example.com/a.tgz | tar xz\n";

fn hadolint_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("hadolint always gets --config");
    PathBuf::from(&argv[at + 1])
}

fn hadolint_report(argv: &[OsString], env: &[(OsString, OsString)]) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["XDG_CONFIG_HOME", "HADOLINT_IGNORE"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches hadolint"),
        )?;
    }
    let file = last_file(argv);
    fake_check(
        argv[argv.len() - 2] == "--",
        "hadolint argv must separate the file with --",
    )?;
    let dirty = std::fs::read_to_string(&file)?.contains("| tar");
    let stdout = if dirty {
        serde_json::json!([{
            "code": "DL4006",
            "column": 1,
            "file": file,
            "level": "warning",
            "line": 2,
            "message": "Set the SHELL option -o pipefail before RUN with a pipe in it.",
        }])
        .to_string()
    } else {
        "[]".to_owned()
    };
    Ok(ChildOutput {
        code: Some(i32::from(dirty)),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn hadolint_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = hadolint_config_arg(argv);
    fake_check(
        config.ends_with("cfg/.hadolint.yaml"),
        &format!("hadolint reads the bound config, got {config:?}"),
    )?;
    let staged = std::fs::read(&config)?;
    fake_check(staged.is_empty(), "default hadolint config is not empty")?;
    hadolint_report(argv, env)
}

fn hadolint_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let config = hadolint_config_arg(argv);
    fake_check(
        config.ends_with("cfg/.hadolint.yaml"),
        &format!("{config:?}"),
    )?;
    let staged = std::fs::read(&config)?;
    fake_check(
        staged == b"ignored:\n  - DL3008\n",
        "bound hadolint config was not staged",
    )?;
    hadolint_report(argv, env)
}

#[test]
fn hadolint_check_runs_with_the_bound_config_and_is_check_only() {
    let backend = backend_for(
        "hadolint",
        bound_tool("cfg/.hadolint.yaml", b""),
        hadolint_defaults,
    );
    let findings = backend
        .diagnose(
            "hadolint",
            "lint",
            &single("img/Dockerfile", HADOLINT_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "hadolint");
    assert_eq!(findings[0].rule_id, "DL4006");
    assert_eq!(findings[0].path, "img/Dockerfile");
    assert_eq!(
        backend
            .diagnose(
                "hadolint",
                "lint",
                &single(
                    "img/Dockerfile",
                    HADOLINT_DIRTY.lines().next().expect("FROM line")
                )
            )
            .expect("diagnosed"),
        []
    );
    assert_eq!(
        backend
            .apply_fix("hadolint", "img/Dockerfile", HADOLINT_DIRTY, "lint")
            .expect("check-only"),
        HADOLINT_DIRTY
    );
}

#[test]
fn hadolint_bound_config_reaches_the_tool() {
    let tool = RealTool {
        config_rel: Some("cfg/.hadolint.yaml".to_owned()),
        tool_files: vec![(
            "cfg/.hadolint.yaml".to_owned(),
            b"ignored:\n  - DL3008\n".to_vec(),
        )],
        ..plain_tool()
    };
    let backend = backend_for("hadolint", tool, hadolint_bound);
    let findings = backend
        .diagnose("hadolint", "lint", &single("Dockerfile", HADOLINT_DIRTY))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].rule_id, "DL4006");
}

#[test]
fn hadolint_runs_the_dockerfile_guard() {
    let tool = RealTool {
        config_rel: Some("cfg/.hadolint.yaml".to_owned()),
        tool_files: vec![(
            "cfg/.hadolint.yaml".to_owned(),
            b"ignored:\n  - DL3008\n".to_vec(),
        )],
        ..plain_tool()
    };
    let findings = backend_for("hadolint", tool, hadolint_bound)
        .diagnose("hadolint", "lint", &single("Dockerfile", HADOLINT_UNPINNED))
        .expect("diagnosed");
    let rules: Vec<&str> = findings.iter().map(|item| item.rule_id.as_str()).collect();
    assert_eq!(rules, ["DL4006", "guard/unpinned_image"], "{findings:?}");
    let guard = &findings[1];
    assert_eq!(guard.path, "Dockerfile");
    assert_eq!(
        guard.severity,
        quality_result::proto::Severity::Error as i32
    );
}
