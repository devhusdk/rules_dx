use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::{ChildStatus, Runner};

pub const RESTART_EXIT: i32 = 37;

pub const MAX_RESTARTS: u32 = 2;

const SIGNATURES: &[&str] = &[
    "could not acquire lock on repo contents cache",
    "Server terminated abruptly",
];

#[must_use]
pub fn backoff(n: u32) -> Duration {
    Duration::from_secs(if n <= 1 { 2 } else { 5 })
}

#[must_use]
pub fn bep_path_of(argv: &[String]) -> Option<&str> {
    let prefix = format!("--{}=", dx_plan::plan::BEP_FLAG_NAME);
    argv.iter()
        .rev()
        .find_map(|arg| arg.strip_prefix(prefix.as_str()))
}

pub enum Evidence<'a> {
    NotStarted,
    Started,
    Unknown,
    Stderr(&'a [u8]),
}

#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "the bundle is built for this one call"
)]
pub fn restartable(code: Option<i32>, evidence: Evidence<'_>) -> bool {
    if code != Some(RESTART_EXIT) {
        return false;
    }
    match evidence {
        Evidence::NotStarted => true,
        Evidence::Started | Evidence::Unknown => false,
        Evidence::Stderr(bytes) => {
            let text = String::from_utf8_lossy(bytes);
            SIGNATURES.iter().any(|sig| text.contains(sig))
        }
    }
}

pub const CACHE_OFF_FLAGS: [&str; 2] = ["--remote_cache=", "--noremote_accept_cached"];

const CACHE_COMMANDS: [&str; 3] = ["build", "test", "coverage"];

fn cache_command(argv: &[String]) -> Option<(&[String], &[String])> {
    if !is_bazel(argv) {
        return None;
    }
    let command = argv.iter().skip(1).position(|arg| !arg.starts_with('-'))? + 1;
    let (head, rest) = argv.split_at_checked(command)?;
    CACHE_COMMANDS
        .contains(&rest.first()?.as_str())
        .then_some((head, rest))
}

pub fn cache_off_argv(argv: &[String]) -> Option<Vec<String>> {
    let (head, rest) = cache_command(argv)?;
    let end = rest
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(rest.len());
    let (kept, tail) = rest.split_at_checked(end)?;
    let mut off = head.to_vec();
    off.extend_from_slice(kept);
    off.extend(CACHE_OFF_FLAGS.map(String::from));
    off.extend_from_slice(tail);
    Some(off)
}

fn shutdown_argv(argv: &[String]) -> Option<Vec<String>> {
    let (head, _) = cache_command(argv)?;
    let mut shutdown = head.to_vec();
    shutdown.push("shutdown".to_owned());
    Some(shutdown)
}

enum Rerun {
    CacheOff(Vec<String>),
    DropActionCache {
        shutdown: Vec<String>,
        action_cache: PathBuf,
    },
}

impl Rerun {
    fn for_error(argv: &[String], error: &dx_bep::CacheError) -> Option<Self> {
        match error {
            dx_bep::CacheError::Remote => cache_off_argv(argv).map(Rerun::CacheOff),
            dx_bep::CacheError::LostOutputs { exec_root } => Some(Rerun::DropActionCache {
                shutdown: shutdown_argv(argv)?,
                action_cache: dx_process::output_base_of_execroot(exec_root)?.join("action_cache"),
            }),
        }
    }
}

fn is_bazel(argv: &[String]) -> bool {
    argv.first()
        .is_some_and(|arg0| arg0 == dx_process::launcher_argv0())
}

fn jittered(n: u32) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    backoff(n) + Duration::from_millis(u64::from(nanos % 500))
}

fn real_sleep(total: Duration) {
    let slice = Duration::from_millis(100);
    let mut left = total;
    while !left.is_zero() && dx_process::interrupted().is_none() {
        let step = left.min(slice);
        std::thread::sleep(step);
        left -= step;
    }
}

struct Policy {
    sleep: Box<dyn Fn(Duration)>,
    stop: Box<dyn Fn() -> bool>,
    notice: RefCell<Box<dyn Write>>,
}

impl Policy {
    fn real() -> Self {
        Policy {
            sleep: Box::new(real_sleep),
            stop: Box::new(|| dx_process::interrupted().is_some()),
            notice: RefCell::new(Box::new(io::stderr())),
        }
    }

    fn pause(&self, code: i32, n: u32) -> bool {
        let wait = jittered(n);
        dx_output::write_stderr(
            &mut *self.notice.borrow_mut(),
            format_args!(
                "dx: notice: bazel exited {code} before the command started; restarting in {}s (restart {n} of {MAX_RESTARTS})\n",
                wait.as_secs()
            ),
        );
        (self.sleep)(wait);
        !(self.stop)()
    }
}

pub struct RestartingRunner<R> {
    inner: R,
    policy: Policy,
    cache_retry: bool,
    cache_retries: Cell<u32>,
}

impl<R: Runner> RestartingRunner<R> {
    pub fn new(inner: R) -> Self {
        RestartingRunner {
            inner,
            policy: Policy::real(),
            cache_retry: false,
            cache_retries: Cell::new(0),
        }
    }

    #[must_use]
    pub fn with_cache_retry(mut self, on: bool) -> Self {
        self.cache_retry = on;
        self
    }

    pub fn cache_retries(&self) -> u32 {
        self.cache_retries.get()
    }

    #[cfg(test)]
    fn with_policy(inner: R, policy: Policy) -> Self {
        RestartingRunner {
            inner,
            policy,
            cache_retry: true,
            cache_retries: Cell::new(0),
        }
    }

    fn cache_error(
        &self,
        argv: &[String],
        cwd: &Path,
        status: &ChildStatus,
    ) -> Option<dx_bep::CacheError> {
        if !self.cache_retry || status.code.is_none_or(|code| code == 0) || (self.policy.stop)() {
            return None;
        }
        let path = bep_path_of(argv)?;
        dx_bep::stream_cache_error(&cwd.join(path)).ok().flatten()
    }

    fn evidence(argv: &[String], cwd: &Path) -> Evidence<'static> {
        let Some(path) = bep_path_of(argv) else {
            return Evidence::Unknown;
        };
        let path: PathBuf = cwd.join(path);
        match dx_bep::stream_started(&path) {
            Ok(true) => Evidence::Started,
            Ok(false) => Evidence::NotStarted,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Evidence::NotStarted,
            Err(_) => Evidence::Unknown,
        }
    }

    fn attempts(
        &self,
        argv: &[String],
        cwd: &Path,
        withdraw: &dyn Fn() -> bool,
        call: &dyn Fn(&[String]) -> io::Result<Option<ChildStatus>>,
    ) -> io::Result<Option<ChildStatus>> {
        let mut restarts = 0;
        let mut current = argv.to_vec();
        let mut reran = false;
        loop {
            let Some(status) = call(&current)? else {
                return Ok(None);
            };
            let restart = restarts < MAX_RESTARTS
                && is_bazel(argv)
                && status.code == Some(RESTART_EXIT)
                && !(self.policy.stop)()
                && restartable(status.code, Self::evidence(argv, cwd));
            let rerun = if restart || reran {
                None
            } else {
                self.cache_error(argv, cwd, &status)
                    .and_then(|error| Rerun::for_error(argv, &error))
            };
            if !restart && rerun.is_none() {
                return Ok(Some(status));
            }
            if withdraw() {
                return Ok(None);
            }
            if let Some(path) = bep_path_of(argv) {
                dx_atomic_fs::discard_file(cwd.join(path));
            }
            match rerun {
                Some(Rerun::CacheOff(off)) => {
                    self.note_rerun(
                        "bazel reported a remote cache error; running once more without the remote cache",
                    );
                    current = off;
                    reran = true;
                }
                Some(Rerun::DropActionCache {
                    shutdown,
                    action_cache,
                }) => {
                    let Some(stopped) = call(&shutdown)? else {
                        return Ok(None);
                    };
                    if stopped.code != Some(0) || !dx_process::remove_tree(&action_cache) {
                        return Ok(Some(status));
                    }
                    self.note_rerun(
                        "bazel's action cache lists outputs that are gone from the output tree; dropped the action cache, running once more",
                    );
                    current = argv.to_vec();
                    reran = true;
                }
                None => {
                    restarts += 1;
                    if !self.policy.pause(RESTART_EXIT, restarts) {
                        return Ok(Some(status));
                    }
                }
            }
            if withdraw() {
                return Ok(None);
            }
        }
    }

    fn note_rerun(&self, why: &str) {
        self.cache_retries.set(self.cache_retries.get() + 1);
        dx_output::write_stderr(
            &mut *self.policy.notice.borrow_mut(),
            format_args!("dx: notice: {why}\n"),
        );
    }
}

impl<R: Runner> Runner for RestartingRunner<R> {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.attempts(argv, cwd, &|| false, &|argv| {
            self.inner.run(argv, cwd, env).map(Some)
        })
        .map(|status| status.unwrap_or_else(|| ChildStatus::exited(RESTART_EXIT)))
    }

    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.attempts(argv, cwd, &|| false, &|argv| {
            self.inner.run_watched(argv, cwd, env, watch).map(Some)
        })
        .map(|status| status.unwrap_or_else(|| ChildStatus::exited(RESTART_EXIT)))
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.inner.run_hermetic(argv, cwd, env)
    }

    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        self.attempts(argv, cwd, withdraw, &|argv| {
            self.inner.run_withdrawable(argv, cwd, env, withdraw)
        })
    }

    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&std::fs::File],
    ) -> io::Result<Option<ChildStatus>> {
        let first = Cell::new(true);
        self.attempts(argv, cwd, withdraw.unwrap_or(&|| false), &|argv| {
            let carried: &[&std::fs::File] = if first.replace(false) { held } else { &[] };
            self.inner.run_app(argv, cwd, env, withdraw, carried)
        })
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }

    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }
}

pub struct RestartingQueryRunner<Q> {
    inner: Q,
    policy: Policy,
}

impl<Q: QueryRunner> RestartingQueryRunner<Q> {
    pub fn new(inner: Q) -> Self {
        RestartingQueryRunner {
            inner,
            policy: Policy::real(),
        }
    }

    #[cfg(test)]
    fn with_policy(inner: Q, policy: Policy) -> Self {
        RestartingQueryRunner { inner, policy }
    }

    fn attempts(
        &self,
        argv: &[String],
        call: &dyn Fn() -> io::Result<QueryResult>,
    ) -> io::Result<QueryResult> {
        let mut restarts = 0;
        loop {
            let result = call()?;
            if restarts >= MAX_RESTARTS
                || !is_bazel(argv)
                || (self.policy.stop)()
                || !restartable(result.code, Evidence::Stderr(&result.stderr))
            {
                return Ok(result);
            }
            restarts += 1;
            if !self.policy.pause(RESTART_EXIT, restarts) {
                return Ok(result);
            }
        }
    }
}

impl<Q: QueryRunner> QueryRunner for RestartingQueryRunner<Q> {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.attempts(argv, &|| self.inner.run_query(argv, cwd))
    }

    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.attempts(argv, &|| self.inner.run_info(argv, cwd))
    }

    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::rc::Rc;

    #[test]
    fn classifier_table() {
        use super::Evidence::*;
        assert!(restartable(Some(37), NotStarted));
        assert!(!restartable(Some(37), Started));
        assert!(!restartable(Some(37), Unknown));
        for code in [33, 36, 0, 1, 3, 8] {
            assert!(!restartable(Some(code), NotStarted), "{code}");
            assert!(!restartable(
                Some(code),
                Stderr(b"Server terminated abruptly")
            ));
        }
        assert!(!restartable(None, NotStarted));
        assert!(restartable(
            Some(37),
            Stderr(b"ERROR: could not acquire lock on repo contents cache: x")
        ));
        assert!(restartable(
            Some(37),
            Stderr(b"Server terminated abruptly (error code: 14, Socket closed)")
        ));
        assert!(!restartable(Some(37), Stderr(b"something else")));
        assert_eq!(backoff(1), Duration::from_secs(2));
        assert_eq!(backoff(2), Duration::from_secs(5));
    }

    #[test]
    fn finds_bep_path() {
        let argv: Vec<String> = ["bazel", "build", "--build_event_json_file=/x/bep.json"]
            .map(String::from)
            .to_vec();
        assert_eq!(bep_path_of(&argv), Some("/x/bep.json"));
        assert_eq!(bep_path_of(&argv[..2]), None);
    }

    struct Fake {
        codes: RefCell<VecDeque<i32>>,
        calls: Cell<u32>,
        write_started: Cell<bool>,
        bep: PathBuf,
        stale_seen: RefCell<Vec<bool>>,
    }

    impl Runner for Fake {
        fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
            self.calls.set(self.calls.get() + 1);
            self.stale_seen.borrow_mut().push(self.bep.exists());
            if self.write_started.get() {
                std::fs::write(&self.bep, "{\"id\":{\"started\":{}},\"started\":{}}\n")?;
            } else {
                std::fs::write(&self.bep, "{\"id\":{\"started\":{}},\"aborted\":{}}\n")?;
            }
            let code = self.codes.borrow_mut().pop_front().unwrap_or(0);
            Ok(ChildStatus::exited(code))
        }
    }

    #[test]
    fn forwards_the_pinned_tool_state() {
        struct Relative;
        impl Runner for Relative {
            fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
                Err(io::Error::other("unexpected run"))
            }
            fn pinned_tool(&self, _: &str) -> dx_process::PinnedVar {
                dx_process::PinnedVar::NotAbsolute
            }
        }
        let runner = RestartingRunner::new(Relative);
        assert_eq!(
            runner.pinned_tool("DX_X_BIN"),
            dx_process::PinnedVar::NotAbsolute
        );
    }

    struct Shared(Rc<RefCell<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn policy(stop: Rc<Cell<bool>>, out: Rc<RefCell<Vec<u8>>>) -> Policy {
        Policy {
            sleep: Box::new(|_| {}),
            stop: Box::new(move || stop.get()),
            notice: RefCell::new(Box::new(Shared(out))),
        }
    }

    struct Setup {
        dir: tempfile::TempDir,
        out: Rc<RefCell<Vec<u8>>>,
        stop: Rc<Cell<bool>>,
    }

    fn setup() -> Setup {
        Setup {
            dir: tempfile::tempdir().expect("tempdir"),
            out: Rc::default(),
            stop: Rc::default(),
        }
    }

    fn runner(s: &Setup, codes: &[i32], started: bool) -> RestartingRunner<Fake> {
        let fake = Fake {
            codes: RefCell::new(codes.iter().copied().collect()),
            calls: Cell::new(0),
            write_started: Cell::new(started),
            bep: s.dir.path().join("bep.json"),
            stale_seen: RefCell::default(),
        };
        RestartingRunner::with_policy(fake, policy(s.stop.clone(), s.out.clone()))
    }

    fn argv(bazel: &str, bep: bool) -> Vec<String> {
        let mut argv = vec![bazel.to_owned(), "build".to_owned()];
        if bep {
            argv.push("--build_event_json_file=bep.json".to_owned());
        }
        argv
    }

    struct Apps(RefCell<Vec<usize>>);

    impl Runner for Apps {
        fn run(&self, _: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
            Err(io::Error::other("apps go through run_app"))
        }

        fn run_app(
            &self,
            _: &[String],
            _: &Path,
            _: &[(&str, &str)],
            _: Option<&dyn Fn() -> bool>,
            held: &[&std::fs::File],
        ) -> io::Result<Option<ChildStatus>> {
            let mut seen = self.0.borrow_mut();
            seen.push(held.len());
            let code = if seen.len() == 1 { 37 } else { 0 };
            Ok(Some(ChildStatus::exited(code)))
        }
    }

    #[test]
    fn run_app_forwards_held_on_the_first_attempt_only() {
        let s = setup();
        let r = RestartingRunner::with_policy(
            Apps(RefCell::default()),
            policy(s.stop.clone(), s.out.clone()),
        );
        let file = tempfile::tempfile().expect("file");
        let status = r
            .run_app(&argv("bazel", true), s.dir.path(), &[], None, &[&file])
            .unwrap()
            .unwrap();
        assert_eq!(status.code, Some(0));
        assert_eq!(*r.inner.0.borrow(), vec![1, 0]);
    }

    #[test]
    fn restarts_once_then_succeeds() {
        let s = setup();
        let r = runner(&s, &[37, 0], false);
        let status = r.run(&argv("bazel", true), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(0));
        assert_eq!(r.inner.calls.get(), 2);
        assert_eq!(*r.inner.stale_seen.borrow(), vec![false, false]);
        let text = String::from_utf8(s.out.borrow().clone()).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(text.starts_with("dx: notice:"), "{text}");
    }

    #[test]
    fn gives_up_after_the_limit() {
        let s = setup();
        let r = runner(&s, &[37, 37, 37, 0], false);
        let status = r.run(&argv("bazel", true), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(37));
        assert_eq!(r.inner.calls.get(), 3);
    }

    #[test]
    fn never_repeats_a_started_command() {
        let s = setup();
        let r = runner(&s, &[37, 0], true);
        let status = r.run(&argv("bazel", true), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(37));
        assert_eq!(r.inner.calls.get(), 1);
    }

    #[test]
    fn passes_through_without_evidence_or_bazel() {
        let s = setup();
        let r = runner(&s, &[37, 0], false);
        assert_eq!(
            r.run(&argv("bazel", false), s.dir.path(), &[])
                .unwrap()
                .code,
            Some(37)
        );
        assert_eq!(r.inner.calls.get(), 1);
        let r = runner(&s, &[37, 0], false);
        assert_eq!(
            r.run(&argv("git", true), s.dir.path(), &[]).unwrap().code,
            Some(37)
        );
        assert_eq!(r.inner.calls.get(), 1);
    }

    #[test]
    fn stops_on_interrupt_or_withdraw() {
        let s = setup();
        s.stop.set(true);
        let r = runner(&s, &[37, 0], false);
        assert_eq!(
            r.run(&argv("bazel", true), s.dir.path(), &[]).unwrap().code,
            Some(37)
        );
        assert_eq!(r.inner.calls.get(), 1);

        let s = setup();
        let r = runner(&s, &[37, 0], false);
        let out = r
            .run_withdrawable(&argv("bazel", true), s.dir.path(), &[], &|| {
                r.inner.calls.get() >= 1
            })
            .unwrap();
        assert_eq!(out, None);
        assert_eq!(r.inner.calls.get(), 1);
    }

    struct FakeQuery {
        results: RefCell<VecDeque<(Option<i32>, &'static str)>>,
        calls: Cell<u32>,
    }

    impl QueryRunner for FakeQuery {
        fn run_query(&self, _: &[String], _: &Path) -> io::Result<QueryResult> {
            self.calls.set(self.calls.get() + 1);
            let (code, stderr) = self
                .results
                .borrow_mut()
                .pop_front()
                .unwrap_or((Some(0), ""));
            Ok(QueryResult {
                code,
                stdout: Vec::new(),
                stderr: stderr.as_bytes().to_vec(),
            })
        }
    }

    fn query(
        s: &Setup,
        results: &[(Option<i32>, &'static str)],
    ) -> RestartingQueryRunner<FakeQuery> {
        let fake = FakeQuery {
            results: RefCell::new(results.iter().copied().collect()),
            calls: Cell::new(0),
        };
        RestartingQueryRunner::with_policy(fake, policy(s.stop.clone(), s.out.clone()))
    }

    fn strs(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn cache_off_argv_inserts_before_the_end_of_options() {
        let launcher = dx_process::launcher_argv0();
        let with = |tail: &[&str]| {
            let mut argv = vec![launcher.to_owned()];
            argv.extend(tail.iter().map(ToString::to_string));
            argv
        };
        assert_eq!(
            cache_off_argv(&with(&["--output_base=/x", "test", "--k", "--", "//a:b"])),
            Some(with(&[
                "--output_base=/x",
                "test",
                "--k",
                "--remote_cache=",
                "--noremote_accept_cached",
                "--",
                "//a:b"
            ]))
        );
        assert!(cache_off_argv(&with(&["coverage"])).is_some());
        assert!(cache_off_argv(&with(&["query", "//..."])).is_none());
        assert!(cache_off_argv(&with(&["run", "//a:b"])).is_none());
        assert!(cache_off_argv(&strs(&["git", "build"])).is_none());
        assert!(cache_off_argv(&with(&[])).is_none());
    }

    struct Cache {
        calls: RefCell<Vec<Vec<String>>>,
        codes: RefCell<VecDeque<i32>>,
        stderr: &'static str,
        events: String,
        bep: PathBuf,
    }

    impl Runner for Cache {
        fn run(&self, argv: &[String], _: &Path, _: &[(&str, &str)]) -> io::Result<ChildStatus> {
            let fresh = self.calls.borrow().is_empty();
            self.calls.borrow_mut().push(argv.to_vec());
            if bep_path_of(argv).is_none() {
                return Ok(ChildStatus::exited(0));
            }
            if !fresh && self.bep.exists() {
                return Err(io::Error::other("stale stream"));
            }
            let (text, events) = if fresh {
                (self.stderr, self.events.as_str())
            } else {
                ("", "")
            };
            let event = serde_json::json!({"id": {"progress": {}}, "progress": {"stderr": text}});
            std::fs::write(&self.bep, format!("{events}{event}\n"))?;
            let code = self.codes.borrow_mut().pop_front().unwrap_or(0);
            Ok(ChildStatus::exited(code))
        }
    }

    fn cache_runner(s: &Setup, codes: &[i32], stderr: &'static str) -> RestartingRunner<Cache> {
        let fake = Cache {
            calls: RefCell::default(),
            codes: RefCell::new(codes.iter().copied().collect()),
            stderr,
            events: String::new(),
            bep: s.dir.path().join("bep.json"),
        };
        RestartingRunner::with_policy(fake, policy(s.stop.clone(), s.out.clone()))
    }

    fn bazel_build() -> Vec<String> {
        argv(dx_process::launcher_argv0(), true)
    }

    #[test]
    fn a_remote_cache_error_runs_once_more_without_the_cache() {
        let s = setup();
        let r = cache_runner(&s, &[1, 0], "ERROR: Remote Cache: connection refused\n");
        let status = r.run(&bazel_build(), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(0));
        let calls = r.inner.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], bazel_build());
        assert!(calls[1].ends_with(&strs(&CACHE_OFF_FLAGS)));
        assert_eq!(r.cache_retries(), 1);
        let text = String::from_utf8(s.out.borrow().clone()).unwrap();
        assert!(text.contains("without the remote cache"), "{text}");
    }

    #[test]
    fn lost_outputs_drop_the_action_cache_and_run_once_more_with_the_remote_cache() {
        let s = setup();
        let output_base = s.dir.path().join("ob");
        let action_cache = output_base.join("action_cache");
        std::fs::create_dir_all(&action_cache).unwrap();
        std::fs::write(action_cache.join("action_cache_v20.blaze"), "stale").unwrap();
        let mut r = cache_runner(
            &s,
            &[39, 0],
            "ERROR: /w/BUILD:1:1: Compiling a.c failed: Failed to fetch blobs because of a remote cache error.: /ob/execroot/_main/bazel-out/bin/tool (No such file or directory)\n",
        );
        let workspace = serde_json::json!({
            "id": {"workspace": {}},
            "workspaceInfo": {"localExecRoot": output_base.join("execroot").join("_main")},
        });
        r.inner.events = format!("{workspace}\n");
        let status = r.run(&bazel_build(), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(0));
        let calls = r.inner.calls.borrow();
        let launcher = dx_process::launcher_argv0().to_owned();
        assert_eq!(
            *calls,
            vec![
                bazel_build(),
                vec![launcher, "shutdown".to_owned()],
                bazel_build()
            ]
        );
        assert!(!action_cache.exists());
        assert_eq!(r.cache_retries(), 1);
        let text = String::from_utf8(s.out.borrow().clone()).unwrap();
        assert!(text.contains("dropped the action cache"), "{text}");
    }

    #[test]
    fn the_cache_retry_happens_once() {
        let s = setup();
        let r = cache_runner(&s, &[1, 1, 0], "ERROR: Remote Cache: down\n");
        let status = r.run(&bazel_build(), s.dir.path(), &[]).unwrap();
        assert_eq!(status.code, Some(1));
        assert_eq!(r.inner.calls.borrow().len(), 2);
    }

    #[test]
    fn no_cache_retry_without_a_cache_error_a_failure_or_the_opt_in() {
        let s = setup();
        let r = cache_runner(&s, &[1, 0], "ERROR: Compiling x failed\n");
        assert_eq!(
            r.run(&bazel_build(), s.dir.path(), &[]).unwrap().code,
            Some(1)
        );
        assert_eq!(r.inner.calls.borrow().len(), 1);
        let r = cache_runner(&s, &[0], "ERROR: Remote Cache: down\n");
        assert_eq!(
            r.run(&bazel_build(), s.dir.path(), &[]).unwrap().code,
            Some(0)
        );
        assert_eq!(r.inner.calls.borrow().len(), 1);
        let r = cache_runner(&s, &[1, 0], "ERROR: Remote Cache: down\n").with_cache_retry(false);
        assert_eq!(
            r.run(&bazel_build(), s.dir.path(), &[]).unwrap().code,
            Some(1)
        );
        assert_eq!(r.inner.calls.borrow().len(), 1);
        assert_eq!(r.cache_retries(), 0);
    }

    #[test]
    fn query_restarts_only_on_known_stderr() {
        let s = setup();
        let a = argv("bazel", false);
        let q = query(
            &s,
            &[
                (
                    Some(37),
                    "ERROR: could not acquire lock on repo contents cache",
                ),
                (Some(0), ""),
            ],
        );
        assert_eq!(q.run_query(&a, s.dir.path()).unwrap().code, Some(0));
        assert_eq!(q.inner.calls.get(), 2);

        let q = query(
            &s,
            &[
                (Some(37), "Server terminated abruptly (error code: 14)"),
                (Some(0), ""),
            ],
        );
        assert_eq!(q.run_info(&a, s.dir.path()).unwrap().code, Some(0));
        assert_eq!(q.inner.calls.get(), 2);

        let q = query(&s, &[(Some(37), "other"), (Some(0), "")]);
        assert_eq!(q.run_query(&a, s.dir.path()).unwrap().code, Some(37));
        assert_eq!(q.inner.calls.get(), 1);

        let q = query(&s, &[(None, "Server terminated abruptly"), (Some(0), "")]);
        assert_eq!(q.run_query(&a, s.dir.path()).unwrap().code, None);
        assert_eq!(q.inner.calls.get(), 1);
    }
}
