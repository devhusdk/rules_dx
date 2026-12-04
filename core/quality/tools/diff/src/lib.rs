//! A unified diff of two files, shaped like `diff -u`.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::str::from_utf8;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::str;

use similar::{Algorithm, TextDiff};

/// The usage line printed for unsupported arguments.
pub const USAGE: &str = "usage: diff -u OLD NEW";
/// Exit code when the files are identical.
pub const SAME: i32 = 0;
/// Exit code when the files differ.
pub const DIFFERENT: i32 = 1;
/// Exit code when the comparison could not run.
pub const TROUBLE: i32 = 2;

const CONTEXT: usize = 3;

/// Renders a unified diff of `old` and `new`, or a binary notice when either is not UTF-8.
#[inline]
#[must_use]
#[inline]
pub fn unified(old_name: &str, new_name: &str, old: &[u8], new: &[u8]) -> Vec<u8> {
    if old == new {
        return Vec::new();
    }
    let (Ok(old_text), Ok(new_text)) = (from_utf8(old), from_utf8(new)) else {
        return format!("Binary files {old_name} and {new_name} differ\n").into_bytes();
    };
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_lines(old_text, new_text);
    diff.unified_diff()
        .context_radius(CONTEXT)
        .header(old_name, new_name)
        .to_string()
        .into_bytes()
}

/// Compares two files for `diff -u OLD NEW` and writes the diff to `out`.
///
/// # Errors
///
/// Returns the usage line for other argument shapes, or a message when a file cannot be read or written.
#[inline]
pub fn run(args: &[OsString], out: &mut dyn Write) -> Result<i32, String> {
    let [flag, old, new] = args else {
        return Err(USAGE.to_owned());
    };
    if flag != "-u" {
        return Err(USAGE.to_owned());
    }
    let read = |path: &OsString| {
        fs::read(Path::new(path))
            .map_err(|error| format!("{}: {error}", path.to_string_lossy()))
    };
    let text = unified(
        &old.to_string_lossy(),
        &new.to_string_lossy(),
        &read(old)?,
        &read(new)?,
    );
    if text.is_empty() {
        return Ok(SAME);
    }
    out.write_all(&text)
        .map_err(|error| format!("stdout: {error}"))?;
    Ok(DIFFERENT)
}

/// Runs `diff` against the process stdout and returns its exit code.
#[inline]
#[must_use]
pub fn run_process(args: &[OsString]) -> i32 {
    let mut stdout = io::stdout().lock();
    match run(args, &mut stdout).and_then(|code| {
        stdout
            .flush()
            .map(|()| code)
            .map_err(|error| format!("stdout: {error}"))
    }) {
        Ok(code) => code,
        Err(message) => {
            drop(writeln!(io::stderr(), "diff: {message}"));
            TROUBLE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::iter;
    use std::path::PathBuf;

    fn text(old: &str, new: &str) -> String {
        String::from_utf8(unified("a", "b", old.as_bytes(), new.as_bytes())).expect("utf-8")
    }

    #[test]
    fn equal_inputs_have_no_diff() {
        assert_eq!(text("one\ntwo\n", "one\ntwo\n"), "");
    }

    #[test]
    fn changed_line_is_one_hunk_with_context() {
        assert_eq!(
            text(
                "1\n2\n3\n4\n5\n6\n7\n8\n9\n",
                "1\n2\n3\n4\nfive\n6\n7\n8\n9\n"
            ),
            "--- a\n+++ b\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n"
        );
    }

    #[test]
    fn distant_changes_are_separate_hunks() {
        let old: String = (1_u32..=20_u32).fold(String::new(), |mut text, number| {
            text.push_str(&number.to_string());
            text.push('\n');
            text
        });
        let new = old
            .replace("2\n3\n", "2\nthree\n")
            .replace("18\n", "eighteen\n");
        let diff = text(&old, &new);
        assert_eq!(diff.matches("\n@@ ").count(), 2, "{diff}");
    }

    #[test]
    fn missing_final_newline_is_marked() {
        assert_eq!(
            text("one\n", "one"),
            "--- a\n+++ b\n@@ -1 +1 @@\n-one\n+one\n\\ No newline at end of file\n"
        );
    }

    #[test]
    fn bytes_that_are_not_utf8_differ_as_binary() {
        assert_eq!(
            unified("a", "b", b"\xff\n", b"\xfe\n"),
            b"Binary files a and b differ\n"
        );
    }

    fn args(items: &[&Path]) -> Vec<OsString> {
        iter::once(OsString::from("-u"))
            .chain(items.iter().map(|path| path.as_os_str().to_owned()))
            .collect()
    }

    fn scratch() -> PathBuf {
        PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"))
    }

    #[test]
    fn run_exits_zero_and_prints_nothing_for_equal_files() {
        let (old, new) = (scratch().join("same_a"), scratch().join("same_b"));
        fs::write(&old, "x\n").expect("write");
        fs::write(&new, "x\n").expect("write");
        let mut out = Vec::new();
        assert_eq!(run(&args(&[&old, &new]), &mut out), Ok(SAME));
        assert_eq!(out, Vec::<u8>::new());
    }

    #[test]
    fn run_exits_one_and_names_both_files_when_they_differ() {
        let (old, new) = (scratch().join("differ_a"), scratch().join("differ_b"));
        fs::write(&old, "x\n").expect("write");
        fs::write(&new, "y\n").expect("write");
        let mut out = Vec::new();
        assert_eq!(run(&args(&[&old, &new]), &mut out), Ok(DIFFERENT));
        let want = format!(
            "--- {}\n+++ {}\n@@ -1 +1 @@\n-x\n+y\n",
            old.display(),
            new.display()
        );
        assert_eq!(String::from_utf8(out).expect("utf-8"), want);
    }

    #[test]
    fn run_refuses_other_argument_shapes() {
        let mut out = Vec::new();
        let none: Vec<OsString> = Vec::new();
        assert_eq!(run(&none, &mut out), Err(USAGE.to_owned()));
        let context = ["-c", "a", "b"].map(OsString::from);
        assert_eq!(run(&context, &mut out), Err(USAGE.to_owned()));
    }

    #[test]
    fn run_reports_a_missing_file() {
        let missing = scratch().join("missing");
        let mut out = Vec::new();
        let error = run(&args(&[&missing, &missing]), &mut out).expect_err("missing file");
        assert!(error.contains("missing"), "{error}");
    }
}
