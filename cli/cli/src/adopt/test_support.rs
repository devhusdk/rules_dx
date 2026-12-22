use super::init_files;
use super::init_files::Drift;
use super::{AdoptEnv, Invocation, execute_adoption};
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::root_lock::ROOT_LOCK;
use dx_process::{ChildStatus, Runner};
use dx_worktree::bazelisk::pinned_version;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::io::{self, Write};
use std::path::Path;

pub(crate) use crate::test_support::parsed as invocation;
pub(crate) use dx_testing::cli::{event, event_kinds, events_of_kind, json_events};

pub(crate) struct NullQuery;

impl QueryRunner for NullQuery {
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(0),
            stdout: b"//a:one\n".to_vec(),
            stderr: Vec::new(),
        })
    }
}

pub(crate) struct NoRunner;

impl Runner for NoRunner {
    fn run(&self, _argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(0))
    }
}

#[derive(Default)]
pub(crate) struct Recorder {
    pub(crate) calls: RefCell<Vec<Vec<String>>>,
    pub(crate) codes: RefCell<VecDeque<i32>>,
}

impl Recorder {
    pub(crate) fn scripted(codes: &[i32]) -> Self {
        Self {
            calls: RefCell::default(),
            codes: RefCell::new(codes.iter().copied().collect()),
        }
    }
}

impl Runner for Recorder {
    fn run(&self, argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.calls.borrow_mut().push(argv.to_vec());
        let code = self.codes.borrow_mut().pop_front().unwrap_or(0i32);
        Ok(ChildStatus::exited(code))
    }
}

pub(crate) const BAZEL_PIN: &str = ".bazelversion";
pub(crate) const STALE_BAZEL: &str = "devhusdk/0.0.1-dx1\n";
pub(crate) const APPLIED_LOCK: &str = "{\"lockFileVersion\": 1}\n";

pub(crate) struct Bazels {
    pub(crate) bazelisk: String,
    pub(crate) exit: i32,
    pub(crate) other: &'static str,
    pub(crate) path: OsString,
    pub(crate) refreshes: RefCell<Vec<(Vec<String>, String)>>,
}

impl Bazels {
    pub(crate) fn only(bazelisk: &str) -> Self {
        Self {
            bazelisk: bazelisk.to_owned(),
            exit: 0,
            other: "bazel 0.0.1-dx1\n",
            path: OsString::new(),
            refreshes: RefCell::default(),
        }
    }
}

impl Runner for Bazels {
    fn run(&self, argv: &[String], cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let pin = fs::read_to_string(cwd.join(BAZEL_PIN)).unwrap_or_default();
        self.refreshes.borrow_mut().push((argv.to_vec(), pin));
        fs::write(cwd.join(ROOT_LOCK), APPLIED_LOCK)?;
        Ok(ChildStatus::exited(self.exit))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        vec![
            ("BAZELISK".into(), "/opt/bazelisk".into()),
            ("PATH".into(), self.path.clone()),
        ]
    }
}

impl QueryRunner for Bazels {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let stdout = if argv.first() == Some(&self.bazelisk) {
            let version = pinned_version(cwd).unwrap_or_default();
            format!("bazel {version}\n")
        } else {
            self.other.to_owned()
        };
        Ok(QueryResult {
            code: Some(i32::from(argv.get(1).is_none_or(|arg| arg != "--version"))),
            stdout: stdout.into_bytes(),
            stderr: b"Downloading\ncould not download Bazel\n".to_vec(),
        })
    }
}

#[derive(Clone, Copy)]
enum Unit {
    Bytes,
    Lines,
}

pub(crate) struct Truncated {
    remaining: usize,
    unit: Unit,
}

impl Truncated {
    pub(crate) fn after_bytes(bytes: usize) -> Self {
        Self {
            remaining: bytes,
            unit: Unit::Bytes,
        }
    }

    pub(crate) fn after_lines(lines: usize) -> Self {
        Self {
            remaining: lines,
            unit: Unit::Lines,
        }
    }
}

impl Write for Truncated {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Err(io::Error::new(ErrorKind::BrokenPipe, "broken pipe"));
        }
        let spent = match self.unit {
            Unit::Bytes => self.remaining.min(buf.len()),
            Unit::Lines => buf
                .iter()
                .fold(0, |count, &byte| count + usize::from(byte == b'\n')),
        };
        self.remaining = self.remaining.saturating_sub(spent);
        Ok(match self.unit {
            Unit::Bytes => spent,
            Unit::Lines => buf.len(),
        })
    }
}

pub(crate) fn env<'a>(
    root: &'a Path,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
) -> AdoptEnv<'a> {
    AdoptEnv {
        workspace: root,
        runner: &NoRunner,
        query_runner: None,
        out,
        err,
    }
}

pub(crate) fn run(inv: &Invocation, root: &Path) -> (i32, String, String) {
    run_with(inv, root, &NoRunner)
}

pub(crate) fn run_with(
    inv: &Invocation,
    root: &Path,
    runner: &dyn Runner,
) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_adoption(
        inv,
        AdoptEnv {
            runner,
            ..env(root, &mut out, &mut err)
        },
    );
    spoken(code, out, err)
}

pub(crate) fn run_bazels(inv: &Invocation, root: &Path, bazels: &Bazels) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_adoption(
        inv,
        AdoptEnv {
            runner: bazels,
            query_runner: Some(bazels),
            ..env(root, &mut out, &mut err)
        },
    );
    spoken(code, out, err)
}

fn spoken(code: i32, out: Vec<u8>, err: Vec<u8>) -> (i32, String, String) {
    (
        code,
        String::from_utf8(out).expect("stdout"),
        String::from_utf8(err).expect("stderr"),
    )
}

pub(crate) fn drift_of(root: &Path) -> Drift {
    let files = init_files::plan(root, "refresh", dx_adopt::is_fresh_dir(root), &[]).expect("plan");
    init_files::drift(root, &files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_process::pre_exec_code;
    use dx_testing::cli::{dx_notes, next_steps};

    fn kind(result: io::Result<usize>) -> Result<usize, ErrorKind> {
        result.map_err(|error| error.kind())
    }

    #[test]
    fn null_query_reports_one_target_and_success() {
        let result = NullQuery.run_query(&[], Path::new("/")).expect("query");
        assert_eq!(result.code, Some(0i32));
        assert_eq!(result.stdout, b"//a:one\n");
        assert!(result.stderr.is_empty(), "{:?}", result.stderr);
    }

    #[test]
    fn run_reports_the_code_and_what_reached_each_stream() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-run-streams-");
        let (code, out, err) = run(
            &invocation(&["init", "--apply", "--ci=none"]),
            scratch.path(),
        );
        assert_eq!(code, 0i32);
        assert!(out.contains("MODULE.bazel"), "{out}");
        assert_eq!(
            next_steps(&err),
            ["run `dx sync` to fill .dx/local, then `direnv allow`"],
            "{err}"
        );
        assert_eq!(dx_notes(&err), Vec::<&str>::new(), "{err}");

        let scratch_2 = dx_test_scratch::tempdir("dx-adopt-run-refused-");
        let (code_2, out_2, err_2) = run(&invocation(&["init", "../escape"]), scratch_2.path());
        assert_eq!(code_2, pre_exec_code());
        assert!(out_2.is_empty(), "{out_2}");
        assert!(err_2.contains("invalid directory for dx init"), "{err_2}");
    }

    #[test]
    fn truncated_spends_its_budget_in_bytes_and_in_lines() {
        let mut bytes = Truncated::after_bytes(4);
        assert_eq!(kind(bytes.write(b"abcdef")), Ok(4));
        assert_eq!(kind(bytes.write(b"g")), Err(ErrorKind::BrokenPipe));

        let mut lines = Truncated::after_lines(2);
        assert_eq!(kind(lines.write(b"abc\n")), Ok(4));
        assert_eq!(kind(lines.write(b"d\n")), Ok(2));
        assert_eq!(kind(lines.write(b"e\n")), Err(ErrorKind::BrokenPipe));

        let mut multi = Truncated::after_lines(1);
        assert_eq!(kind(multi.write(b"a\nb\nc\n")), Ok(6));
        assert_eq!(kind(multi.write(b"d\n")), Err(ErrorKind::BrokenPipe));

        let mut none = Truncated::after_bytes(0);
        assert_eq!(kind(none.write(b"a")), Err(ErrorKind::BrokenPipe));
        none.flush().expect("expected success");
    }
}
