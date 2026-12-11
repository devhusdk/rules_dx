use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;
use core::fmt::Write as _;

const TYPST_DIRTY: &str = "#let   x = 1\n";
const TYPST_CLEAN: &str = "#let x = 1\n";
const TYPST_ERRONEOUS: &str = "#let x = (erroneous\n";

fn typstyle_tool(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fake_check(
        env.iter().any(|entry| {
            let key = &entry.0;
            let value = &entry.1;
            key == "NO_COLOR" && value == "1"
        }),
        "typstyle runs without colour",
    )?;
    let write = argv.iter().any(|arg| arg == "-i");
    fake_check(
        write || argv.iter().any(|arg| arg == "--check"),
        "typstyle must check or write",
    )?;
    fake_check(!argv.iter().any(|arg| arg == "-q"), "-q hides the listing")?;
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut code = 0;
    for arg in argv
        .iter()
        .skip(1)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
    {
        let path = Path::new(arg);
        let shown = path
            .strip_prefix(cwd)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        let body = std::fs::read_to_string(path)?;
        if body.contains("erroneous") {
            writeln!(
                stderr,
                "warn: Failed to parse {shown}. The source is erroneous."
            )
            .map_err(io::Error::other)?;
        } else if body.contains("   ") {
            if write {
                std::fs::write(path, body.replace("   ", " "))?;
            } else {
                writeln!(stdout, "Would reformat: {shown}").map_err(io::Error::other)?;
                code = 1;
            }
        }
    }
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

fn typstyle_unknown_exit(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(7),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn typstyle_junk(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"all good\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn typstyle_check_reports_dirty_files_by_workspace_path() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let mut files = single("docs/a.typ", TYPST_DIRTY);
    let _unused_29 = files.insert("docs/b.typ".to_owned(), TYPST_CLEAN.to_owned());
    let findings = backend
        .diagnose("typstyle", "format", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "typstyle");
    assert_eq!(findings[0].path, "docs/a.typ");
    assert_eq!(
        backend
            .diagnose("typstyle", "format", &single("docs/b.typ", TYPST_CLEAN))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn typstyle_apply_rewrites_the_owned_file_and_the_recheck_is_clean() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let fixed = backend
        .apply_fix("typstyle", "docs/a.typ", TYPST_DIRTY, "format")
        .expect("fixed");
    assert_eq!(fixed, TYPST_CLEAN);
    assert_eq!(
        backend
            .diagnose("typstyle", "format", &single("docs/a.typ", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn typstyle_syntax_error_at_exit_zero_is_never_clean() {
    let backend = backend_for("typstyle", plain_tool(), typstyle_tool);
    let findings = backend
        .diagnose("typstyle", "format", &single("a.typ", TYPST_ERRONEOUS))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "a.typ");
    let kept = backend
        .apply_fix("typstyle", "a.typ", TYPST_ERRONEOUS, "format")
        .expect("fix round completes");
    assert_eq!(kept, TYPST_ERRONEOUS);
    let again = backend
        .diagnose("typstyle", "format", &single("a.typ", &kept))
        .expect("diagnosed");
    assert_eq!(again.len(), 1);
}

#[test]
fn typstyle_unknown_exit_and_junk_output_are_never_clean() {
    let spawns: [Spawn; 2] = [typstyle_unknown_exit, typstyle_junk];
    for tool in spawns {
        let backend = backend_for("typstyle", plain_tool(), tool);
        let _unused_30 = backend
            .diagnose("typstyle", "format", &single("a.typ", TYPST_CLEAN))
            .expect_err("malformed output is never clean");
    }
}
