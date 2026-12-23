use super::real_fixtures::*;
use super::*;
use std::fs;

pub(super) fn rustfmt_hinted(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let config = argv
        .windows(2)
        .find(|pair| pair[0] == "--config-path")
        .map(|pair| pair[1].clone())
        .expect("rustfmt passes --config-path");
    if !config.to_string_lossy().ends_with("hint.toml") {
        return Err(io::Error::other("hinted config reaches the tool"));
    }
    if !Path::new(&config).is_file() {
        return Err(io::Error::other("hinted config is materialized"));
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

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

pub(super) fn deleting_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fs::remove_file(last_file(argv))?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn binary_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    fs::write(last_file(argv), b"\xff")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn no_spawn(
    _: &[OsString],
    _: &Path,
    _: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    panic!("delegated check must not spawn")
}
