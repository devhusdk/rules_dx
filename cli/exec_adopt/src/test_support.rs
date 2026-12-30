use super::init_files;
use super::init_files::Drift;
use super::{AdoptEnv, Invocation, execute_adoption, execute_with};
use dx_adopt::user_patches::{Module, Patch};
use dx_error::DxError;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::root_lock::ROOT_LOCK;
use dx_process::{ChildStatus, Runner};
use dx_worktree::bazelisk::release_pin;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::io::{self, Write};
use std::path::Path;

pub(crate) use dx_cli_testing::invocation;
pub(crate) use dx_testing::cli::{event, event_kinds, events_of_kind, json_events};

pub(crate) struct NoRunner;

impl Runner for NoRunner {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        Some(64u64 << 30u32)
    }

    fn run(&self, _argv: &[String], _cwd: &Path, _env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        Ok(ChildStatus::exited(0))
    }
}

impl QueryRunner for NoRunner {
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Err(io::Error::from(ErrorKind::NotFound))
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

pub(crate) const PATCHES: &[Module] = &[Module {
    name: "foo",
    version: "2.0.0",
    with: None,
    patch_strip: 1,
    opt_in: false,
    patches: &[Patch {
        file: "fix.patch",
        runtimes: false,
        text: "Upstream: o/foo#1\n--- a/x\n+++ b/x\n",
    }],
}];

pub(crate) const BAZELISK: &str = "/opt/bazelisk";

pub(crate) struct Bazels {
    pub(crate) absent: &'static str,
    pub(crate) bazelisk: String,
    pub(crate) exit: i32,
    pub(crate) ide: RefCell<Vec<String>>,
    pub(crate) other: &'static str,
    pub(crate) path: OsString,
    pub(crate) refreshes: RefCell<Vec<(Vec<String>, String)>>,
    pub(crate) version_env: &'static str,
}

impl Bazels {
    pub(crate) fn only(bazelisk: &str) -> Self {
        Self {
            absent: "",
            bazelisk: bazelisk.to_owned(),
            exit: 0,
            ide: RefCell::default(),
            other: "bazel 0.0.1-dx1\n",
            path: OsString::new(),
            refreshes: RefCell::default(),
            version_env: "",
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
            ("BAZELISK".into(), BAZELISK.into()),
            ("PATH".into(), self.path.clone()),
            ("USE_BAZEL_VERSION".into(), self.version_env.into()),
        ]
    }
}

impl QueryRunner for Bazels {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if argv.first().is_some_and(|program| program == self.absent) {
            return Err(io::Error::from(ErrorKind::NotFound));
        }
        let stdout = if argv.first() == Some(&self.bazelisk) {
            let version = release_pin(cwd).map_or_else(String::new, |pin| pin.to_string());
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

fn published(url: &str) -> Result<Option<String>, DxError> {
    let asset = url.strip_suffix("source.json").unwrap_or(url);
    Ok(Some(
        serde_json::json!({
            "integrity": "sha256-test",
            "strip_prefix": "rules_dx-test",
            "url": format!("{asset}rules_dx-{}.tar.gz", dx_adopt::DX_VERSION),
        })
        .to_string(),
    ))
}

fn no_registry(url: &str) -> Result<String, DxError> {
    Err(DxError::infra(format!("{url} is not served")))
}

pub(crate) fn env<'a>(
    root: &'a Path,
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
) -> AdoptEnv<'a> {
    dx_atomic_fs::skip_flushes();
    dx_test_git::pin_git();
    AdoptEnv {
        workspace: root,
        runner: &NoRunner,
        query_runner: &NoRunner,
        refresh_ide: &|_bazel: &str| None,
        registry: &no_registry,
        release_base: None,
        release_source: &published,
        host: Some("linux_x86_64"),
        out,
        err,
    }
}

pub(crate) fn adopt(root: &Path) {
    copy_adopted("dx-adopted-", &["init", "--apply"], root);
}

pub(crate) fn adopt_for_every_agent(root: &Path) {
    let init = ["init", "--apply", "--agents=claude,codex,gemini,copilot"];
    copy_adopted("dx-adopted-every-agent-", &init, root);
}

fn copy_adopted(key: &'static str, init: &[&str], root: &Path) {
    let adopted = dx_testing::cached_tree(key, |dir| {
        let (code, _out, err) = run(&invocation(init), dir);
        assert_eq!(code, 0i32, "{err}");
    });
    dx_testing::copy_tree(adopted, root);
}

pub(crate) fn run(inv: &Invocation, root: &Path) -> (i32, String, String) {
    run_with(inv, root, &NoRunner)
}

pub(crate) fn run_shipped(inv: &Invocation, root: &Path) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_adoption(inv, env(root, &mut out, &mut err));
    spoken(code, out, err)
}

pub(crate) fn run_with(
    inv: &Invocation,
    root: &Path,
    runner: &dyn Runner,
) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_with(
        inv,
        AdoptEnv {
            runner,
            ..env(root, &mut out, &mut err)
        },
        PATCHES,
    );
    spoken(code, out, err)
}

pub(crate) fn run_bazels(inv: &Invocation, root: &Path, bazels: &Bazels) -> (i32, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute_with(
        inv,
        AdoptEnv {
            runner: bazels,
            query_runner: bazels,
            ..env(root, &mut out, &mut err)
        },
        PATCHES,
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
    init_files::drift(root, "", &files)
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
            ["run `dx sync` to fill .cache/dx, then `direnv allow`"],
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
