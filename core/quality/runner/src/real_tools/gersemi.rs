use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const GERSEMI_DIRTY: &str = "BAD\n";

fn gersemi_config_arg(argv: &[OsString]) -> PathBuf {
    let at = argv
        .iter()
        .position(|arg| arg == "--config")
        .expect("gersemi always gets --config");
    PathBuf::from(&argv[at + 1])
}

fn gersemi_run(
    argv: &[OsString],
    env: &[(OsString, OsString)],
    config_tail: &str,
    config_bytes: &[u8],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    for key in ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        fake_check(
            env.iter()
                .all(|entry| !entry.0.to_string_lossy().eq_ignore_ascii_case(key)),
            &format!("{key} never reaches gersemi"),
        )?;
    }
    let config = gersemi_config_arg(argv);
    fake_check(config.ends_with(config_tail), &format!("{config:?}"))?;
    fake_check(
        std::fs::read(&config)? == config_bytes,
        "gersemi config was not staged",
    )?;
    let flags: Vec<String> = argv[1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for flag in ["--no-cache", "--no-color", "-w", "1", "--"] {
        fake_check(
            flags.iter().any(|arg| arg == flag),
            &format!("{flag} is always set"),
        )?;
    }
    fake_check(
        argv[argv.len() - 2] == "--",
        "gersemi argv must separate the file with --",
    )?;
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file)?;
    let dirty = text.contains("BAD");
    if flags.iter().any(|arg| arg == "-i") {
        fake_check(
            !flags.iter().any(|arg| arg == "--check"),
            "gersemi -i must not run --check",
        )?;
        std::fs::write(&file, text.replace("BAD", "GOOD"))?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    fake_check(
        flags.iter().any(|arg| arg == "--check"),
        "gersemi check must pass --check",
    )?;
    fake_check(
        flags.iter().any(|arg| arg == "--diff"),
        "gersemi check must pass --diff",
    )?;
    if !dirty {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!("--- {file}\n+++ {file}\n@@ -1 +1 @@\n-BAD\n+GOOD\n").into_bytes(),
        stderr: format!("{file} would be reformatted\n").into_bytes(),
    })
}

fn gersemi_defaults(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    gersemi_run(argv, env, "cfg/.gersemirc", b"")
}

fn gersemi_bound(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    gersemi_run(argv, env, "cfg/.gersemirc", b"indent: 2\n")
}

#[test]
fn gersemi_check_runs_with_the_bound_config_and_check_never_writes() {
    let backend = backend_for(
        "gersemi",
        bound_tool("cfg/.gersemirc", b""),
        gersemi_defaults,
    );
    let findings = backend
        .diagnose(
            "gersemi",
            "format",
            &single("CMakeLists.txt", GERSEMI_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "gersemi");
    assert_eq!(findings[0].path, "CMakeLists.txt");
    assert_eq!(
        backend
            .diagnose("gersemi", "format", &single("CMakeLists.txt", "GOOD\n"))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn gersemi_fix_rewrites_and_a_recheck_is_clean() {
    let backend = backend_for(
        "gersemi",
        bound_tool("cfg/.gersemirc", b""),
        gersemi_defaults,
    );
    let fixed = backend
        .apply_fix("gersemi", "CMakeLists.txt", GERSEMI_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, "GOOD\n");
    assert_eq!(
        backend
            .diagnose("gersemi", "format", &single("CMakeLists.txt", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn gersemi_bound_config_reaches_the_tool_on_check_and_fix() {
    let tool = RealTool {
        config_rel: Some("cfg/.gersemirc".to_owned()),
        tool_files: vec![("cfg/.gersemirc".to_owned(), b"indent: 2\n".to_vec())],
        ..plain_tool()
    };
    let backend = backend_for("gersemi", tool, gersemi_bound);
    let findings = backend
        .diagnose(
            "gersemi",
            "format",
            &single("CMakeLists.txt", GERSEMI_DIRTY),
        )
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        backend
            .apply_fix("gersemi", "CMakeLists.txt", GERSEMI_DIRTY, "format")
            .expect("fixed"),
        "GOOD\n"
    );
}

fn gersemi_exit_one_without_a_diff(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"[Errno 2] No such file or directory: '/x/.gersemirc'\n".to_vec(),
    })
}

#[test]
fn gersemi_failing_without_a_diff_is_an_error_not_a_clean_run() {
    let backend = backend_for("gersemi", plain_tool(), gersemi_exit_one_without_a_diff);
    let _unused_2 = backend
        .diagnose("gersemi", "format", &single("CMakeLists.txt", "GOOD\n"))
        .unwrap_err();
}
