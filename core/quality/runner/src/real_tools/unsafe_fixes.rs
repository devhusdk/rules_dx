use super::super::real_fixtures::*;
use super::super::*;
use super::ansible::ansible_fix_with_all;
use super::shared::fake_check;

pub(super) fn quiet_success() -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn has_arg(argv: &[OsString], flag: &str) -> bool {
    argv.iter().any(|arg| arg == flag)
}

fn fix_without_unsafe_flags(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    for flag in [
        "--unsafe-fixes",
        "--fix=all",
        "--unsafe",
        "--autocorrect-all",
    ] {
        fake_check(!has_arg(argv, flag), &format!("{argv:?}"))?;
    }
    quiet_success()
}

fn ruff_fix_with_unsafe_flag(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--unsafe-fixes"), &format!("{argv:?}"))?;
    quiet_success()
}

fn biome_fix_with_unsafe(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--write"), &format!("{argv:?}"))?;
    fake_check(has_arg(argv, "--unsafe"), &format!("{argv:?}"))?;
    quiet_success()
}

fn rubocop_fix_with_all(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    fake_check(has_arg(argv, "--autocorrect-all"), &format!("{argv:?}"))?;
    quiet_success()
}

#[test]
fn biome_and_rubocop_lint_fixes_are_unsafe_only_on_request() {
    let biome = || bound_tool("cfg/biome.json", b"{}");
    let _unused_63 = backend_for("biome", biome(), fix_without_unsafe_flags)
        .apply_fix("biome", "src/a.js", "let a = 1;\n", "lint")
        .expect("safe biome fix");
    let _unused_64 = backend_for("biome", biome(), biome_fix_with_unsafe)
        .with_unsafe_fixes(true)
        .apply_fix("biome", "src/a.js", "let a = 1;\n", "lint")
        .expect("unsafe biome fix");
    let _unused_65 = backend_for("rubocop", plain_tool(), fix_without_unsafe_flags)
        .apply_fix("rubocop", "a.rb", "x = 1\n", "lint")
        .expect("safe rubocop fix");
    let _unused_66 = backend_for("rubocop", plain_tool(), rubocop_fix_with_all)
        .with_unsafe_fixes(true)
        .apply_fix("rubocop", "a.rb", "x = 1\n", "lint")
        .expect("unsafe rubocop fix");
}

#[test]
fn unsafe_fixes_reach_the_fixers_only_on_request() {
    for tool_id in ["ruff", "ansible_lint"] {
        let backend = backend_for(tool_id, plain_tool(), fix_without_unsafe_flags);
        let _unused_67 = backend
            .apply_fix(tool_id, "a.py", "x = 1\n", "lint")
            .expect("safe fix");
    }
    let ruff = backend_for("ruff", plain_tool(), ruff_fix_with_unsafe_flag).with_unsafe_fixes(true);
    let _unused_68 = ruff
        .apply_fix("ruff", "a.py", "x = 1\n", "lint")
        .expect("unsafe ruff fix");
    let ansible =
        backend_for("ansible_lint", plain_tool(), ansible_fix_with_all).with_unsafe_fixes(true);
    let _unused_69 = ansible
        .apply_fix("ansible_lint", "site.yml", "---\n", "lint")
        .expect("unsafe ansible-lint fix");
}
