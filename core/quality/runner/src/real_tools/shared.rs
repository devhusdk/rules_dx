use super::super::real_fixtures::*;
use super::super::*;

pub(super) fn fake_check(ok: bool, message: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

pub(super) type SpawnLog = std::sync::Mutex<Vec<(bool, PathBuf, usize)>>;

pub(super) fn file_args(argv: &[OsString], extension: &str) -> Vec<PathBuf> {
    argv.iter()
        .skip(1)
        .map(PathBuf::from)
        .filter(|path| path.extension().is_some_and(|ext| ext == extension) && path.is_file())
        .collect()
}

pub(super) fn trimmed(bytes: &[u8]) -> Vec<u8> {
    let mut fixed = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let trailing = line.ends_with(b"\n");
        let body = if trailing {
            &line[..line.len() - 1]
        } else {
            line
        };
        fixed.extend_from_slice(trim_end(body));
        if trailing {
            fixed.push(b'\n');
        }
    }
    fixed
}

pub(super) fn ok_output(code: i32, stdout: String) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

pub(super) fn read_text(path: &Path) -> String {
    use std::fs;
    fs::read_to_string(path).expect("ignore file")
}
