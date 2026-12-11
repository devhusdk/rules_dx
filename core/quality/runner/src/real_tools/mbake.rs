use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

fn mbake_run(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    config_tail: &str,
    config_bytes: &[u8],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches mbake"),
        )?;
    }
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "NO_COLOR" && value == "1"
        }),
        "mbake must run with NO_COLOR=1",
    )?;
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "TERM" && value == "dumb"
        }),
        "mbake must run with TERM=dumb",
    )?;
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "COLUMNS" && value == "100000"
        }),
        "mbake must run with COLUMNS=100000",
    )?;
    fake_check(argv[1] == "format", "mbake must run format")?;
    let flags: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for banned in ["--validate", "--diff", "update"] {
        fake_check(
            !flags.iter().any(|arg| arg == banned),
            &format!("{banned} is never passed"),
        )?;
    }
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .ok_or_else(|| io::Error::other("mbake always gets --config"))?;
    let config = PathBuf::from(&argv[at + 1]);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        std::fs::read(&config)? == config_bytes,
        "mbake config was not staged",
    )?;
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file)?;
    if !flags.iter().any(|arg| arg == "--check") {
        std::fs::write(&file, text.replace("BAD", "GOOD"))?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: format!("Formatted: {file}\n").into_bytes(),
            stderr: Vec::new(),
        });
    }
    if !text.contains("BAD") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: b"\nSummary: Processed 1 files\n".to_vec(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!("Would reformat: {file}\n\nSummary: Processed 1 files\n").into_bytes(),
        stderr: Vec::new(),
    })
}

fn mbake_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    mbake_run(
        argv,
        env,
        "cfg/.bake.toml",
        b"[formatter]\nensure_final_newline = true\n",
    )
}

fn mbake_config_error(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"Error: Configuration file not found at /x/.bake.toml.\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn mbake_check_never_writes_fix_rewrites_and_a_recheck_is_clean() {
    let backend = backend_for(
        "mbake",
        bound_tool(
            "cfg/.bake.toml",
            b"[formatter]\nensure_final_newline = true\n",
        ),
        mbake_defaults,
    );
    let findings = backend
        .diagnose("mbake", "format", &single("Makefile", "BAD\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "mbake");
    assert_eq!(
        backend
            .diagnose("mbake", "format", &single("Makefile", "GOOD\n"))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("mbake", "Makefile", "BAD\n", "format")
        .expect("fixed");
    assert_eq!(fixed, "GOOD\n");
}

#[test]
fn mbake_failing_without_a_file_is_an_error_not_a_clean_run() {
    let backend = backend_for("mbake", plain_tool(), mbake_config_error);
    let _unused_3 = backend
        .diagnose("mbake", "format", &single("Makefile", "GOOD\n"))
        .unwrap_err();
}
