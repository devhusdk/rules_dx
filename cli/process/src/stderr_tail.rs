use crate::{bazel_place, rc};
use alloc::collections::VecDeque;
use core::fmt;
use dx_bep::FailureEvidence;
use dx_error::Location;
#[cfg(unix)]
use dx_os_sys::tty;
use dx_path::host::Os;
use dx_process_core::lifecycle::StreamOutput;
use std::env;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::io::{self, IsTerminal as _, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::PoisonError;

const KEEP_BYTES: usize = 256 * 1024;

static CWD: Mutex<PathBuf> = Mutex::new(PathBuf::new());
static TAIL: Mutex<VecDeque<u8>> = Mutex::new(VecDeque::new());
static EVIDENCE: Mutex<Option<FailureEvidence>> = Mutex::new(None);

pub(crate) struct Tee;

impl Write for Tee {
    fn by_ref(&mut self) -> &mut Self {
        self
    }
    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = io::stderr().write(buf)?;
        push(buf.get(..written).unwrap_or(buf));
        Ok(written)
    }
    fn write_all(&mut self, mut buf: &[u8]) -> io::Result<()> {
        while !buf.is_empty() {
            match self.write(buf) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => buf = buf.get(written..).unwrap_or_default(),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
    fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> io::Result<()> {
        let text = args.to_string();
        self.write_all(text.as_bytes())
    }
    fn write_vectored(&mut self, bufs: &[io::IoSlice<'_>]) -> io::Result<usize> {
        let first = bufs
            .iter()
            .find(|buf| !buf.is_empty())
            .map_or(&[][..], |buf| &**buf);
        self.write(first)
    }
}

#[inline]
#[must_use]
pub fn copied(cwd: &Path) -> StreamOutput {
    start(cwd);
    if io::stderr().is_terminal() {
        StreamOutput::Inherit
    } else {
        StreamOutput::Forward(Box::new(Tee))
    }
}

pub(crate) fn start(cwd: &Path) {
    cwd.clone_into(&mut CWD.lock().unwrap_or_else(PoisonError::into_inner));
    TAIL.lock().unwrap_or_else(PoisonError::into_inner).clear();
    record_evidence(None);
}

pub(crate) fn record_evidence(evidence: Option<FailureEvidence>) {
    *EVIDENCE.lock().unwrap_or_else(PoisonError::into_inner) = evidence;
}

#[inline]
#[must_use]
pub fn last_bazel_evidence() -> FailureEvidence {
    EVIDENCE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

#[inline]
#[must_use]
pub fn last_bazel_cwd() -> PathBuf {
    CWD.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[inline]
#[must_use]
pub fn last_bazel_error() -> Option<Location> {
    let cwd = last_bazel_cwd();
    let evidence = last_bazel_evidence();
    match evidence.location {
        None if evidence.incompatible_target.is_some() => None,
        Some(at) => {
            let line = usize::try_from(at.line).unwrap_or_default();
            Some(bazel_place::place(&at.file, line, &cwd))
        }
        None => bazel_place::first_error(&last_bazel_stderr(), &cwd),
    }
}

#[inline]
pub fn last_bazel_stderr() -> String {
    let mut tail = TAIL.lock().unwrap_or_else(PoisonError::into_inner);
    String::from_utf8_lossy(tail.make_contiguous()).into_owned()
}

pub(crate) fn wanted(program: &OsStr) -> bool {
    dx_process_core::state_loss::is_bazel(program)
}

pub(crate) fn copy_wanted(program: &OsStr) -> bool {
    copy_on(program, io::stderr().is_terminal(), Os::host())
}

pub(crate) fn copy_on(program: &OsStr, terminal: bool, os: Os) -> bool {
    wanted(program) && (os != Os::Windows || !terminal)
}

pub(crate) fn keep_terminal_ui(argv: &[String]) -> Vec<String> {
    let columns = terminal_columns();
    let no_color = no_color(
        env::var_os(dx_env_vars::NO_COLOR),
        rc::current().rc_color.chosen(argv),
    );
    keep_ui(argv, columns, no_color)
}

fn no_color(env: Option<OsString>, rc_chose_color: bool) -> bool {
    env.is_some_and(|value| !value.is_empty()) && !rc_chose_color
}

fn keep_ui(argv: &[String], terminal_width: Option<u16>, no_color: bool) -> Vec<String> {
    let command_at = argv.iter().skip(1).position(|arg| !arg.starts_with('-'));
    let chosen = |flag: &str| {
        argv.iter()
            .take_while(|arg| *arg != "--")
            .any(|arg| arg.starts_with(flag))
    };
    let (Some(command), Some(columns)) =
        (command_at.map(|at| at.saturating_add(1)), terminal_width)
    else {
        return argv.to_vec();
    };
    if !argv.first().is_some_and(|program| wanted(program.as_ref())) {
        return argv.to_vec();
    }
    let mut out = argv
        .iter()
        .take(command.saturating_add(1))
        .cloned()
        .collect::<Vec<_>>();
    if !chosen("--isatty") {
        out.push("--isatty=1".to_owned());
    }
    if !chosen("--terminal_columns") {
        out.push(format!("--terminal_columns={columns}"));
    }
    if no_color && !chosen("--color") {
        out.push("--color=no".to_owned());
    }
    out.extend(argv.iter().skip(command.saturating_add(1)).cloned());
    out
}

#[cfg(unix)]
fn terminal_columns() -> Option<u16> {
    if !io::stderr().is_terminal() {
        return None;
    }
    Some(match tty::columns(io::stderr()) {
        Ok(columns) if columns > 0 => columns,
        Ok(_) | Err(_) => 80,
    })
}

#[cfg(not(unix))]
fn terminal_columns() -> Option<u16> {
    None
}

pub(crate) fn push(bytes: &[u8]) {
    let kept = bytes
        .get(bytes.len().saturating_sub(KEEP_BYTES)..)
        .unwrap_or(bytes);
    let mut tail = TAIL.lock().unwrap_or_else(PoisonError::into_inner);
    let excess = (tail.len() + kept.len()).saturating_sub(KEEP_BYTES);
    drop(tail.drain(..excess));
    tail.extend(kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_last_bytes() {
        let _tail = dx_testing::serial();
        start(Path::new("/w"));
        push(b"first ");
        push(&vec![b'x'; KEEP_BYTES]);
        let kept = last_bazel_stderr();
        assert_eq!(kept.len(), KEEP_BYTES);
        assert!(!kept.contains("first"));
        push(b"last");
        let rolled = last_bazel_stderr();
        assert_eq!(rolled.len(), KEEP_BYTES);
        assert!(rolled.ends_with("xlast"));
        push(&[b"head".as_slice(), &vec![b'y'; KEEP_BYTES]].concat());
        assert_eq!(last_bazel_stderr(), "y".repeat(KEEP_BYTES));
        push(b"\nERROR: /w/app/BUILD:3:1: syntax error\n");
        assert_eq!(
            last_bazel_error(),
            Some(Location::new("app/BUILD").with_line(Some(3)))
        );
        start(Path::new("/v"));
        assert_eq!(last_bazel_cwd(), Path::new("/v"));
        assert_eq!(last_bazel_stderr(), "");
        assert_eq!(last_bazel_error(), None);
    }

    #[test]
    fn an_incompatible_target_does_not_get_the_place_of_another_error() {
        let _tail = dx_testing::serial();
        start(Path::new("/w"));
        push(b"ERROR: /w/a/BUILD:3:1: in r rule //a:broken: failed\n");
        assert_eq!(
            last_bazel_error(),
            Some(Location::new("a/BUILD").with_line(Some(3)))
        );
        record_evidence(Some(FailureEvidence {
            incompatible_target: Some("//b:mac".to_owned()),
            ..FailureEvidence::default()
        }));
        assert_eq!(last_bazel_error(), None);
        start(Path::new("/w"));
    }

    #[test]
    fn the_tee_writes_every_byte_through() {
        let _tail = dx_testing::serial();
        let mut tee = Tee;
        assert_eq!(tee.write(b"tee\n").expect("write"), 4);
        tee.flush().expect("flush");
    }

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn terminal_ui_is_kept_after_the_command_word() {
        let args = argv(&["bazel", "--output_base=/o", "build", "//a", "--", "x"]);
        assert_eq!(
            keep_ui(&args, Some(120), false),
            [
                "bazel",
                "--output_base=/o",
                "build",
                "--isatty=1",
                "--terminal_columns=120",
                "//a",
                "--",
                "x"
            ]
        );
        assert!(
            !keep_ui(&args, Some(120), false)
                .iter()
                .any(|arg| arg.starts_with("--curses"))
        );
        assert_eq!(keep_ui(&args, None, false), args);
    }

    #[test]
    fn no_color_is_passed_on_unless_chosen() {
        let args = argv(&["bazel", "build", "//a"]);
        assert!(keep_ui(&args, Some(80), true).contains(&"--color=no".to_owned()));
        let chosen = argv(&["bazel", "build", "//a", "--color=yes"]);
        assert!(!keep_ui(&chosen, Some(80), true).contains(&"--color=no".to_owned()));
        assert!(no_color(Some("1".into()), false));
        assert!(!no_color(Some("1".into()), true));
        assert!(!no_color(Some("".into()), false));
        assert!(!no_color(None, false));
    }

    #[test]
    fn the_users_choice_and_other_programs_are_left_alone() {
        let args = argv(&[
            "bazel",
            "build",
            "//a",
            "--isatty=0",
            "--terminal_columns=50",
        ]);
        assert_eq!(keep_ui(&args, Some(120), false), args);
        let git = argv(&["git", "status"]);
        assert_eq!(keep_ui(&git, Some(120), false), git);
        let plain = argv(&["bazel", "build", "//a"]);
        let kept = keep_ui(&plain, Some(120), false);
        assert!(!kept.iter().any(|arg| arg.starts_with("--color=")));
        assert!(!kept.iter().any(|arg| arg.starts_with("--curses=")));
    }

    #[test]
    fn program_arguments_after_the_separator_are_not_the_users_choice() {
        let args = argv(&["bazel", "run", "//a", "--", "--isatty=0", "--color=yes"]);
        let kept = keep_ui(&args, Some(100), true);
        assert!(kept.contains(&"--isatty=1".to_owned()));
        assert!(kept.contains(&"--terminal_columns=100".to_owned()));
        assert!(kept.contains(&"--color=no".to_owned()));
    }

    #[test]
    fn windows_consoles_are_not_copied() {
        let bazel = OsStr::new("bazel");
        let git = OsStr::new("git");
        for (os, program, terminal, copied) in [
            (Os::Linux, bazel, true, true),
            (Os::Linux, bazel, false, true),
            (Os::Macos, bazel, true, true),
            (Os::Macos, bazel, false, true),
            (Os::Windows, bazel, true, false),
            (Os::Windows, bazel, false, true),
            (Os::Linux, git, false, false),
            (Os::Macos, git, false, false),
            (Os::Windows, git, false, false),
        ] {
            assert_eq!(
                copy_on(program, terminal, os),
                copied,
                "{program:?} terminal={terminal} on {os:?}"
            );
        }
    }

    #[test]
    fn only_bazel_programs_are_copied() {
        assert!(!wanted(OsStr::new("/usr/bin/git")));
    }
}
