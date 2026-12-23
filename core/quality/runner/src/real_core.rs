use super::real_fixtures::*;
use super::*;

pub(super) fn failing_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"syntax error".to_vec(),
    })
}

pub(super) fn no_spawn(
    _: &[OsString],
    _: &Path,
    _: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    panic!("delegated check must not spawn")
}
