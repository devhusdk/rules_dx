use super::super::real_fixtures::*;
use super::super::*;
use core::fmt::Write as _;

const NIXFMT_CLEAN: &str = "{ a = 1; }\n";

const TOPIARY_CLEAN: &str = "let x = 1\n";

fn fake_nixfmt(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let check = argv.iter().any(|arg| arg == "--check");
    let mut stderr = String::new();
    for file in argv.iter().skip(1).filter(|arg| *arg != "--check") {
        let name = file.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            write!(stderr, "{name}:1:7:\n  |\n1 | {{ a = ; }}\n  |       ^^^^\nunexpected \";\"\nexpecting expression\n\n").map_err(io::Error::other)?;
        } else if text != NIXFMT_CLEAN {
            if check {
                writeln!(stderr, "{name}: not formatted").map_err(io::Error::other)?;
            } else {
                std::fs::write(file, NIXFMT_CLEAN)?;
            }
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!stderr.is_empty())),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    })
}

fn fake_topiary(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let write = argv.iter().any(|arg| arg == "--write");
    let mut dirty = String::new();
    let mut stderr = String::new();
    for file in argv.iter().skip(1).filter(|arg| *arg != "--write") {
        let name = file.to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file)?;
        if text.contains("BROKEN") {
            writeln!(stderr, "{name}:1:5: syntax error").map_err(io::Error::other)?;
        } else if text != TOPIARY_CLEAN {
            if write {
                std::fs::write(file, TOPIARY_CLEAN)?;
            } else {
                writeln!(dirty, "{name}").map_err(io::Error::other)?;
            }
        }
    }
    let code = if stderr.is_empty() {
        i32::from(!dirty.is_empty())
    } else {
        2
    };
    Ok(ChildOutput {
        code: Some(code),
        stdout: dirty.into_bytes(),
        stderr: stderr.into_bytes(),
    })
}

#[test]
fn topiary_reports_a_dirty_file_and_fix_rewrites_it() {
    let backend = backend_for("topiary", plain_tool(), fake_topiary);
    let findings = backend
        .diagnose("topiary", "format", &single("a.ml", "let   x=1\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "topiary");
    assert_eq!(findings[0].path, "a.ml");
    assert_eq!(
        backend
            .diagnose("topiary", "format", &single("a.mli", TOPIARY_CLEAN))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("topiary", "a.ml", "let   x=1\n", "format")
        .expect("fixed");
    assert_eq!(fixed, TOPIARY_CLEAN);
}

#[test]
fn topiary_syntax_error_is_an_error_not_a_clean_run() {
    let backend = backend_for("topiary", plain_tool(), fake_topiary);
    let _unused_31 = backend
        .diagnose("topiary", "format", &single("a.ml", "BROKEN\n"))
        .expect_err("diagnosis is an error");
}

#[test]
fn nixfmt_reports_a_dirty_file_and_fix_rewrites_it() {
    let backend = backend_for("nixfmt", plain_tool(), fake_nixfmt);
    let findings = backend
        .diagnose("nixfmt", "format", &single("a.nix", "{a=1;}\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "nixfmt");
    assert_eq!(findings[0].path, "a.nix");
    assert_eq!(
        backend
            .diagnose("nixfmt", "format", &single("a.nix", NIXFMT_CLEAN))
            .expect("diagnosed"),
        []
    );
    let fixed = backend
        .apply_fix("nixfmt", "a.nix", "{a=1;}\n", "format")
        .expect("fixed");
    assert_eq!(fixed, NIXFMT_CLEAN);
    assert_eq!(
        backend
            .diagnose("nixfmt", "format", &single("a.nix", &fixed))
            .expect("diagnosed"),
        []
    );
}

#[test]
fn nixfmt_syntax_error_is_reported_and_a_fix_leaves_it_unchanged() {
    let backend = backend_for("nixfmt", plain_tool(), fake_nixfmt);
    let findings = backend
        .diagnose("nixfmt", "format", &single("b.nix", "BROKEN\n"))
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path, "b.nix");
    assert_eq!(
        backend
            .apply_fix("nixfmt", "b.nix", "BROKEN\n", "format")
            .expect("kept"),
        "BROKEN\n"
    );
}
