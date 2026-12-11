use super::super::real_fixtures::*;
use super::super::*;
use super::common::*;
use super::shared::fake_check;

static TFLINT_SPAWNS: SpawnCount = SpawnCount::new();

fn tflint_arg<'a>(argv: &'a [OsString], prefix: &str) -> Vec<&'a str> {
    argv.iter()
        .filter_map(|arg| arg.to_str()?.strip_prefix(prefix))
        .collect()
}

fn tflint_fake(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let _unused_32 = TFLINT_SPAWNS.bump();
    assert_hermetic(env);
    let value = |key: &str| {
        env.iter()
            .find(|entry| {
                let known = &entry.0;
                known == key
            })
            .map(|entry| {
                let value = &entry.1;
                PathBuf::from(value)
            })
    };
    let plugins = value("TFLINT_PLUGIN_DIR")
        .ok_or_else(|| io::Error::other("TFLINT_PLUGIN_DIR is not pinned"))?;
    fake_check(value("HOME").is_none(), "HOME never reaches tflint")?;
    fake_check(plugins.is_dir(), "tflint plugin dir is missing")?;
    fake_check(
        std::fs::read_dir(&plugins)?.count() == 0,
        "tflint plugin dir is not empty",
    )?;
    fake_check(
        value("TFLINT_CONFIG_FILE").is_none(),
        "TFLINT_CONFIG_FILE leaked",
    )?;
    if cfg!(unix) {
        let tmp = value("TMPDIR").ok_or_else(|| io::Error::other("TMPDIR is not pinned"))?;
        fake_check(
            tmp.as_os_str().len() < 48,
            &format!("socket-safe TMPDIR, got {tmp:?}"),
        )?;
    }
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("tflint always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(
        config.ends_with("cfg/.tflint.hcl"),
        &format!("tflint reads the bound config, got {config:?}"),
    )?;
    let text = std::fs::read_to_string(&config)?;
    fake_check(
        text.contains("call_module_type = \"none\""),
        "tflint config lacks call_module_type",
    )?;
    fake_check(
        text.contains("preset  = \"recommended\""),
        "tflint config lacks the recommended preset",
    )?;
    for flag in ["--format=json", "--no-color", "--call-module-type=none"] {
        fake_check(
            argv.iter().any(|arg| arg == flag),
            &format!("{flag} is passed"),
        )?;
    }
    let dir = tflint_arg(argv, "--chdir=")[0].to_owned();
    let filters = tflint_arg(argv, "--filter=");
    let mut flagged = Vec::new();
    for name in &filters {
        if std::fs::read_to_string(cwd.join(&dir).join(name))?.contains("bad") {
            flagged.push(name);
        }
    }
    let issues: Vec<serde_json::Value> = flagged
        .into_iter()
        .map(|name| {
            serde_json::json!({
                "rule": {"name": "terraform_typed_variables", "severity": "warning", "link": ""},
                "message": "variable has no type",
                "range": {
                    "filename": format!("{dir}/{name}"),
                    "start": {"line": 1, "column": 1},
                    "end": {"line": 1, "column": 3},
                },
            })
        })
        .collect();
    let code = if issues.is_empty() { 0 } else { 2 };
    Ok(ChildOutput {
        code: Some(code),
        stdout: serde_json::json!({"issues": issues, "errors": []})
            .to_string()
            .into_bytes(),
        stderr: Vec::new(),
    })
}

#[test]
fn tflint_runs_once_per_directory_with_scratch_home_and_bound_config() {
    TFLINT_SPAWNS.reset();
    let backend = backend_for("tflint", bound_tool(
            "cfg/.tflint.hcl",
            b"config {\n  call_module_type = \"none\"\n}\n\nplugin \"terraform\" {\n  enabled = true\n  preset  = \"recommended\"\n}\n",
        ), tflint_fake);
    let mut files = BTreeMap::new();
    let _unused_33 = files.insert("infra/a/main.tf".to_owned(), "bad\n".to_owned());
    let _unused_34 = files.insert("infra/a/vars.tf".to_owned(), "ok\n".to_owned());
    let _unused_35 = files.insert("infra/b/main.tf".to_owned(), "bad\n".to_owned());
    let findings = backend
        .diagnose("tflint", "lint", &files)
        .expect("diagnosed");
    assert_eq!(TFLINT_SPAWNS.get(), 2);
    let mut paths: Vec<&str> = findings.iter().map(|item| item.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["infra/a/main.tf", "infra/b/main.tf"]);
    assert_eq!(findings[0].tool_id, "tflint");
    assert_eq!(findings[0].rule_id, "terraform_typed_variables");
}

#[test]
fn tflint_is_check_only() {
    let backend = backend_for("tflint", plain_tool(), tflint_fake);
    assert_eq!(
        backend
            .apply_fix("tflint", "a/main.tf", "bad\n", "lint")
            .expect("check-only"),
        "bad\n"
    );
}

fn tflint_plugin_failure(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: br#"{"issues":[],"errors":[{"message":"Failed to initialize plugins; Plugin \"aws\" not found. Did you run \"tflint --init\"?","severity":"error"}]}"#.to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn tflint_plugin_failure_is_an_error_not_a_clean_run() {
    let backend = backend_for(
        "tflint",
        bound_tool("cfg/.tflint.hcl", b""),
        tflint_plugin_failure,
    );
    let err = backend
        .diagnose("tflint", "lint", &single("a/main.tf", "ok\n"))
        .expect_err("never clean");
    assert!(err.to_string().contains("tflint --init"), "{err}");
}

fn tflint_crash(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"ruleset plugin crashed\n".to_vec(),
    })
}

#[test]
fn a_tflint_failure_carries_its_own_stderr() {
    let backend = backend_for("tflint", bound_tool("cfg/.tflint.hcl", b""), tflint_crash);
    *backend.last_stderr.borrow_mut() = b"stderr of an earlier tool\n".to_vec();
    let err = backend
        .diagnose("tflint", "lint", &single("a/main.tf", "ok\n"))
        .expect_err("a crash is an error");
    let located = backend.located(err).to_string();
    assert!(located.contains("ruleset plugin crashed"), "{located}");
    assert!(!located.contains("earlier tool"), "{located}");
}
