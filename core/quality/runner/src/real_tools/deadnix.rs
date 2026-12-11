use super::super::real_fixtures::*;
use super::super::*;
use super::shared::fake_check;

const DEADNIX_DIRTY: &str = "let\n  a = 1;\nin\n2\n";

fn deadnix_tool(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let at = argv
        .iter()
        .position(|arg| arg == "--")
        .ok_or_else(|| io::Error::other("deadnix ends its flags"))?;
    let files: Vec<String> = argv[at + 1..]
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    fake_check(!files.is_empty(), "deadnix got no files")?;
    let edit = argv.iter().any(|arg| arg == "--edit");
    let mut lines = Vec::new();
    for file in &files {
        let body = std::fs::read_to_string(file)?;
        if !body.contains("a = 1;") {
            continue;
        }
        if edit {
            std::fs::write(file, body.replace("  a = 1;\n", ""))?;
        } else {
            lines.push(
                serde_json::json!({
                    "file": file,
                    "results": [{"column": 3, "endColumn": 4, "line": 2, "message": "Unused let binding: a"}],
                })
                .to_string(),
            );
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!lines.is_empty())),
        stdout: lines.join("\n").into_bytes(),
        stderr: Vec::new(),
    })
}

fn deadnix_garbage(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"a.nix: unused binding\n".to_vec(),
        stderr: Vec::new(),
    })
}

#[test]
fn deadnix_reports_and_removes_dead_code() {
    let backend = backend_for("deadnix", plain_tool(), deadnix_tool);
    let mut files = single("a.nix", DEADNIX_DIRTY);
    let _unused_4 = files.insert("b.nix".to_owned(), "2\n".to_owned());
    let findings = backend
        .diagnose("deadnix", "lint", &files)
        .expect("diagnosed");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].tool_id, "deadnix");
    assert_eq!(findings[0].rule_id, "unused_let_binding");
    assert_eq!(findings[0].path, "a.nix");
    assert_eq!(
        backend
            .apply_fix("deadnix", "a.nix", DEADNIX_DIRTY, "lint")
            .expect("fixed"),
        "let\nin\n2\n"
    );
}

#[test]
fn deadnix_garbage_fails_the_action() {
    let backend = backend_for("deadnix", plain_tool(), deadnix_garbage);
    let _unused_5 = backend
        .diagnose("deadnix", "lint", &single("a.nix", DEADNIX_DIRTY))
        .expect_err("garbage is never clean");
}
