use super::super::real_core::*;
use super::super::real_fixtures::*;
use super::super::*;
use quality_adapter::parsers::buildifier::parse_buildifier;
use quality_parsers_markup::eslint::parse_eslint;
use quality_parsers_scripting::ruff::parse_ruff;

#[test]
fn escaping_paths_fail_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), roundtrip_rustfmt);
    let err = backend
        .diagnose("rustfmt", "format", &single("../evil.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    let fix_err = backend
        .apply_fix("rustfmt", "../evil.rs", "x\n", "format")
        .expect_err("escape fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn escaping_tool_files_fail_the_action() {
    let tool = RealTool {
        tool_files: vec![("../evil".to_owned(), b"".to_vec())],
        edition: Some("2021".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("rustfmt", tool, roundtrip_rustfmt);
    let err = backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("materialize"));
}

#[test]
fn unusable_scratch_parent_fails_the_action() {
    let backend = RealBackend {
        tools: BTreeMap::from([("rustfmt".to_owned(), rustfmt_tool())]),
        scratch_parent: PathBuf::from("/nonexistent-dx-scratch-parent"),
        scratch_roots: RefCell::default(),
        replay: None,
        spawn: roundtrip_rustfmt,
        applied_clippy: RefCell::default(),
        argv_limit: commands::windows_argv_limit,
        shard: String::new(),
        unsafe_fixes: false,
        last_stderr: RefCell::default(),
    };
    let err = backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("scratch fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("scratch"));
    let fix_err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("scratch fails");
    assert!(matches!(fix_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn escaping_configs_fail_the_action() {
    let tool = RealTool {
        config_rel: Some("../evil.toml".to_owned()),
        ..plain_tool()
    };
    let backend = backend_for("taplo", tool, taplo_either);
    let err = backend
        .diagnose("taplo", "lint", &single("a.toml", "a = 1\n"))
        .expect_err("escape fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("scratch config"));
    let hinted_tool = RealTool {
        config_rel: Some("../evil.toml".to_owned()),
        edition: Some("2021".to_owned()),
        ..plain_tool()
    };
    let hinted_backend = backend_for("rustfmt", hinted_tool, rustfmt_hinted);
    let hinted_err = hinted_backend
        .diagnose("rustfmt", "format", &single("src/main.rs", "x\n"))
        .expect_err("escape fails");
    assert!(matches!(hinted_err, RunnerError::ToolExecution { .. }));
}

#[test]
fn unexpected_rustfmt_fix_failure_surfaces_status_and_stderr() {
    let backend = backend_for("rustfmt", rustfmt_tool(), failing_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x  \n", "format")
        .expect_err("rustfmt failure surfaces");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(
        err.to_string()
            .ends_with("rustfmt failed with exit 1: syntax error"),
        "{err}"
    );
}

#[test]
fn fix_without_output_file_fails_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), deleting_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("re-read fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("re-read"));
}

#[test]
fn non_utf8_fix_fails_the_action() {
    let backend = backend_for("rustfmt", rustfmt_tool(), binary_fix);
    let err = backend
        .apply_fix("rustfmt", "src/main.rs", "x\n", "format")
        .expect_err("encoding fails");
    assert!(matches!(err, RunnerError::ToolOutput { .. }));
}

fn rubocop_crash(
    _argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"1 error occurred:\nAn error occurred while Style/Foo cop was inspecting a.rb.\n"
            .to_vec(),
    })
}

#[test]
fn rubocop_fix_fails_on_a_cop_crash_despite_exit_one() {
    let backend = backend_for("rubocop", plain_tool(), rubocop_crash);
    let err = backend
        .apply_fix("rubocop", "a.rb", "x = 1\n", "format")
        .expect_err("crash fails the fix");
    assert!(matches!(err, RunnerError::ToolExecution { .. }), "{err}");
    assert!(err.to_string().contains("cop crashed"), "{err}");
}

fn buildifier_fix_ok(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    std::fs::write(last_file(argv), "fixed\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn taplo_fix_ok(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    std::fs::write(last_file(argv), "a = 1\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn check_ok_fix_missing(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    if argv.iter().any(|arg| arg == "--check") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "fix binary gone"))
}

fn check_ok_fix_poisons(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    if argv.iter().any(|arg| arg == "--check") {
        let bytes = std::fs::read(&file)?;
        if bytes == b"POISON\n" {
            return Err(io::Error::other("poisoned terminal"));
        }
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    std::fs::write(&file, b"POISON\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

#[test]
fn buildifier_fix_rewrites_the_file() {
    let backend = backend_for("buildifier", plain_tool(), buildifier_fix_ok);
    let fixed = backend
        .apply_fix("buildifier", "a.bzl", "x = 1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "fixed\n");
}

#[test]
fn taplo_fix_rewrites_the_file() {
    let backend = backend_for("taplo", plain_tool(), taplo_fix_ok);
    let fixed = backend
        .apply_fix("taplo", "a.toml", "a=1\n", "lint")
        .expect("fixed");
    assert_eq!(fixed, "a = 1\n");
}

#[test]
fn fix_failure_aborts_real_convergence() {
    let backend = backend_for("rustfmt", rustfmt_tool(), check_ok_fix_missing);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x  \n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("fix fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn check_spawn_failure_aborts_initial_diagnose() {
    let backend = backend_for("rustfmt", rustfmt_tool(), missing_spawn);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x\n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("check spawn fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn terminal_check_failure_aborts_the_pipeline() {
    let backend = backend_for("rustfmt", rustfmt_tool(), check_ok_fix_poisons);
    let stages = vec![stage("rustfmt", &["rust"], &["src/main.rs"])];
    let files = vec![file("src/main.rs", "x\n")];
    let err = run_real_pipeline("//core/quality:test", "format", &stages, &files, &backend)
        .expect_err("terminal check fails");
    assert!(matches!(err, RunnerError::ToolExecution { .. }));
    assert!(err.to_string().contains("spawn"));
}

#[test]
fn reanchor_reports_unstaged_file_without_panicking() {
    let pairs = vec![("a.py".to_owned(), PathBuf::from("/scratch/a.py"))];
    let err = reanchor("ty", &pairs, "b.py").expect_err("unknown path fails");
    assert!(matches!(err, RunnerError::UnplaceableFinding { .. }));
}

#[test]
fn json_reporting_fixtures_escape_a_path_that_names_a_backslash() {
    let dir = dx_test_scratch::scratch("dx-backslash-").expect("claim backslash fixture");
    let file = dir.path().join("a\\b.py");
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).expect("claim backslash fixture parent");
    }
    std::fs::write(&file, "import os\nlet unusedVar = 1;\n").expect("write backslash fixture");
    let absolute = file.to_string_lossy().into_owned();
    let ambient: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let env = exec::hermetic_env(dir.path(), &[], &ambient);
    let path = file.as_os_str().to_owned();
    let buildifier_argv = [OsString::from("buildifier"), path.clone()];
    let eslint_argv = [
        OsString::from("eslint"),
        OsString::from("-f"),
        OsString::from("json"),
        OsString::from("-c"),
        path.clone(),
        path.clone(),
    ];
    let ruff_argv = [OsString::from("ruff"), path];

    let eslint = roundtrip_eslint(&eslint_argv, dir.path(), &env).expect("eslint fixture runs");
    let buildifier =
        buildifier_plain(&buildifier_argv, dir.path(), &env).expect("buildifier fixture runs");
    let ruff = ruff_behavior(&ruff_argv).expect("ruff fixture runs");

    let reports = [
        (
            "eslint",
            parse_eslint(&eslint.stdout, Some(1), &[absolute.as_str()]),
            absolute.as_str(),
        ),
        (
            "buildifier",
            parse_buildifier(&buildifier.stdout, &[], &[absolute.as_str()]),
            absolute.as_str(),
        ),
        (
            "ruff",
            parse_ruff(&ruff.stdout, Some(1), &[absolute.as_str()], &[]),
            absolute.as_str(),
        ),
    ];
    for (tool, parsed, want) in reports {
        let findings =
            parsed.unwrap_or_else(|err| panic!("{tool} fixture wrote unparseable JSON: {err}"));
        assert_eq!(findings[0].file, want, "{tool} lost the path");
    }
}
