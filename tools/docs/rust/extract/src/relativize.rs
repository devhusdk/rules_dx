//! Runs a command, then removes the working directory from the JSON strings it wrote.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::Command;

const EXIT_USAGE: i32 = 2;

fn json_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn needles(cwd: &str, windows: bool) -> Vec<Vec<u8>> {
    let escaped = json_escape(cwd);
    let mut found = vec![format!("\"{escaped}/")];
    if windows {
        found.push(format!("\"{escaped}\\\\"));
    }
    found.into_iter().map(String::into_bytes).collect()
}

fn replace_all(haystack: &[u8], needle: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut rest = haystack;
    while let Some(at) = rest
        .windows(needle.len())
        .position(|window| window == needle)
    {
        let (head, tail) = rest.split_at(at);
        out.extend_from_slice(head);
        out.push(b'"');
        rest = tail.get(needle.len()..).unwrap_or_default();
    }
    out.extend_from_slice(rest);
    out
}

fn strip(contents: &[u8], cwd: &str, windows: bool) -> Vec<u8> {
    needles(cwd, windows)
        .iter()
        .fold(contents.to_vec(), |text, needle| replace_all(&text, needle))
}

fn strip_tree(path: &Path, cwd: &str, windows: bool) -> io::Result<()> {
    if fs::metadata(path)?.is_dir() {
        for entry in fs::read_dir(path)? {
            strip_tree(&entry?.path(), cwd, windows)?;
        }
        return Ok(());
    }
    let contents = fs::read(path)?;
    let stripped = strip(&contents, cwd, windows);
    if stripped != contents {
        fs::write(path, stripped)?;
    }
    Ok(())
}

fn run_command(args: &[String]) -> io::Result<i32> {
    let &[ref dir, ref program, ref rest @ ..] = args else {
        writeln!(
            io::stderr(),
            "usage: rust_extract relativize DIR PROGRAM [ARG]..."
        )?;
        return Ok(EXIT_USAGE);
    };
    let status = Command::new(program).args(rest).spawn()?.wait()?;
    if !status.success() {
        return Ok(status.code().unwrap_or(1));
    }
    let current = env::current_dir()?;
    let cwd = current
        .to_str()
        .ok_or_else(|| io::Error::other("the working directory is not UTF-8"))?;
    strip_tree(Path::new(dir), cwd, cfg!(windows))?;
    Ok(0)
}

// LCOV_EXCL_START - reason: thin process shim, issue: 16148
/// Runs `rust_extract relativize DIR PROGRAM [ARG]...` and returns the exit code.
pub(crate) fn run_process(args: &[String]) -> i32 {
    match run_command(args) {
        Ok(code) => code,
        Err(error) => {
            let _ignored: io::Result<()> =
                writeln!(io::stderr(), "rust_extract relativize: {error}");
            1
        }
    }
}
// LCOV_EXCL_STOP - reason: end thin process shim, issue: 16148

#[cfg(test)]
mod tests {
    use super::*;
    use std::process;

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn strips_a_path_at_the_start_of_a_string() {
        let out = strip(
            br#"{"f":"/exec/bazel-out/g.rs","h":"/execution/y"}"#,
            "/exec",
            false,
        );
        assert_eq!(text(&out), r#"{"f":"bazel-out/g.rs","h":"/execution/y"}"#);
    }

    #[test]
    fn strips_the_escaped_windows_form() {
        let out = strip(br#"{"f":"C:\\exec\\out\\g.rs"}"#, "C:\\exec", true);
        assert_eq!(text(&out), r#"{"f":"out\\g.rs"}"#);
    }

    #[test]
    fn keeps_json_escapes_after_the_prefix() {
        let json = br#"{"f":"/exec\n","g":"/exec\"x"}"#;
        assert_eq!(text(&strip(json, "/exec", false)), text(json));
    }

    #[test]
    fn keeps_a_path_inside_a_longer_one() {
        let json = br#"{"f":"/mnt/exec/out/g.rs"}"#;
        assert_eq!(text(&strip(json, "/exec", false)), text(json));
    }

    #[test]
    fn rewrites_nested_files() {
        let dir = env::temp_dir().join(format!("rustdoc_relativize_{}", process::id()));
        fs::create_dir_all(dir.join("nested")).unwrap();
        fs::write(dir.join("nested/a.json"), r#"{"f":"/exec/x.rs"}"#).unwrap();
        strip_tree(&dir, "/exec", false).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("nested/a.json")).unwrap(),
            r#"{"f":"x.rs"}"#
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
