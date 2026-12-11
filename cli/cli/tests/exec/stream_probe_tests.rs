use super::test_support::{closed_pipe, hang_up, reader_gone};
use alloc::ffi::CString;
use core::time::Duration;
use dx_os_sys::process::{Presence, SIGHUP, SIGINT, SIGKILL, SIGTERM, group_of, probe, signal};
#[cfg(target_os = "linux")]
use dx_os_sys::process::{SIGCONT, SIGSTOP, await_stop, queue_unattributed};
use dx_os_sys::spawn;
#[cfg(target_os = "linux")]
use dx_os_sys::tty::foreground_group;
use dx_plan::disk::WARN_BELOW_ENV;
use dx_plan::slots::MAX_SLOTS;
use dx_plan::slots::Slot;
use dx_testing::CommandExt as _;
use std::fs;
use std::io;
#[cfg(target_os = "linux")]
use std::io::Write as _;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
#[cfg(target_os = "linux")]
use std::time::Instant;

const MODULE: &str = "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";
const FAKE_BAZEL: &str = r#"#!/bin/sh
case " $* " in *" query "*|*" cquery "*|*" info "*)
  [ -n "$FAKE_QUERY_PROBE_ARGS" ] || exit 0
  echo "query $$" >> "$FAKE_BAZEL_LOG"
  exec "$FAKE_PROBE" $FAKE_QUERY_PROBE_ARGS ;;
esac
case " $* " in *" build "*|*" run "*|*" test "*) ;; *) exit 0 ;; esac
echo "start $$" >> "$FAKE_BAZEL_LOG"
exec "$FAKE_PROBE" $FAKE_PROBE_ARGS
"#;
const QUERY_WORDS: &[&str] = &["build", "pkg/a.py"];
const GATED_BAZEL: &str = r#"#!/bin/sh
case " $* " in *" build "*|*" run "*) ;; *) exit 0 ;; esac
echo "start $$" >> "$FAKE_BAZEL_LOG"
exec "$FAKE_PROBE" --gate="$FAKE_GATE" --sleep-ms=300000 --exit-code="${FAKE_EXIT:-0}"
"#;
const QUALITY_WORDS: [&[&str]; 2] = [
    &["lint", "//...", "--apply", "--output=json"],
    &["format", "//...", "--apply", "--output=json"],
];
const DELIVERY_WORDS: [&[&str]; 2] = [
    &["generate", "--apply", "--output=json"],
    &["status", "--output=json"],
];

struct Run {
    child: Child,
    log: PathBuf,
    scratch: dx_test_scratch::TempDir,
    stderr: PathBuf,
    stdout: PathBuf,
}

struct Pty {
    #[cfg(target_os = "linux")]
    master: fs::File,
    #[cfg(not(target_os = "linux"))]
    _master: fs::File,
    slave: CString,
}

impl Run {
    fn build_pid(&mut self) -> i32 {
        self.logged_pid("start ")
    }

    fn context(&self) -> String {
        format!(
            "log:\n{}\nstderr:\n{}",
            fs::read_to_string(&self.log).unwrap_or_default(),
            String::from_utf8_lossy(&self.stderr()).replace('\0', "")
        )
    }

    fn dir(&self) -> &Path {
        self.scratch.path()
    }

    fn exit(&mut self) -> ExitStatus {
        match dx_test_wait::child_exits(&mut self.child, Duration::from_secs(40)) {
            Ok(status) => status,
            Err(error) => {
                drop(self.child.kill());
                drop(self.child.wait());
                panic!("dx did not exit: {error}\n{}", self.context());
            }
        }
    }

    fn launch(
        name: &str,
        words: &[&str],
        probe_args: &dyn Fn(&Path) -> String,
        tty: Option<&Pty>,
    ) -> Self {
        let scratch = dx_test_scratch::scratch(name).unwrap();
        let base = scratch.path().to_path_buf();
        let mut command = match tty {
            Some(pty) => {
                let mut session = dx_session(&base, words, &probe_args(&base), "");
                spawn::in_terminal(&mut session, pty.slave.clone());
                session
            }
            None => dx_command(&base, words, &probe_args(&base)),
        };
        Self::spawn(scratch, &mut command)
    }

    fn logged_pid(&mut self, prefix: &str) -> i32 {
        let log = self.log.clone();
        let read = || {
            fs::read_to_string(&log)
                .unwrap_or_default()
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .and_then(|pid| pid.trim().parse::<i32>().ok())
        };
        let child = &mut self.child;
        let mut exited = None;
        let waited = dx_test_wait::watch_until(
            &log,
            &format!("Bazel logging {prefix:?}"),
            Duration::from_secs(30),
            || {
                exited = child.try_wait().ok().flatten();
                read().is_some() || exited.is_some()
            },
        );
        if let Some(pid) = read() {
            return pid;
        }
        if let Some(status) = exited {
            panic!(
                "dx exited ({status:?}) before Bazel logged {prefix:?}\n{}",
                self.context()
            );
        }
        panic!("{waited:?}\n{}", self.context());
    }

    fn query(name: &str, words: &[&str], query_args: &dyn Fn(&Path) -> String) -> Self {
        let scratch = dx_test_scratch::scratch(name).unwrap();
        let base = scratch.path().to_path_buf();
        let mut command = dx_session(&base, words, "", &query_args(&base));
        let _unused = command.process_group(0);
        Self::spawn(scratch, &mut command)
    }

    fn query_pid(&mut self) -> i32 {
        self.logged_pid("query ")
    }

    fn signal(&self, signo: i32) {
        let pid = i32::try_from(self.child.id()).expect("pid fits i32");
        signal(pid, signo).expect("signal delivered");
    }

    fn spawn(scratch: dx_test_scratch::TempDir, command: &mut Command) -> Self {
        let base = scratch.path().to_path_buf();
        let stdout = base.join("stdout");
        let stderr = base.join("stderr");
        let child = command
            .stdout(fs::File::create(&stdout).expect("stdout file"))
            .stderr(fs::File::create(&stderr).expect("stderr file"))
            .spawn()
            .expect("dx starts");
        Self {
            child,
            log: base.join("bazel.log"),
            scratch,
            stderr,
            stdout,
        }
    }

    fn start(name: &str, words: &[&str], probe_args: &dyn Fn(&Path) -> String) -> Self {
        Self::launch(name, words, probe_args, None)
    }

    fn stderr(&self) -> Vec<u8> {
        fs::read(&self.stderr).unwrap_or_default()
    }

    fn stdout(&self) -> Vec<u8> {
        fs::read(&self.stdout).unwrap_or_default()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            drop(self.child.kill());
            drop(self.child.wait());
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, Copy)]
enum Sender {
    BuildGroup,
    GroupKill,
    Kill,
    Tty,
    Unattributed,
}

fn dx_binary() -> PathBuf {
    dx_testing::runfiles_root().join("cli/cli/dx")
}

fn dx_command(base: &Path, words: &[&str], probe_args: &str) -> Command {
    let mut command = dx_session(base, words, probe_args, "");
    let _unused = command.process_group(0);
    command
}

fn dx_session(base: &Path, words: &[&str], probe_args: &str, query_args: &str) -> Command {
    let workspace = base.join("ws");
    let bin = base.join("bin");
    let tmp = base.join("tmp");
    for dir in [&workspace, &bin, &tmp, &workspace.join(".dx")] {
        fs::create_dir_all(dir).expect("probe dir");
    }
    if !workspace.join("MODULE.bazel").exists() {
        fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
    }
    fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
    fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
    fs::create_dir_all(workspace.join("pkg")).expect("pkg dir");
    fs::write(workspace.join("pkg/BUILD.bazel"), "").expect("pkg build file");
    fs::write(workspace.join("pkg/a.py"), "x = 1\n").expect("pkg source");
    dx_testing::empty_git_repo(&workspace);
    let bazel = bin.join("bazel");
    dx_testing::executable_script(&bazel, FAKE_BAZEL);
    let log = base.join("bazel.log");
    fs::write(&log, "").expect("log");
    let mut command = Command::new(dx_binary());
    let _unused = command
        .args(words)
        .current_dir(&workspace)
        .env_clear()
        .env("PATH", bin.as_os_str())
        .env("HOME", base)
        .env("DX_BUILD_SLOTS", "auto")
        .env("TMPDIR", &tmp)
        .env(WARN_BELOW_ENV, "0")
        .env("FAKE_BAZEL_LOG", &log)
        .env("FAKE_PROBE", dx_testing::process_probe())
        .env("FAKE_PROBE_ARGS", probe_args)
        .env("FAKE_QUERY_PROBE_ARGS", query_args)
        .stdin(Stdio::null());
    command
}

fn open_pty() -> Pty {
    let (master, slave) = dx_os_sys::tty::open_pty().expect("pty");
    Pty {
        #[cfg(target_os = "linux")]
        master: fs::File::from(master),
        #[cfg(not(target_os = "linux"))]
        _master: fs::File::from(master),
        slave,
    }
}

fn group_alive(pgid: i32) -> bool {
    probe(pgid.saturating_neg()) == Presence::Reachable
}

fn kill_group(pgid: i32) {
    drop(signal(pgid.saturating_neg(), SIGKILL));
}

fn json_events(stdout: &[u8]) -> Vec<serde_json::Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}")))
        .collect()
}

fn finished_exit(events: &[serde_json::Value]) -> Option<i64> {
    events
        .iter()
        .find(|event| event["event"] == "command_finished")
        .and_then(|event| event["exit_code"].as_i64())
}

fn run_dirs(run: &Run) -> Vec<PathBuf> {
    run_dirs_in(run.dir())
}

fn run_dirs_in(base: &Path) -> Vec<PathBuf> {
    fs::read_dir(base.join("tmp"))
        .expect("probe tmp")
        .map(|entry| entry.expect("tmp entry").path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("dx-run-"))
        })
        .collect()
}

fn zeros(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |count, &byte| count + usize::from(byte == 0))
}

#[test]
fn large_streaming_output_reaches_stdout_in_text_and_stderr_in_json() {
    let probe = |_: &Path| "--stdout-bytes=4194304".to_owned();
    let mut text = Run::start("dx-stream-text-", &["build", "//..."], &probe);
    assert_eq!(text.exit().code(), Some(0i32), "{}", text.context());
    assert_eq!(zeros(&text.stdout()), 0x0040_0000);
    assert_eq!(zeros(&text.stderr()), 0);
    assert_eq!(run_dirs(&text), Vec::<PathBuf>::new());

    let mut json = Run::start(
        "dx-stream-json-",
        &["build", "//...", "--output=json"],
        &probe,
    );
    assert_eq!(json.exit().code(), Some(0i32), "{}", json.context());
    assert_eq!(zeros(&json.stderr()), 0x0040_0000);
    assert_eq!(finished_exit(&json_events(&json.stdout())), Some(0));
    assert_eq!(run_dirs(&json), Vec::<PathBuf>::new());
}

#[test]
fn a_failed_build_keeps_its_status_and_reports_it() {
    let probe = |_: &Path| "--stderr-text=boom --exit-code=3".to_owned();
    let mut text = Run::start("dx-stream-fail-", &["build", "//..."], &probe);
    assert_eq!(text.exit().code(), Some(3i32), "{}", text.context());
    assert!(String::from_utf8_lossy(&text.stderr()).contains("boom"));

    let mut json = Run::start(
        "dx-stream-fail-json-",
        &["build", "//...", "--output=json"],
        &probe,
    );
    assert_eq!(json.exit().code(), Some(3i32), "{}", json.context());
    let events = json_events(&json.stdout());
    assert!(
        events.iter().any(|event| event["code"] == "bazel_failed"),
        "{events:?}"
    );
    assert_eq!(finished_exit(&events), Some(3));
}

#[test]
fn a_closed_stdout_ends_the_run_promptly() {
    for (words, want) in [
        (&["build", "//..."][..], Some(141i32)),
        (&["build", "//...", "--output=json"][..], Some(141i32)),
    ] {
        let scratch = dx_test_scratch::scratch("dx-stream-pipe-").unwrap();
        let writer = closed_pipe();
        let status = dx_command(scratch.path(), words, "--stdout-bytes=8388608")
            .stdout(writer)
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
            })
            .expect("dx runs");
        assert_eq!(status.code(), want, "{words:?}: {status:?}");
    }
}

#[test]
fn a_stop_signal_to_dx_alone_stops_the_build_and_its_descendants() {
    for signo in [SIGINT, SIGTERM, SIGHUP] {
        for words in [
            &["build", "//..."][..],
            &["build", "//...", "--output=json"][..],
        ] {
            let mut run = Run::start("dx-stream-stop-", words, &|dir| {
                format!(
                    "--spawn-descendant --descendant-sleep-ms=30000 --descendant-alive-lock={} --descendant-marker={} --marker={}",
                    dir.join("descendant.alive").display(),
                    dir.join("descendant").display(),
                    dir.join("build").display()
                )
            });
            let build = run.build_pid();
            let alive = run.dir().join("descendant.alive");
            wait_for_file(&mut run, &alive);
            assert!(group_alive(build), "{}", run.context());
            assert_eq!(run_dirs(&run).len(), 1, "{}", run.context());
            run.signal(signo);
            let status = run.exit();
            let alive_4 = group_alive(build);
            kill_group(build);
            assert_eq!(
                status.signal(),
                Some(signo),
                "{signo} {words:?}: {status:?}\n{}",
                run.context()
            );
            assert!(!alive_4, "{signo} {words:?}: owned processes survived");
            assert!(!run.dir().join("descendant").exists());
            assert!(!run.dir().join("build").exists());
            assert_eq!(
                run_dirs(&run),
                Vec::<PathBuf>::new(),
                "{signo} {words:?}: the run temp dir must be removed"
            );
            if words.contains(&"--output=json") {
                assert_eq!(finished_exit(&json_events(&run.stdout())), None);
            }
        }
    }
}

#[test]
fn a_stop_signal_to_dx_alone_stops_a_hanging_query_and_its_descendants() {
    for signo in [SIGINT, SIGTERM, SIGHUP] {
        let mut run = Run::query("dx-stream-query-stop-", QUERY_WORDS, &|dir| {
            format!(
                "--spawn-descendant --descendant-sleep-ms=30000 --descendant-alive-lock={} --descendant-marker={} --marker={}",
                dir.join("descendant.alive").display(),
                dir.join("descendant").display(),
                dir.join("query").display()
            )
        });
        let query = run.query_pid();
        let alive = run.dir().join("descendant.alive");
        wait_for_file(&mut run, &alive);
        assert!(group_alive(query), "{}", run.context());
        assert_eq!(
            group_of(query).expect("getpgid"),
            query,
            "the query must lead its own group\n{}",
            run.context()
        );
        run.signal(signo);
        let status = run.exit();
        let alive_3 = group_alive(query);
        kill_group(query);
        assert_eq!(
            status.signal(),
            Some(signo),
            "{signo}: {status:?}\n{}",
            run.context()
        );
        assert!(!alive_3, "{signo}: the query group survived");
        assert!(!run.dir().join("descendant").exists());
        assert!(!run.dir().join("query").exists());
        assert_eq!(
            run_dirs(&run),
            Vec::<PathBuf>::new(),
            "{signo}: the run temp dir must be removed"
        );
        assert_eq!(bazel_starts(run.dir()), 0, "{}", run.context());
    }
}

fn run_until<F: Fn(&Run) -> bool>(run: &mut Run, path: &Path, what: &str, done: F) {
    let mut exited = None;
    let waited = dx_test_wait::watch_until(path, what, Duration::from_secs(30), || {
        if done(run) {
            return true;
        }
        exited = run.child.try_wait().ok().flatten();
        exited.is_some()
    });
    if let Some(status) = exited.filter(|_| !done(run)) {
        panic!("dx exited ({status:?}) early\n{}", run.context());
    }
    assert!(waited.is_ok(), "{waited:?}\n{}", run.context());
}

fn wait_for_file(run: &mut Run, path: &Path) {
    run_until(run, path, &format!("{} appearing", path.display()), |_| {
        path.exists()
    });
}

fn recorded_groups(run: &Run) -> Vec<i32> {
    let prefix = format!("{}-", run.child.id());
    fs::read_dir(run.dir().join("ws/.dx/local/leases/process-groups"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .filter_map(|text| text.split_whitespace().next()?.parse().ok())
        .collect()
}

fn wait_for_lease(run: &mut Run, pgid: i32) {
    assert!(
        !cfg!(target_os = "linux") || recorded_groups(run).contains(&pgid),
        "no lease records group {pgid} while it runs\n{}",
        run.context()
    );
    let groups = run.dir().join("ws/.dx/local/leases/process-groups/group");
    run_until(
        run,
        &groups,
        &format!("a lease recording group {pgid}"),
        |current| recorded_groups(current).contains(&pgid),
    );
}

fn wait_until_exited(pid: i32) {
    let pid_2 = u32::try_from(pid).expect("pid fits u32");
    let gone = dx_test_wait::pid_gone(pid_2, Duration::from_secs(30));
    assert!(gone.is_ok(), "{pid_2} never exited: {gone:?}");
}

#[cfg(target_os = "linux")]
fn wait_until_stopped(pid: i32) {
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(30))
        .unwrap_or_else(Instant::now);
    loop {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat.rsplit_once(") ").map(|(_, rest)| rest.chars().next());
        if state == Some(Some('T')) {
            return;
        }
        assert!(Instant::now() < deadline, "{pid} never stopped: {stat}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(target_os = "linux")]
fn a_terminal_child_gets_sigint_once(sender: Sender) {
    let pty = open_pty();
    let mut run = Run::launch(
        "dx-stream-tty-",
        &["build", "//..."],
        &|dir| {
            format!(
                "--detached-descendant --descendant-count-sigint={} --descendant-alive-lock={} --descendant-sleep-ms=30000 --sleep-ms=30000",
                dir.join("sigint").display(),
                dir.join("descendant.alive").display()
            )
        },
        Some(&pty),
    );
    let build = run.build_pid();
    let log = run.dir().join("sigint");
    wait_for_file(&mut run, &log);
    let build_pgid = assert_foreground_build(&run, &pty, build);
    match sender {
        Sender::Tty => (&pty.master).write_all(b"\x03").expect("ctrl-c"),
        Sender::Kill => {
            run.signal(SIGINT);
        }
        Sender::GroupKill => signal(
            i32::try_from(run.child.id())
                .expect("pid fits i32")
                .saturating_neg(),
            SIGINT,
        )
        .expect("group SIGINT"),
        Sender::BuildGroup => {
            signal(build_pgid.saturating_neg(), SIGINT).expect("build group SIGINT");
        }
        Sender::Unattributed => {
            queue_unattributed(i32::try_from(run.child.id()).expect("pid fits i32"), SIGINT)
                .expect("rt_sigqueueinfo");
        }
    }
    let expected = b"I";
    let status = run.exit();
    let counted = fs::read(&log).expect("sigint log");
    drop(signal(build_pgid.saturating_neg(), SIGKILL));
    assert!(
        wait_until_gone(
            build,
            Duration::from_secs(5),
            &[run.dir().join("descendant.alive").as_path()]
        ),
        "{sender:?}: the terminal group survived SIGKILL"
    );
    assert_eq!(
        status.signal(),
        Some(SIGINT),
        "{sender:?}: {status:?}\n{}",
        run.context()
    );
    assert_eq!(
        counted,
        expected,
        "{sender:?}: wrong SIGINT count\n{}",
        run.context()
    );
    assert_eq!(run_dirs(&run), Vec::<PathBuf>::new(), "{sender:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_child_gets_sigint_once_from_tty() {
    a_terminal_child_gets_sigint_once(Sender::Tty);
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_child_gets_sigint_once_from_kill() {
    a_terminal_child_gets_sigint_once(Sender::Kill);
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_child_gets_sigint_once_from_group_kill() {
    a_terminal_child_gets_sigint_once(Sender::GroupKill);
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_child_gets_sigint_once_from_build_group() {
    a_terminal_child_gets_sigint_once(Sender::BuildGroup);
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_child_gets_sigint_once_from_unattributed() {
    a_terminal_child_gets_sigint_once(Sender::Unattributed);
}

#[cfg(target_os = "linux")]
fn assert_foreground_build(run: &Run, pty: &Pty, build: i32) -> i32 {
    let build_pgid = group_of(build).expect("getpgid");
    assert_ne!(
        build_pgid,
        i32::try_from(run.child.id()).expect("pid fits i32"),
        "the build must leave dx's group\n{}",
        run.context()
    );
    assert_eq!(
        build_pgid,
        foreground_group(&pty.master).expect("tcgetpgrp"),
        "the build's group must hold the terminal\n{}",
        run.context()
    );
    build_pgid
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_build_resumes_after_ctrl_z() {
    let pty = open_pty();
    let mut run = Run::launch(
        "dx-stream-tty-stop-",
        &["build", "//..."],
        &|dir| {
            format!(
                "--count-sigint={} --gate={} --sleep-ms=30000",
                dir.join("sigint").display(),
                dir.join("gate").display()
            )
        },
        Some(&pty),
    );
    let build = run.build_pid();
    let log = run.dir().join("sigint");
    wait_for_file(&mut run, &log);
    let _unused = assert_foreground_build(&run, &pty, build);
    let dx = i32::try_from(run.child.id()).expect("pid fits i32");
    signal(dx, SIGSTOP).expect("SIGSTOP");
    let stopped = dx_test_wait::within("dx stopping", Duration::from_secs(30), move || {
        await_stop(dx).ok().flatten()
    });
    assert_eq!(stopped, Ok(Some(SIGSTOP)), "{}", run.context());
    (&pty.master).write_all(b"\x1a").expect("ctrl-z");
    wait_until_stopped(build);
    fs::write(run.dir().join("gate"), b"").expect("open the gate");
    signal(dx, SIGCONT).expect("SIGCONT");
    let status = run.exit();
    assert_eq!(status.code(), Some(0i32), "{status:?}\n{}", run.context());
    assert!(wait_until_gone(build, Duration::from_secs(5), &[]));
}

#[test]
fn the_terminal_returns_to_dx_after_a_build() {
    let pty = open_pty();
    let scratch = dx_test_scratch::scratch("dx-stream-tty-return-").unwrap();
    let base = scratch.path().to_path_buf();
    let session = dx_session(&base, &["build", "//..."], "", "");
    let script = format!(
        "{} build //... && exec {} --require-foreground",
        dx_binary().display(),
        dx_testing::process_probe().display()
    );
    let mut command = Command::new("/bin/sh");
    let _unused = command.arg("-c").arg(script).stdin(Stdio::null());
    let _unused_2 = command.current_dir(session.get_current_dir().expect("workspace"));
    let _unused_3 = command.env_clear();
    for (key, value) in session.get_envs() {
        if let Some(env_value) = value {
            let _unused_4 = command.env(key, env_value);
        }
    }
    spawn::in_terminal(&mut command, pty.slave);
    let mut run = Run::spawn(scratch, &mut command);
    let status = run.exit();
    assert_eq!(status.code(), Some(0i32), "{status:?}\n{}", run.context());
}

fn wait_until_gone(leader: i32, within: Duration, locks: &[&Path]) -> bool {
    u32::try_from(leader).is_ok_and(|pid| dx_test_wait::pid_gone(pid, within).is_ok())
        && locks
            .iter()
            .all(|lock| dx_test_wait::lock_free(lock, within).is_ok())
}

#[cfg(target_os = "linux")]
#[test]
fn killing_dx_stops_the_test_it_started() {
    let mut run = Run::start("dx-stream-kill-", &["test", "//..."], &|dir| {
        format!(
            "--sleep-ms=30000 --alive-lock={} --marker={}",
            dir.join("build.alive").display(),
            dir.join("build").display()
        )
    });
    let build = run.build_pid();
    let alive = run.dir().join("build.alive");
    wait_for_file(&mut run, &alive);
    assert!(group_alive(build), "{}", run.context());
    run.signal(SIGKILL);
    let status = run.exit();
    let gone = wait_until_gone(build, Duration::from_secs(10), &[]);
    kill_group(build);
    assert_eq!(status.signal(), Some(SIGKILL), "{status:?}");
    assert!(gone, "the test survived a killed dx");
    assert!(!run.dir().join("build").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn killing_dx_stops_the_query_it_started() {
    let mut run = Run::query("dx-stream-query-kill-", QUERY_WORDS, &|dir| {
        format!(
            "--sleep-ms=30000 --alive-lock={} --marker={}",
            dir.join("query.alive").display(),
            dir.join("query").display()
        )
    });
    let query = run.query_pid();
    let alive = run.dir().join("query.alive");
    wait_for_file(&mut run, &alive);
    assert!(group_alive(query), "{}", run.context());
    run.signal(SIGKILL);
    let status = run.exit();
    let gone = wait_until_gone(query, Duration::from_secs(10), &[]);
    kill_group(query);
    assert_eq!(status.signal(), Some(SIGKILL), "{status:?}");
    assert!(gone, "the query survived a killed dx");
    assert!(!run.dir().join("query").exists());
}

#[test]
fn the_next_run_stops_what_a_killed_dx_left_behind_from_a_query() {
    for json in [false, true] {
        let mut words = QUERY_WORDS.to_vec();
        if json {
            words.push("--output=json");
        }
        let mut run = Run::query("dx-stream-query-leftover-", &words, &|dir| {
            format!(
                "--spawn-descendant --descendant-sleep-ms=30000 --descendant-alive-lock={} --descendant-marker={}",
                dir.join("descendant.alive").display(),
                dir.join("descendant").display()
            )
        });
        let query = run.query_pid();
        let alive = run.dir().join("descendant.alive");
        wait_for_file(&mut run, &alive);
        wait_for_lease(&mut run, query);
        run.signal(SIGKILL);
        let _status = run.exit();
        assert!(group_alive(query), "the descendant should outlive dx");
        let mut next_words = vec!["build", "//..."];
        if json {
            next_words.push("--output=json");
        }
        let next = dx_command(run.dir(), &next_words, "")
            .run_output()
            .expect("next dx runs");
        let gone = wait_until_gone(query, Duration::from_secs(10), &[alive.as_path()]);
        kill_group(query);
        assert_eq!(next.status.code(), Some(0i32), "{next:?}");
        assert!(
            gone,
            "json={json}: leftovers survived the next run\n{}\nreaped.log:\n{}",
            String::from_utf8_lossy(&next.stderr),
            fs::read_to_string(
                run.dir()
                    .join("ws/.dx/local/leases/process-groups/reaped.log")
            )
            .unwrap_or_default()
        );
        let stderr = String::from_utf8_lossy(&next.stderr);
        assert!(
            stderr.contains("stopped leftover process group"),
            "{stderr}"
        );
        if json {
            let events = json_events(&next.stdout);
            assert!(
                events
                    .iter()
                    .any(|event| event["code"] == "orphan_process_group_stopped"),
                "{events:?}"
            );
            assert_eq!(finished_exit(&events), Some(0));
        }
        assert!(!run.dir().join("descendant").exists());
    }
}

#[test]
fn the_next_run_stops_what_a_killed_dx_left_behind() {
    for words in [
        &["test", "//..."][..],
        &["test", "//...", "--output=json"][..],
    ] {
        let mut run = Run::start("dx-stream-leftover-", words, &|dir| {
            format!(
                "--spawn-descendant --descendant-sleep-ms=30000 --descendant-alive-lock={} --descendant-marker={}",
                dir.join("descendant.alive").display(),
                dir.join("descendant").display()
            )
        });
        let build = run.build_pid();
        let alive = run.dir().join("descendant.alive");
        wait_for_file(&mut run, &alive);
        run.signal(SIGKILL);
        let _status = run.exit();
        let leftover_dirs = run_dirs(&run);
        assert_eq!(leftover_dirs.len(), 1, "{leftover_dirs:?}");
        assert!(group_alive(build), "the descendant should outlive dx");
        let next_words: Vec<&str> = words
            .iter()
            .map(|word| if *word == "test" { "build" } else { word })
            .collect();
        let next = dx_command(run.dir(), &next_words, "")
            .run_output()
            .expect("next dx runs");
        let gone = wait_until_gone(build, Duration::from_secs(10), &[alive.as_path()]);
        kill_group(build);
        assert_eq!(next.status.code(), Some(0i32), "{next:?}");
        assert!(
            gone,
            "{words:?}: leftovers survived the next run\n{}\nreaped.log:\n{}",
            String::from_utf8_lossy(&next.stderr),
            fs::read_to_string(
                run.dir()
                    .join("ws/.dx/local/leases/process-groups/reaped.log")
            )
            .unwrap_or_default()
        );
        for dir in &leftover_dirs {
            assert!(!dir.exists(), "{} must be swept", dir.display());
        }
        let stderr = String::from_utf8_lossy(&next.stderr);
        assert!(
            stderr.contains("stopped leftover process group"),
            "{stderr}"
        );
        if words.contains(&"--output=json") {
            let events = json_events(&next.stdout);
            assert_eq!(events[0]["event"], "command_started", "{events:?}");
            assert!(
                events
                    .iter()
                    .skip(1)
                    .any(|event| event["code"] == "orphan_process_group_stopped"),
                "{events:?}"
            );
            assert_eq!(finished_exit(&events), Some(0));
        }
        let quiet = dx_command(run.dir(), &next_words, "")
            .run_output()
            .expect("quiet dx runs");
        assert!(
            !String::from_utf8_lossy(&quiet.stderr).contains("leftover"),
            "a second run must find nothing"
        );
    }
}

#[test]
fn a_stop_after_bazel_exits_reaps_the_descendant_holding_stdout() {
    let mut run = Run::start(
        "dx-stream-linger-",
        &["build", "//...", "--output=json"],
        &|dir| {
            format!(
                "--stdout-text=early --detached-descendant --descendant-sleep-ms=30000 --descendant-alive-lock={} --descendant-marker={}",
                dir.join("descendant.alive").display(),
                dir.join("descendant").display()
            )
        },
    );
    let build = run.build_pid();
    let alive = run.dir().join("descendant.alive");
    wait_for_file(&mut run, &alive);
    wait_until_exited(build);
    run.signal(SIGTERM);
    let status = run.exit();
    let alive_2 = group_alive(build);
    kill_group(build);
    assert_eq!(status.signal(), Some(SIGTERM), "{}", run.context());
    assert!(!alive_2, "the descendant holding stdout survived");
    assert!(!run.dir().join("descendant").exists());
    assert!(String::from_utf8_lossy(&run.stderr()).contains("early"));
    assert_eq!(finished_exit(&json_events(&run.stdout())), None);
}

#[test]
fn stopping_one_worktree_leaves_another_running() {
    let mut stopped = Run::start("dx-stream-one-", &["build", "//..."], &|dir| {
        format!("--sleep-ms=30000 --marker={}", dir.join("build").display())
    });
    let mut kept = Run::start("dx-stream-two-", &["build", "//..."], &|dir| {
        format!(
            "--gate={} --sleep-ms=30000 --marker={}",
            dir.join("gate").display(),
            dir.join("build").display()
        )
    });
    let stopped_build = stopped.build_pid();
    let kept_build = kept.build_pid();
    stopped.signal(SIGTERM);
    let status = stopped.exit();
    let stopped_alive = group_alive(stopped_build);
    kill_group(stopped_build);
    assert_eq!(status.signal(), Some(SIGTERM), "{}", stopped.context());
    assert!(!stopped_alive);
    assert!(
        group_alive(kept_build),
        "the other worktree's build was hit"
    );
    fs::write(kept.dir().join("gate"), b"").expect("open the gate");
    assert_eq!(kept.exit().code(), Some(0i32), "{}", kept.context());
    assert!(kept.dir().join("build").exists());
    assert!(!stopped.dir().join("build").exists());
}

fn gated_command(base: &Path, exit: i32) -> (Command, PathBuf) {
    gated_words(base, exit, &["build", "//...", "--output=json"])
}

fn gated_words(base: &Path, exit: i32, words: &[&str]) -> (Command, PathBuf) {
    let mut command = dx_command(base, words, "");
    let bazel = base.join("bin/bazel");
    dx_testing::executable_script(&bazel, GATED_BAZEL);
    let gate = base.join("gate");
    let _unused = command
        .env("FAKE_GATE", &gate)
        .env("FAKE_EXIT", exit.to_string());
    (command, gate)
}

fn bazel_starts(base: &Path) -> usize {
    fs::read_to_string(base.join("bazel.log"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with("start "))
        .count()
}

#[test]
fn hang_up_waits_for_every_reader_copy() {
    let (reader, writer) = io::pipe().expect("pipe");
    let mut holder = Command::new("cat")
        .stdin(reader.try_clone().expect("reader clone"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("cat starts");
    let observer = writer.try_clone().expect("writer clone");
    let waiter = thread::spawn(move || hang_up(reader, &writer));
    assert!(
        !reader_gone(&observer, Duration::ZERO),
        "the pipe read as closed while the child held the read end"
    );
    holder.kill().expect("kill cat");
    let _unused = holder.wait().expect("cat exits");
    waiter
        .join()
        .expect("hang_up returns once the child is gone");
    assert!(reader_gone(&observer, Duration::ZERO));
}

#[test]
fn a_stdout_closed_before_the_start_event_starts_no_bazel() {
    let scratch = dx_test_scratch::scratch("dx-stream-nostart-").unwrap();
    let writer = closed_pipe();
    let (mut command, gate) = gated_command(scratch.path(), 0);
    fs::write(gate, "").expect("gate open");
    let status = command
        .stdout(writer)
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| {
            dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
        })
        .expect("dx runs");
    assert_eq!(status.code(), Some(141i32), "{status:?}");
    assert_eq!(bazel_starts(scratch.path()), 0);
}

#[test]
fn an_ignored_hangup_does_not_stop_dx() {
    let scratch = dx_test_scratch::scratch("dx-stream-nohup-").unwrap();
    let (mut command, gate) = gated_command(scratch.path(), 0);
    spawn::ignore_signal(&mut command, SIGHUP);
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("dx starts");
    let started = dx_test_wait::watch_until(
        &scratch.path().join("bazel.log"),
        "bazel starting",
        Duration::from_secs(30),
        || bazel_starts(scratch.path()) > 0,
    );
    assert!(started.is_ok(), "{started:?}");
    assert_eq!(bazel_starts(scratch.path()), 1);
    signal(i32::try_from(child.id()).expect("pid fits i32"), SIGHUP).expect("SIGHUP");
    fs::write(&gate, "").expect("gate open");
    let status = child.wait().expect("dx exits");
    assert_eq!(status.code(), Some(0i32), "{status:?}");
}

#[test]
fn a_stdout_closed_after_the_start_event_fails_the_completion() {
    use std::io::Read as _;
    for (child_exit, want) in [(0i32, 141i32), (3i32, 3i32)] {
        let scratch = dx_test_scratch::scratch("dx-stream-closed-").unwrap();
        let (mut reader, writer) = io::pipe().expect("pipe");
        let probe = writer.try_clone().expect("pipe clone");
        let (mut command, gate) = gated_command(scratch.path(), child_exit);
        let stderr = scratch.path().join("stderr");
        let mut child = command
            .stdout(writer)
            .stderr(fs::File::create(&stderr).expect("stderr file"))
            .spawn()
            .expect("dx starts");
        drop(command);
        let mut received = Vec::new();
        let mut byte = [0u8; 1];
        while !received.ends_with(b"\n") {
            reader.read_exact(&mut byte).expect("start event arrives");
            received.push(byte[0]);
        }
        hang_up(reader, &probe);
        drop(probe);
        fs::write(&gate, "").expect("gate open");
        let status = child.wait().expect("dx exits");
        let events = json_events(&received);
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["event"], "command_started");
        assert_eq!(status.code(), Some(want), "{status:?}");
        assert_eq!(bazel_starts(scratch.path()), 1);
        if child_exit != 0i32 {
            let text = fs::read_to_string(&stderr).unwrap_or_default();
            assert!(text.contains("keeping exit 3"), "{text}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_failing_destination_is_an_operational_failure() {
    let scratch = dx_test_scratch::scratch("dx-stream-full-").unwrap();
    let (mut command, gate) = gated_command(scratch.path(), 0);
    fs::write(gate, "").expect("gate open");
    let status = command
        .stdout(
            fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .expect("/dev/full"),
        )
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| {
            dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
        })
        .expect("dx runs");
    assert_eq!(status.code(), Some(1i32), "{status:?}");
    assert_eq!(bazel_starts(scratch.path()), 0);
}

fn write_source(base: &Path) -> PathBuf {
    let source = base.join("ws/a.py");
    fs::write(&source, "x = 1\n").expect("source");
    source
}

#[test]
fn quality_with_stdout_closed_before_the_start_event_starts_nothing() {
    for words in QUALITY_WORDS {
        let scratch = dx_test_scratch::scratch("dx-quality-nostart-").unwrap();
        let writer = closed_pipe();
        let (mut command, gate) = gated_words(scratch.path(), 0, words);
        let source = write_source(scratch.path());
        fs::write(gate, "").expect("gate open");
        let status = command
            .stdout(writer)
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
            })
            .expect("dx runs");
        assert_eq!(status.code(), Some(141i32), "{words:?} {status:?}");
        assert_eq!(bazel_starts(scratch.path()), 0, "{words:?}");
        assert_eq!(fs::read_to_string(source).expect("source"), "x = 1\n");
    }
}

#[test]
fn quality_with_stdout_closed_after_the_start_event_ends_with_141() {
    use std::io::Read as _;
    for words in QUALITY_WORDS {
        let scratch = dx_test_scratch::scratch("dx-quality-closed-").unwrap();
        let (mut reader, writer) = io::pipe().expect("pipe");
        let probe = writer.try_clone().expect("pipe clone");
        let (mut command, gate) = gated_words(scratch.path(), 0, words);
        let source = write_source(scratch.path());
        let mut child = command
            .stdout(writer)
            .stderr(Stdio::null())
            .spawn()
            .expect("dx starts");
        drop(command);
        let mut received = Vec::new();
        let mut byte = [0u8; 1];
        while !received.ends_with(b"\n") {
            reader.read_exact(&mut byte).expect("start event arrives");
            received.push(byte[0]);
        }
        hang_up(reader, &probe);
        drop(probe);
        fs::write(&gate, "").expect("gate open");
        let status = child.wait().expect("dx exits");
        let events = json_events(&received);
        assert_eq!(events.len(), 1, "{words:?} {events:?}");
        assert_eq!(events[0]["event"], "command_started");
        assert_eq!(status.code(), Some(141i32), "{words:?} {status:?}");
        assert_eq!(bazel_starts(scratch.path()), 1);
        assert_eq!(fs::read_to_string(source).expect("source"), "x = 1\n");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn quality_with_a_failing_destination_starts_nothing() {
    for words in QUALITY_WORDS {
        let scratch = dx_test_scratch::scratch("dx-quality-full-").unwrap();
        let (mut command, gate) = gated_words(scratch.path(), 0, words);
        let source = write_source(scratch.path());
        fs::write(gate, "").expect("gate open");
        let status = command
            .stdout(
                fs::OpenOptions::new()
                    .write(true)
                    .open("/dev/full")
                    .expect("/dev/full"),
            )
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
            })
            .expect("dx runs");
        assert_eq!(status.code(), Some(1i32), "{words:?} {status:?}");
        assert_eq!(bazel_starts(scratch.path()), 0, "{words:?}");
        assert_eq!(fs::read_to_string(source).expect("source"), "x = 1\n");
    }
}

#[test]
fn generate_and_adoption_with_stdout_closed_start_nothing() {
    for words in DELIVERY_WORDS {
        let scratch = dx_test_scratch::scratch("dx-delivery-closed-").unwrap();
        let writer = closed_pipe();
        let (mut command, gate) = gated_words(scratch.path(), 0, words);
        fs::write(gate, "").expect("gate open");
        let status = command
            .stdout(writer)
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
            })
            .expect("dx runs");
        assert_eq!(status.code(), Some(141i32), "{words:?} {status:?}");
        assert_eq!(bazel_starts(scratch.path()), 0, "{words:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn generate_and_adoption_with_a_failing_destination_start_nothing() {
    for words in DELIVERY_WORDS {
        let scratch = dx_test_scratch::scratch("dx-delivery-full-").unwrap();
        let (mut command, gate) = gated_words(scratch.path(), 0, words);
        fs::write(gate, "").expect("gate open");
        let status = command
            .stdout(
                fs::OpenOptions::new()
                    .write(true)
                    .open("/dev/full")
                    .expect("/dev/full"),
            )
            .stderr(Stdio::null())
            .spawn()
            .map(|mut child| {
                dx_test_wait::child_exits(&mut child, Duration::from_secs(60)).expect("dx exits")
            })
            .expect("dx runs");
        assert_eq!(status.code(), Some(1i32), "{words:?} {status:?}");
        assert_eq!(bazel_starts(scratch.path()), 0, "{words:?}");
    }
}

fn hold_all_slots(base: &Path) -> Vec<Slot> {
    let slots = base.join(".cache/dx/slots");
    fs::create_dir_all(&slots).expect("slot dir");
    std::iter::repeat_with(|| {
        dx_plan::slots::acquire(&slots, MAX_SLOTS, "other-tree", &mut |_| {}).expect("slot")
    })
    .take(MAX_SLOTS)
    .collect()
}

fn spawn_waiting(base: &Path, words: &[&str]) -> (Child, PathBuf, PathBuf) {
    let stdout = base.join("stdout");
    let stderr = base.join("stderr");
    let mut child = dx_command(base, words, "")
        .stdout(fs::File::create(&stdout).expect("stdout file"))
        .stderr(fs::File::create(&stderr).expect("stderr file"))
        .spawn()
        .expect("dx starts");
    let waiting = || {
        fs::read_to_string(&stderr)
            .unwrap_or_default()
            .contains("waiting for a build slot")
    };
    let waited = dx_test_wait::watch_until(
        &stderr,
        "dx waiting for a slot",
        Duration::from_secs(30),
        || waiting() || matches!(child.try_wait(), Ok(Some(_))),
    );
    if waited.is_err() || !waiting() {
        drop(child.kill());
        drop(child.wait());
        panic!(
            "dx never waited for a slot {words:?}: {waited:?}\n{}",
            fs::read_to_string(&stderr).unwrap_or_default()
        );
    }
    (child, stdout, stderr)
}

fn write_dependency_sets(base: &Path) {
    let workspace = base.join("ws");
    fs::create_dir_all(workspace.join("app")).expect("app dir");
    fs::write(
        workspace.join("app/Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    )
    .expect("manifest");
    fs::write(workspace.join("app/Cargo.lock"), "version = 4\n").expect("lock");
    fs::write(
        workspace.join("MODULE.bazel"),
        format!("{MODULE}crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//app:Cargo.lock\", cargo_toml = \"//app:Cargo.toml\")\nuse_repo(crate, \"crates\")\n"),
    )
    .expect("module");
}

#[test]
fn a_build_waiting_for_a_slot_starts_with_command_started() {
    let scratch = dx_test_scratch::scratch("dx-stream-slot-").unwrap();
    let base = scratch.path();
    let held = hold_all_slots(base);
    let (mut child, stdout, _) = spawn_waiting(base, &["build", "//...", "--output=json"]);
    drop(held);
    let status = child.wait().expect("dx exits");
    let events = json_events(&fs::read(&stdout).expect("stdout"));
    assert_eq!(status.code(), Some(0i32), "{events:?}");
    assert_eq!(events[0]["event"], "command_started", "{events:?}");
    assert!(
        events[1..]
            .iter()
            .any(|event| event["code"] == "waiting_for_build_slot"),
        "{events:?}"
    );
    assert_eq!(finished_exit(&events), Some(0));
}

#[test]
fn a_stop_signal_during_the_slot_wait_cancels_with_128_plus_signal() {
    let text: &[&str] = &["build", "//..."];
    let json: &[&str] = &["build", "//...", "--output=json"];
    let run_text: &[&str] = &["run", "//demo:app"];
    let run_json: &[&str] = &["run", "//demo:app", "--output=json"];
    let sets_text: &[&str] = &["update", "--apply", "crates"];
    let sets_json: &[&str] = &["update", "--apply", "crates", "--output=json"];
    for signo in [SIGINT, SIGTERM] {
        for (words, configured) in [
            (text, false),
            (json, false),
            (run_text, false),
            (run_json, false),
            (sets_text, true),
            (sets_json, true),
        ] {
            let scratch = dx_test_scratch::scratch("dx-stream-slot-stop-").unwrap();
            let base = scratch.path();
            if configured {
                write_dependency_sets(base);
            }
            let held = hold_all_slots(base);
            let (mut child, stdout, stderr) = spawn_waiting(base, words);
            let pid = i32::try_from(child.id()).expect("pid");
            signal(pid, signo).unwrap_or_else(|err| panic!("{signo} {words:?}: {err}"));
            let exited = dx_test_wait::child_exits(&mut child, Duration::from_secs(10));
            let Ok(status) = exited else {
                drop(child.kill());
                drop(child.wait());
                panic!("dx ignored signal {signo} {words:?}: {exited:?}");
            };
            let err = fs::read_to_string(&stderr).expect("stderr");
            let out = fs::read(&stdout).expect("stdout");
            assert_eq!(
                status.code(),
                Some(128i32 + signo),
                "{signo} {words:?} {status:?}\n{err}"
            );
            assert!(
                err.contains(&format!("dx: cancelled: stopped by signal {signo}")),
                "{signo} {words:?}\n{err}"
            );
            if words.contains(&"--output=json") {
                let events = json_events(&out);
                assert_eq!(
                    finished_exit(&events),
                    Some(i64::from(128i32 + signo)),
                    "{signo} {words:?} {events:?}"
                );
                let finished = events
                    .iter()
                    .filter(|event| event["event"] == "command_finished")
                    .count();
                assert_eq!(finished, 1, "{signo} {words:?} {events:?}");
                let error = events
                    .iter()
                    .position(|event| event["event"] == "error" && event["code"] == "cancelled")
                    .unwrap_or_else(|| panic!("{signo} {words:?} {events:?}"));
                if let Some(notice) = events
                    .iter()
                    .position(|event| event["code"] == "waiting_for_build_slot")
                {
                    assert!(notice < error, "{signo} {words:?} {events:?}");
                }
            }
            assert_eq!(bazel_starts(base), 0, "{signo} {words:?}");
            assert_eq!(
                run_dirs_in(base),
                Vec::<PathBuf>::new(),
                "{signo} {words:?}"
            );
            drop(held);
        }
    }
}
