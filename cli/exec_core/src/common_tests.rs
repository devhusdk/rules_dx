use super::*;

use crate::guidance::EVIDENCE_GAP_NEXT;
use dx_plan::args;
use dx_plan::resolve::QueryResult;
use dx_process::runner::{BinaryLauncher, InheritStdout};

use dx_output::{FinishedCounts, command_finished};
use std::path::PathBuf;
use std::rc::Rc;
struct Flaky {
    calls: usize,
    fail_on: usize,
    kind: io::ErrorKind,
    written: Vec<u8>,
}
impl Write for Flaky {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        if self.calls == self.fail_on {
            return Err(io::Error::new(self.kind, "stdout failed"));
        }
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }
}

type Seen = (Vec<String>, Vec<(String, String)>);

struct ProbeRunner {
    code: Option<i32>,
    free: Option<u64>,
    probed: RefCell<Vec<PathBuf>>,
    seen: Rc<RefCell<Seen>>,
    signal: Option<i32>,
    spawn_error: bool,
}

impl Runner for ProbeRunner {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.probed.borrow_mut().push(path.to_path_buf());
        self.free
    }

    fn run(
        &self,
        argv: &[String],
        _cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        if self.spawn_error {
            return Err(io::Error::other("fake launch failure"));
        }
        *self.seen.borrow_mut() = (
            argv.to_vec(),
            env.iter()
                .map(|entry| {
                    let (key, value) = (&entry.0, &entry.1);
                    ((*key).to_owned(), (*value).to_owned())
                })
                .collect(),
        );
        Ok(dx_process::ChildStatus::new(self.code, self.signal))
    }
}

#[derive(Default)]
struct CallRunner {
    calls: RefCell<Vec<&'static str>>,
}

impl Runner for CallRunner {
    fn run(
        &self,
        _argv: &[String],
        _cwd: &Path,
        _env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        Err(io::Error::other("builds go through run_withdrawable")) // LCOV_EXCL_LINE - reason: the build never takes this path, issue: 8104
    }

    fn run_app(
        &self,
        _argv: &[String],
        _cwd: &Path,
        _env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        _held: &[&File],
    ) -> io::Result<Option<dx_process::ChildStatus>> {
        self.calls.borrow_mut().push("run_app");
        Ok((!withdraw.is_some_and(|withdraw| withdraw()))
            .then_some(dx_process::ChildStatus::new(Some(7), None)))
    }

    fn run_withdrawable(
        &self,
        _argv: &[String],
        _cwd: &Path,
        _env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<dx_process::ChildStatus>> {
        self.calls.borrow_mut().push("run_withdrawable");
        Ok((!withdraw()).then_some(dx_process::ChildStatus::new(Some(7), None)))
    }
}

struct BrokenPipeWriter;

impl Write for BrokenPipeWriter {
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
    }

    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
    }
}

struct FailingWriter;

impl Write for FailingWriter {
    fn flush(&mut self) -> io::Result<()> {
        Err(io::Error::other("boom"))
    }

    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("boom"))
    }
}

struct GitStub {
    code: Option<i32>,
    stderr: &'static [u8],
}

impl QueryRunner for GitStub {
    fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: self.code,
            stdout: Vec::new(),
            stderr: self.stderr.to_vec(),
        })
    }
}

#[test]
fn from_bazel_exit_classifies_every_code() {
    let table = [
        (0i32, false, PhaseKind::Clean),
        (0i32, true, PhaseKind::Clean),
        (1i32, false, PhaseKind::Incomplete),
        (2i32, false, PhaseKind::Selection),
        (3i32, false, PhaseKind::Incomplete),
        (3i32, true, PhaseKind::Findings),
        (4i32, false, PhaseKind::Selection),
        (8i32, false, PhaseKind::Cancelled),
        (33i32, false, PhaseKind::Host),
        (36i32, false, PhaseKind::Host),
        (37i32, false, PhaseKind::Host),
    ];
    for (code, findings, kind) in table {
        assert_eq!(PhaseKind::from_bazel_exit(code, findings), kind, "{code}");
    }
}

#[test]
fn actions_line_formats_action_counts() {
    let tally = ActionTally::default();
    let mut err = Vec::new();
    print_actions(OutputMode::Text { quiet: false }, &tally, &mut err);
    assert!(err.is_empty(), "{err:?}");
    let counts = ActionCounts {
        created: 50,
        executed: 3,
        disk: 1,
        remote: 2,
        local: 4,
        ..ActionCounts::default()
    };
    tally.record(&counts);
    tally.record(&counts);
    print_actions(OutputMode::Json, &tally, &mut err);
    print_actions(OutputMode::Text { quiet: true }, &tally, &mut err);
    assert!(err.is_empty(), "{err:?}");
    print_actions(OutputMode::Text { quiet: false }, &tally, &mut err);
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        "dx: 20 actions, 6 executed, 14 cached (8 local, 2 disk, 4 remote)\n"
    );
}

#[test]
fn phase_effects_touched_counts_changes_and_refusals() {
    assert!(!PhaseEffects::default().touched());
    let applied_only = PhaseEffects {
        applied: 1,
        ..PhaseEffects::default()
    };
    assert!(!applied_only.touched());
    for effects in [
        PhaseEffects {
            changes: 1,
            applied: 1,
            ..PhaseEffects::default()
        },
        PhaseEffects {
            not_applied: 1,
            ..PhaseEffects::default()
        },
    ] {
        assert!(effects.touched(), "{effects:?}");
    }
}

fn flaky(fail_on: usize, kind: io::ErrorKind) -> Flaky {
    Flaky {
        written: Vec::new(),
        calls: 0,
        fail_on,
        kind,
    }
}

#[test]
fn latched_out_refuses_every_write_after_a_broken_pipe() {
    let mut inner = flaky(2, io::ErrorKind::BrokenPipe);
    let mut latched = LatchedOut::new(&mut inner);
    latched.write_all(b"first\n").expect("first write lands");
    assert!(latched.write_all(b"second\n").is_err());
    assert!(latched.write_all(b"third\n").is_err());
    assert!(latched.flush().is_err());
    assert_eq!(latched.exit_code(0), 141i32);
    assert_eq!(inner.written, b"first\n");
    assert_eq!(inner.calls, 2, "nothing reaches stdout after the failure");
}

#[test]
fn latched_out_maps_other_failures_to_operational() {
    let mut inner = flaky(1, io::ErrorKind::Other);
    let mut latched = LatchedOut::new(&mut inner);
    assert!(latched.write_all(b"first\n").is_err());
    assert_eq!(latched.exit_code(0), 1i32);
}

#[test]
fn latched_out_retries_interrupted_writes_and_keeps_the_code() {
    let mut inner = flaky(1, io::ErrorKind::Interrupted);
    let mut latched = LatchedOut::new(&mut inner);
    latched
        .write_all(b"first\n")
        .expect("interrupted writes retry");
    assert_eq!(latched.exit_code(3), 3i32);
    assert_eq!(inner.written, b"first\n");
}

fn bazel_invocation() -> Invocation {
    args::parse(&["build".to_owned(), "//...".to_owned()]).expect("parse")
}

#[test]
fn run_bazel_forwards_argv_and_env_and_returns_the_exit_code() {
    let seen = Rc::new(RefCell::new((Vec::new(), Vec::new())));
    let runner = ProbeRunner {
        code: Some(7i32),
        signal: None,
        spawn_error: false,
        seen: Rc::clone(&seen),
        free: None,
        probed: RefCell::new(Vec::new()),
    };
    let invocation = bazel_invocation();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let argv = vec!["bazel".to_owned(), "build".to_owned(), "//...".to_owned()];
    let code = run_bazel(
        &invocation,
        &mut out,
        &mut err,
        Path::new("/ws"),
        &runner,
        &argv,
        &[("DX_BUILD_MODE", "release")],
    );
    assert_eq!(code, Ok(7i32));
    let seen = seen.borrow();
    assert_eq!(seen.0, argv);
    assert_eq!(
        seen.1,
        vec![("DX_BUILD_MODE".to_owned(), "release".to_owned())]
    );
    assert_eq!(err, Vec::<u8>::new());
}

#[test]
fn a_withdrawable_build_keeps_its_stderr_and_holds_nothing() {
    let runner = CallRunner::default();
    let invocation = bazel_invocation();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let argv = vec!["bazel".to_owned(), "build".to_owned(), "//...".to_owned()];
    let mut build = |withdraw: &dyn Fn() -> bool| {
        run_bazel_withdrawable(
            &invocation,
            &mut out,
            &mut err,
            Path::new("/ws"),
            &runner,
            &argv,
            withdraw,
        )
    };
    assert_eq!(build(&|| false), Ok(Some(7i32)));
    assert_eq!(build(&|| true), Ok(None));
    assert_eq!(*runner.calls.borrow(), ["run_withdrawable"; 2]);
}

#[test]
fn a_withdrawable_app_keeps_its_tty_and_goes_through_run_app() {
    let runner = CallRunner::default();
    let invocation = bazel_invocation();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let argv = vec!["bazel".to_owned(), "run".to_owned(), "//:app".to_owned()];
    let mut app = |withdraw: &dyn Fn() -> bool| {
        run_bazel_app_withdrawable(
            &invocation,
            &mut out,
            &mut err,
            Path::new("/ws"),
            &runner,
            &argv,
            withdraw,
        )
        .map(|exit| exit.map(|exit| exit.code))
    };
    assert_eq!(app(&|| false), Ok(Some(7i32)));
    assert_eq!(app(&|| true), Ok(None));
    assert_eq!(*runner.calls.borrow(), ["run_app"; 2]);
}

#[test]
fn run_bazel_reports_a_spawn_failure_and_asks_the_caller_to_stop() {
    let runner = ProbeRunner {
        code: Some(0i32),
        signal: None,
        spawn_error: true,
        seen: Rc::new(RefCell::new((Vec::new(), Vec::new()))),
        free: None,
        probed: RefCell::new(Vec::new()),
    };
    let invocation = bazel_invocation();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_bazel(
        &invocation,
        &mut out,
        &mut err,
        Path::new("/ws"),
        &runner,
        &["bazel".to_owned()],
        &[],
    );
    assert_eq!(code, Err(operational_code()));
    let err = String::from_utf8(err).expect("utf8");
    assert_eq!(err, launch_failed_text());
}

#[test]
fn run_bazel_reports_a_signalled_bazel_and_asks_the_caller_to_stop() {
    let runner = ProbeRunner {
        code: None,
        signal: None,
        spawn_error: false,
        seen: Rc::new(RefCell::new((Vec::new(), Vec::new()))),
        free: None,
        probed: RefCell::new(Vec::new()),
    };
    let invocation = bazel_invocation();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_bazel(
        &invocation,
        &mut out,
        &mut err,
        Path::new("/ws"),
        &runner,
        &["bazel".to_owned()],
        &[],
    );
    assert_eq!(code, Err(operational_code()));
    let err = String::from_utf8(err).expect("utf8");
    assert_eq!(err, signalled_text());
}

fn launch_failed_text() -> String {
    format!(
        "dx: launch_failed: failed to launch Bazel: fake launch failure\n{}\nnext: install Bazelisk as `bazel` and put it on PATH.\n",
        ErrorCode::LaunchFailed.explanation()
    )
}

fn signalled_text() -> String {
    format!(
        "dx: bazel_signalled: Bazel terminated by signal\n{}\n{}\n",
        ErrorCode::BazelSignalled.explanation(),
        ErrorCode::BazelSignalled.next()
    )
}

fn disk_runner(code: impl Into<Option<i32>>, free: Option<u64>) -> ProbeRunner {
    ProbeRunner {
        code: code.into(),
        signal: None,
        spawn_error: false,
        seen: Rc::new(RefCell::new((Vec::new(), Vec::new()))),
        free,
        probed: RefCell::new(Vec::new()),
    }
}

fn run_on_disk(runner: &ProbeRunner, output: OutputMode) -> (Result<i32, i32>, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let argv = vec![
        "bazel".to_owned(),
        "--output_base=/ob".to_owned(),
        "build".to_owned(),
    ];
    let code = run_bazel_output(
        output,
        &mut out,
        &mut err,
        Path::new("/ws"),
        runner,
        &argv,
        &[],
    );
    (
        code,
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

#[test]
fn run_bazel_app_keeps_exit_36_on_a_nearly_full_disk() {
    for output in [OutputMode::Text { quiet: false }, OutputMode::Json] {
        let runner = disk_runner(36, Some(1 << 20i32));
        let mut invocation = bazel_invocation();
        invocation.output = output;
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run_bazel_app(
            &invocation,
            &mut out,
            &mut err,
            Path::new("/ws"),
            &runner,
            &["bazel".to_owned(), "run".to_owned(), "//app".to_owned()],
            &[],
        );
        assert_eq!(
            code,
            Ok(AppExit {
                code: 36,
                signal: None
            })
        );
        assert!(out.is_empty(), "{}", String::from_utf8_lossy(&out));
        let err = String::from_utf8(err).expect("utf8");
        assert_eq!(err, "");
        assert!(runner.probed.borrow().is_empty());
    }
}

#[test]
fn run_bazel_app_still_reports_spawn_failures_and_signals() {
    for (spawn_error, code, expected) in [
        (true, Some(0i32), launch_failed_text()),
        (false, None, signalled_text()),
    ] {
        let runner = ProbeRunner {
            code,
            signal: None,
            spawn_error,
            seen: Rc::new(RefCell::new((Vec::new(), Vec::new()))),
            free: Some(1 << 20i32),
            probed: RefCell::new(Vec::new()),
        };
        let invocation = bazel_invocation();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = run_bazel_app(
            &invocation,
            &mut out,
            &mut err,
            Path::new("/ws"),
            &runner,
            &["bazel".to_owned()],
            &[],
        );
        assert_eq!(exit, Err(operational_code()));
        let err = String::from_utf8(err).expect("utf8");
        assert_eq!(err, expected);
        assert!(runner.probed.borrow().is_empty());
    }
}

fn signal_runner(signal: Option<i32>) -> ProbeRunner {
    ProbeRunner {
        code: None,
        signal,
        spawn_error: false,
        seen: Rc::new(RefCell::new((Vec::new(), Vec::new()))),
        free: None,
        probed: RefCell::new(Vec::new()),
    }
}

#[test]
fn run_bazel_app_maps_a_signalled_app_to_128_plus_the_signal() {
    for output in [OutputMode::Text { quiet: false }, OutputMode::Json] {
        let runner = signal_runner(Some(11i32));
        let mut invocation = bazel_invocation();
        invocation.output = output;
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let exit = run_bazel_app(
            &invocation,
            &mut out,
            &mut err,
            Path::new("/ws"),
            &runner,
            &["bazel".to_owned(), "run".to_owned(), "//app".to_owned()],
            &[],
        );
        assert_eq!(
            exit,
            Ok(AppExit {
                code: 139,
                signal: Some(11i32)
            })
        );
        assert!(out.is_empty(), "{}", String::from_utf8_lossy(&out));
        assert!(err.is_empty(), "{}", String::from_utf8_lossy(&err));
    }
}

#[test]
fn run_bazel_keeps_bazel_signalled_when_the_signal_is_known() {
    let runner = signal_runner(Some(11i32));
    let invocation = bazel_invocation();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_bazel(
        &invocation,
        &mut out,
        &mut err,
        Path::new("/ws"),
        &runner,
        &["bazel".to_owned()],
        &[],
    );
    assert_eq!(code, Err(operational_code()));
    let err = String::from_utf8(err).expect("utf8");
    assert_eq!(err, signalled_text());
}

#[test]
fn disk_full_names_exit_36_on_a_nearly_full_disk() {
    let runner = disk_runner(36, Some(1 << 20i32));
    let (code, _, err) = run_on_disk(&runner, OutputMode::Text { quiet: false });
    assert_eq!(code, Err(36i32));
    assert_eq!(
        err,
        format!(
            "dx: disk_low: 1.0 MiB free at /ws; free disk space with `dx clean --disk --apply`\n\
             dx: disk_full: Bazel exited 36 with 1.0 MiB free at /ws; the disk is full\n{}\n\
             next: free disk space (try `dx clean --disk --apply`) and run the command again.\n",
            ErrorCode::DiskFull.explanation()
        )
    );
    assert!(runner.probed.borrow().contains(&PathBuf::from("/ob")));

    let json_runner = disk_runner(36, Some(1 << 20i32));
    let (json_code, out, _) = run_on_disk(&json_runner, OutputMode::Json);
    assert_eq!(json_code, Err(36i32));
    let events: Vec<serde_json::Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("NDJSON"))
        .collect();
    let notices: Vec<_> = events
        .iter()
        .filter(|item| item["event"] == "notice")
        .collect();
    assert_eq!(notices.len(), 1, "{out}");
    assert_eq!(notices[0]["code"], "disk_low");
    assert_eq!(notices[0]["severity"], "warning");
    let errors: Vec<_> = events
        .iter()
        .filter(|item| item["event"] == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{out}");
    assert_eq!(errors[0]["code"], "disk_full");
    assert_eq!(errors[0]["cause"], "host");
    assert!(errors[0]["next"].is_string(), "{out}");
    assert_eq!(errors[0]["exit_code"], 36u64);
    assert_eq!(errors[0]["phase"], "execute");
    let finished: Vec<_> = events
        .iter()
        .filter(|item| item["event"] == "command_finished")
        .collect();
    assert_eq!(finished.len(), 1, "{out}");
    assert_eq!(finished[0]["exit_code"], 36i32);
}

#[test]
fn a_crash_or_a_signal_on_a_nearly_full_disk_names_the_disk() {
    for (code, exit, ended) in [
        (Some(37i32), 37i32, "Bazel exited 37"),
        (None, operational_code(), "A signal stopped Bazel"),
    ] {
        let runner = disk_runner(code, Some(1 << 20i32));
        let (ran, _, err) = run_on_disk(&runner, OutputMode::Text { quiet: false });
        assert_eq!(ran, Err(exit));
        assert_eq!(
            err,
            format!(
                "dx: disk_low: 1.0 MiB free at /ws; free disk space with `dx clean --disk --apply`\n\
                 dx: disk_full: {ended} with 1.0 MiB free at /ws; the disk is full\n{}\n{}\n",
                ErrorCode::DiskFull.explanation(),
                ErrorCode::DiskFull.next()
            )
        );
    }
}

#[test]
fn exit_36_with_room_on_disk_keeps_the_bazel_exit() {
    let runner = disk_runner(36, Some(100 << 30i32));
    let (code, out, err) = run_on_disk(&runner, OutputMode::Json);
    assert_eq!(code, Ok(36i32));
    assert_eq!(out, "");
    assert_eq!(err, "");
}

#[test]
fn other_exits_on_a_nearly_full_disk_only_warn() {
    let runner = disk_runner(1, Some(1 << 20i32));
    let (code, _, err) = run_on_disk(&runner, OutputMode::Text { quiet: false });
    assert_eq!(code, Ok(1i32));
    assert_eq!(
        err,
        "dx: disk_low: 1.0 MiB free at /ws; free disk space with `dx clean --disk --apply`\n"
    );
    assert_eq!(
        runner.probed.borrow().len(),
        disk::disk_paths(Path::new("/ws"), &["--output_base=/ob".to_owned()]).len()
    );
}

struct AlreadyWarned(ProbeRunner);

impl Runner for AlreadyWarned {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.0.free_disk_bytes(path)
    }

    fn claim_low_disk_warning(&self) -> bool {
        false
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.0.run(argv, cwd, env)
    }
}

#[test]
fn a_run_that_already_warned_about_the_disk_says_nothing_more() {
    let runner = AlreadyWarned(disk_runner(1, Some(1 << 20i32)));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_bazel_output(
        OutputMode::Json,
        &mut out,
        &mut err,
        Path::new("/ws"),
        &runner,
        &["bazel".to_owned(), "build".to_owned()],
        &[],
    );
    assert_eq!(code, Ok(1i32));
    assert_eq!((out, err), (Vec::new(), Vec::new()));
}

#[test]
fn exit_36_without_a_disk_reading_keeps_the_bazel_exit() {
    let runner = disk_runner(36, None);
    let (code, out, err) = run_on_disk(&runner, OutputMode::Json);
    assert_eq!(code, Ok(36i32));
    assert_eq!(out, "");
    assert_eq!(err, "");
}

#[test]
fn apply_rejects_overlapping_edits_without_writing() {
    let original = b"abcdef";
    assert!(apply_to_bytes(original, &[(0, 2, "AB".to_owned())]).is_some());
    assert!(apply_to_bytes(original, &[(0, 2, "AB".to_owned()), (1, 3, "X".to_owned())]).is_none());
    assert!(apply_to_bytes(original, &[(0, 6, "AB".to_owned()), (6, 7, "X".to_owned())]).is_none());
    assert!(apply_to_bytes(b"\xff\xfe", &[(0, 1, "a".to_owned())]).is_none());
}

fn finding(path: Option<&str>, range: Option<(u64, u64)>) -> FindingRecord {
    FindingRecord::single(DiagnosticEvent {
        rule: Some("rule".to_owned()),
        path: path.map(str::to_owned),
        range,
        fixable: true,
        ..DiagnosticEvent::new(Severity::Warning, "lint-tool", "mapped")
    })
}

fn at(line: u64, column: u64) -> dx_output::Position {
    dx_output::Position { line, column }
}

#[test]
fn text_finding_prints_the_verified_location_tool_rule_severity_and_message() {
    let mut record = finding(Some("src/a.py"), Some((4, 6)));
    record.span = Some((at(2, 3), at(2, 5)));
    assert_eq!(
        text_finding(&record),
        "src/a.py:2:3: warning: mapped [lint-tool/rule] (fixable)"
    );
    record.count = 3;
    record.diagnostic.fixable = false;
    assert_eq!(
        text_finding(&record),
        "src/a.py:2:3: warning: mapped [lint-tool/rule] (x3)"
    );
}

#[test]
fn text_finding_colors_severity_only_when_asked() {
    let mut record = finding(Some("src/a.py"), None);
    record.diagnostic.severity = Severity::Error;
    assert_eq!(
        (
            text_finding_colored(&record, true),
            text_finding_colored(&record, false)
        ),
        (
            "src/a.py: \x1b[31merror\x1b[0m: mapped [lint-tool/rule] (fixable)".to_owned(),
            "src/a.py: error: mapped [lint-tool/rule] (fixable)".to_owned()
        )
    );
}

#[test]
fn summary_counts_findings_files_and_fixable() {
    let mut error = DiagnosticEvent::new(Severity::Error, "t", "m");
    error.path = Some("a.py".to_owned());
    let mut warning = DiagnosticEvent::new(Severity::Warning, "t", "m");
    warning.path = Some("a.py".to_owned());
    warning.fixable = true;
    assert_eq!(
        findings_summary(&[error, warning], 3),
        "1 error(s), 1 warning(s) in 1 file(s), 1 fixable with --apply"
    );
    assert_eq!(findings_summary(&[], 3), "no findings in 3 target(s)");
    assert_eq!(
        findings_summary(&[], 0),
        "nothing checked: no selected target has this check"
    );
}

#[test]
fn text_finding_does_not_repeat_a_tool_prefix_in_the_rule() {
    let mut record = finding(Some("src/a.py"), None);
    record.diagnostic.tool = "vuln".to_owned();
    record.diagnostic.rule = Some("vuln/GHSA-1".to_owned());
    assert_eq!(
        text_finding(&record),
        "src/a.py: warning: mapped [vuln/GHSA-1] (fixable)"
    );
}

#[test]
fn text_finding_says_why_a_finding_is_not_fixable() {
    let cases = [
        (
            "unstable",
            "src/a.py: warning: mapped [lint-tool/rule] (not fixable: unstable)",
        ),
        (
            "no_change",
            "src/a.py: warning: mapped [lint-tool/rule] (not fixable: no_change)",
        ),
        (
            "persists",
            "src/a.py: warning: mapped [lint-tool/rule] (not fixable: persists)",
        ),
    ];
    for (reason, line) in cases {
        let mut record = finding(Some("src/a.py"), None);
        record.diagnostic.fixable = false;
        record.diagnostic.unfixable_reason = Some(reason.to_owned());
        assert_eq!(text_finding(&record), line);
    }
}

#[test]
fn text_finding_never_guesses_a_location() {
    let unverified = finding(Some("src/a.py"), Some((4, 6)));
    assert_eq!(
        text_finding(&unverified),
        "src/a.py: warning: mapped [lint-tool/rule] (fixable)"
    );
    let mut pathless = finding(None, None);
    pathless.diagnostic.rule = None;
    pathless.diagnostic.fixable = false;
    assert_eq!(
        text_finding(&pathless),
        "(no file): warning: mapped [lint-tool]"
    );
    let mut stray = finding(Some("src/a.py"), None);
    stray.span = Some((at(9, 9), at(9, 9)));
    assert_eq!(
        text_finding(&stray),
        "src/a.py: warning: mapped [lint-tool/rule] (fixable)"
    );
}

#[test]
fn text_finding_places_related_items_and_suggestions() {
    let mut record = finding(None, None);
    record.diagnostic.fixable = false;
    record.diagnostic.related = vec![
        dx_output::RelatedEvent {
            role: "label".to_owned(),
            message: "expected `i32`".to_owned(),
            path: Some("src/b.rs".to_owned()),
            range: Some((1, 2)),
            replacement: None,
            applicability: None,
        },
        dx_output::RelatedEvent {
            role: "help".to_owned(),
            message: "try this".to_owned(),
            path: None,
            range: None,
            replacement: Some("1".to_owned()),
            applicability: Some("MaybeIncorrect".to_owned()),
        },
    ];
    record.related_spans = vec![Some((at(7, 2), at(7, 3))), None];
    assert_eq!(
        text_finding(&record),
        "(no file): warning: mapped [lint-tool/rule]\n  label: expected `i32` (src/b.rs:7:2)\n  help: try this suggests `1` [MaybeIncorrect]"
    );
}

#[test]
fn apply_rejects_boundary_and_encoding_violations() {
    assert!(apply_to_bytes("h\u{e9}llo".as_bytes(), &[(2, 3, "X".to_owned())]).is_none());
    assert!(apply_to_bytes("h\u{e9}llo".as_bytes(), &[(1, 2, "X".to_owned())]).is_none());
    assert!(apply_to_bytes(b"\xff", &[(0, 1, "X".to_owned())]).is_none());
    assert_eq!(
        apply_to_bytes(b"ab", &[(0, 1, "X".to_owned())]),
        Some(b"Xb".to_vec())
    );
}

#[test]
fn change_event_is_deterministic_and_reconstructs_candidate() {
    let original = b"BAD\n";
    let terminal = "GOOD\n";
    let change = FileChange {
        path: "src/lib.rs".to_owned(),
        original_digest: digest(original),
        edits: vec![(0, original.len() as u64, terminal.to_owned())],
    };
    let first = change_event_for(&change);
    let second = change_event_for(&change);
    assert_eq!(first.path, "src/lib.rs");
    assert_eq!(first.path, second.path);
    assert_eq!(first.source_digest, second.source_digest);
    assert_eq!(
        first.source_digest,
        Some(dx_digest::to_hex(&digest(original)))
    );
    assert_eq!(first.edits.len(), 1);
    assert_eq!(first.edits[0].start, 0);
    assert_eq!(first.edits[0].end, original.len() as u64);
    assert_eq!(first.edits[0].replacement, terminal);
    assert_eq!(
        first, second,
        "the event must not depend on how many times it is built"
    );
    let planned = apply_to_bytes(original, &change.edits).expect("apply");
    assert_eq!(planned, terminal.as_bytes());
    let other = FileChange {
        path: "src/other.rs".to_owned(),
        original_digest: digest(original),
        edits: vec![(0, original.len() as u64, terminal.to_owned())],
    };
    let other_event = change_event_for(&other);
    assert_ne!(first.path, other_event.path);
}

#[test]
fn stdout_helpers_map_broken_pipe_to_141() {
    assert_eq!(broken_pipe_code(), 128i32 + 13i32);
    let broken = io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe");
    assert_eq!(stdout_io_code(&broken), 128i32 + 13i32);
    let other = io::Error::other("boom");
    assert_eq!(stdout_io_code(&other), operational_code());
    let broken_out = dx_output::OutputError::from(io::Error::from(io::ErrorKind::BrokenPipe));
    assert!(broken_out.is_broken_pipe());
    assert_eq!(stdout_output_code(&broken_out), 128i32 + 13i32);
    let other_out = dx_output::OutputError::from(io::Error::other("boom"));
    assert!(!other_out.is_broken_pipe());
    assert_eq!(stdout_output_code(&other_out), operational_code());
}

#[test]
fn emit_event_and_flush_fail_with_broken_pipe_code() {
    let event = command_finished(0, &FinishedCounts::default());
    assert_eq!(
        emit_event(&mut BrokenPipeWriter, &event),
        Err(128i32 + 13i32)
    );
    assert_eq!(emit_event(&mut FailingWriter, &event), Err(1i32));
    assert_eq!(flush_out(&mut BrokenPipeWriter), Err(128i32 + 13i32));
    assert_eq!(flush_out(&mut FailingWriter), Err(1i32));
    assert!(
        check_stdout_write(Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "broken pipe"
        )))
        .is_err()
    );
}

#[test]
fn report_failed_writes_the_line_and_only_json_emits_the_event() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(
        report_failed(
            &mut out,
            &mut err,
            OutputMode::Text { quiet: false },
            "boom",
            EVIDENCE_GAP_NEXT,
        ),
        Ok(())
    );
    let text = String::from_utf8(err).unwrap();
    assert_eq!(
        text,
        "dx: report_failed: boom\nnext: fix the test or coverage problem reported above and run the command again.\n"
    );
    assert!(out.is_empty(), "{out:?}");

    let mut diff_out = Vec::new();
    let mut diff_err = Vec::new();
    assert_eq!(
        report_failed(
            &mut diff_out,
            &mut diff_err,
            OutputMode::Diff,
            "boom",
            EVIDENCE_GAP_NEXT,
        ),
        Ok(())
    );
    let diff_text = String::from_utf8(diff_err).unwrap();
    assert_eq!(diff_text, text);
    assert!(diff_out.is_empty(), "{diff_out:?}");

    let mut json_out = Vec::new();
    let mut json_err = Vec::new();
    assert_eq!(
        report_failed(
            &mut json_out,
            &mut json_err,
            OutputMode::Json,
            "boom",
            EVIDENCE_GAP_NEXT,
        ),
        Ok(())
    );
    let json_text = String::from_utf8(json_err).unwrap();
    assert_eq!(json_text, text);
    let event: serde_json::Value = serde_json::from_slice(&json_out).unwrap();
    assert_eq!(event["code"], ErrorCode::ReportFailed.name());
    assert_eq!(event["message"], "boom");
    let step = event["next"].as_str().expect("next");
    assert_eq!(format!("next: {step}"), EVIDENCE_GAP_NEXT);
}

#[test]
fn report_failed_returns_the_stdout_code_when_its_event_cannot_land() {
    let mut err = Vec::new();
    assert_eq!(
        report_failed(
            &mut BrokenPipeWriter,
            &mut err,
            OutputMode::Json,
            "boom",
            EVIDENCE_GAP_NEXT,
        ),
        Err(128i32 + 13i32)
    );
}

#[test]
fn emit_built_writes_a_built_event_like_emit_event() {
    let event = command_finished(0, &FinishedCounts::default());
    let mut out = Vec::new();
    assert_eq!(emit_built(&mut out, Ok(event.clone())), Ok(()));
    let written: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(written, event);
    assert_eq!(
        emit_built(&mut BrokenPipeWriter, Ok(event.clone())),
        emit_event(&mut BrokenPipeWriter, &event)
    );
    assert_eq!(
        emit_built(&mut BrokenPipeWriter, Ok(event)),
        Err(128i32 + 13i32)
    );
}

#[test]
fn emit_built_returns_the_write_code_when_the_invalid_result_cannot_land() {
    assert_eq!(
        emit_built(&mut BrokenPipeWriter, command_started("", "default")),
        Err(128i32 + 13i32)
    );
    assert_eq!(
        emit_built(&mut FailingWriter, command_started("", "default")),
        Err(operational_code())
    );
}

#[test]
fn emit_built_ends_the_stream_when_an_event_fails_to_build() {
    let mut out = Vec::new();
    let built = command_started("", "default");
    assert!(built.is_err());
    assert_eq!(emit_built(&mut out, built), Err(operational_code()));
    let lines: Vec<serde_json::Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["event"], "error");
    assert_eq!(lines[0]["code"], ErrorCode::InvalidResult.name());
    assert_eq!(lines[1]["event"], "command_finished");
    assert_eq!(lines[1]["results_complete"], false);
    assert_eq!(lines[1]["exit_code"], operational_code());
}

#[test]
fn a_later_flush_failure_keeps_the_earlier_write_failure() {
    struct WriteThenFlush;
    impl Write for WriteThenFlush {
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        }
    }
    let mut inner = WriteThenFlush;
    let mut latched = LatchedOut::new(&mut inner);
    assert!(latched.write_all(b"x").is_err());
    assert_eq!(latched.exit_code(0), operational_code());
}

#[test]
fn a_flush_failure_alone_fails_a_clean_run() {
    let mut inner = BrokenPipeWriter;
    let mut latched = LatchedOut::new(&mut inner);
    assert_eq!(latched.exit_code(0), 128i32 + 13i32);
}

#[test]
fn write_report_document_honours_the_destination() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let mut out = Vec::new();
    write_report_document(
        &mut out,
        dir.path(),
        &Destination::File("out.sarif".to_owned()),
        "{}\n",
    )
    .expect("write");
    assert_eq!(
        fs::read_to_string(dir.path().join("out.sarif")).expect("report"),
        "{}\n"
    );
    assert!(out.is_empty(), "{out:?}");

    write_report_document(&mut out, dir.path(), &Destination::Stdout, "{}").expect("stdout");
    assert_eq!(String::from_utf8(out).expect("utf8"), "{}\n");
}

#[test]
fn report_write_failures_name_the_destination_and_one_fix_per_kind() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let root = dir.path();
    fs::create_dir_all(root.join("taken")).expect("mkdir");
    let long = format!("{}.sarif", "x".repeat(300));
    let too_long = File::create(root.join(&long)).expect_err("the name is too long");
    let cases = vec![
        (
            Destination::File("nodir/out.sarif".to_owned()),
            format!(
                "{}: parent directory {} does not exist",
                root.join("nodir").join("out.sarif").display(),
                root.join("nodir").display()
            ),
            "next: create the report's parent directory and run the command again.",
        ),
        (
            Destination::File("taken".to_owned()),
            format!(
                "{}: destination is a directory",
                root.join("taken").display()
            ),
            "next: name a report file, not a directory, and run the command again.",
        ),
        (
            Destination::File(long.clone()),
            format!("{}: {too_long}", root.join(&long).display()),
            "next: pick a shorter or valid report file name and run the command again.",
        ),
        (
            Destination::Stdout,
            "-: broken pipe".to_owned(),
            "next: keep stdout open until dx finishes, or write the report to a file, and run the command again.",
        ),
    ];
    #[cfg(unix)]
    let mut cases = cases;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let locked = root.join("locked");
        fs::create_dir_all(&locked).expect("mkdir");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("chmod");
        dx_test_scratch::obey_permissions();
        cases.push((
            Destination::File("locked/out.sarif".to_owned()),
            format!(
                "{}: Permission denied (os error 13)",
                locked.join("out.sarif").display()
            ),
            "next: make the report destination writable and run the command again.",
        ));
    }
    for (destination, message, next) in cases {
        let error = write_report_document(&mut BrokenPipeWriter, root, &destination, "{}\n")
            .expect_err("the write fails");
        let mut err = Vec::new();
        report_write_failed(
            &mut Vec::new(),
            &mut err,
            OutputMode::Text { quiet: false },
            "sarif",
            &error,
        )
        .expect("text output");
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            format!("dx: report_failed: failed to write sarif report to {message}\n{next}\n")
        );
    }
    let mut left: Vec<String> = fs::read_dir(root)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    let mut expected = vec!["taken"];
    if cfg!(unix) {
        expected.insert(0, "locked");
    }
    assert_eq!(left, expected, "no report or staging file is left");
}

#[test]
fn write_report_file_refuses_a_parent_that_is_not_a_directory() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let err = write_report_file(dir.path(), "nested/out.sarif", "{}\n").expect_err("no parent");
    let nested = dir.path().join("nested");
    assert_eq!(
        (err.destination, err.reason),
        (
            nested.join("out.sarif").display().to_string(),
            format!("parent directory {} does not exist", nested.display())
        )
    );
    assert!(!dir.path().join("nested").exists());
    fs::create_dir_all(dir.path().join("nested")).expect("mkdir");
    write_report_file(dir.path(), "nested/out.sarif", "{}\n").expect("write");
    assert_eq!(
        fs::read_to_string(dir.path().join("nested/out.sarif")).expect("report"),
        "{}\n"
    );
    let dir_err = write_report_file(dir.path(), "nested", "{}\n").expect_err("is a directory");
    assert_eq!(dir_err.reason, "destination is a directory");
}

#[test]
fn write_report_file_keeps_stale_content_on_failure() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    fs::write(dir.path().join("out.sarif"), "stale\n").expect("stale");
    fs::create_dir_all(dir.path().join("blocked")).expect("mkdir");
    let err = write_report_file(dir.path(), "blocked", "{}\n").expect_err("directory");
    assert_eq!(err.reason, "destination is a directory");
    assert_eq!(
        fs::read_to_string(dir.path().join("out.sarif")).expect("stale kept"),
        "stale\n"
    );
}

#[test]
fn write_report_file_resolves_absolute_destinations_as_given() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let absolute = dir.path().join("abs.sarif").display().to_string();
    write_report_file(dir.path(), &absolute, "{}\n").expect("absolute write");
    assert_eq!(
        fs::read_to_string(dir.path().join("abs.sarif")).expect("report"),
        "{}\n"
    );
}

#[test]
fn collect_targets_names_the_failure_by_stage() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let bep = dir.path().join("missing.bin");
    let error = collect_targets(&bep, "dx_results", dir.path()).expect_err("absent");
    let message = error.message();
    assert_eq!(error.exit_code(), 1i32);
    assert_eq!(bep_error_code(&error), ErrorCode::UnreadableBep);
    assert_eq!(
        message,
        format!(
            "failed to read build events: {}",
            File::open(&bep).expect_err("absent")
        )
    );

    fs::write(&bep, "").expect("bep");
    let empty_error = collect_targets(&bep, "", dir.path()).expect_err("empty group");
    let empty_message = empty_error.message();
    assert_eq!(empty_error.exit_code(), 1i32);
    assert_eq!(
        empty_message,
        "invalid BEP config: empty output group: want a non-empty output group name"
    );

    fs::write(&bep, [0x02, 0xff, 0xfe]).expect("bep");
    let bad_error = collect_targets(&bep, "dx_results", dir.path()).expect_err("bad");
    let bad_message = bad_error.message();
    assert_eq!(bad_error.exit_code(), 1i32);
    let decoder_reason = bad_message
        .strip_prefix("invalid build events: event 1: undecodable event: ")
        .unwrap_or_default();
    assert!(!decoder_reason.is_empty(), "{bad_message}");
}

#[test]
fn collect_targets_rejects_a_cut_off_last_event() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let bep = dir.path().join("cut.bin");
    let mut bytes = dx_bep_testing::encode_stream(
        "{\"id\":{\"namedSet\":{\"id\":\"1\"}}}\n{\"id\":{\"targetCompleted\":{\"label\":\"//a:b\"}}}",
    )
    .expect("encode");
    let _cut = bytes.pop();
    fs::write(&bep, bytes).expect("bep");
    let error = collect_targets(&bep, "dx_results", dir.path()).expect_err("cut");
    let message = error.message();
    assert_eq!(error.exit_code(), 1i32);
    assert_eq!(
        message,
        "invalid build events: event 2: cut off after 10 of 11 bytes"
    );
}

#[test]
fn collect_targets_rejects_a_stream_without_bazels_last_event() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let bep = dir.path().join("open.bin");
    let bytes = dx_bep_testing::encode_stream(
        "{\"id\":{\"namedSet\":{\"id\":\"1\"}}}\n{\"id\":{\"targetCompleted\":{\"label\":\"//a:b\"}}}",
    )
    .expect("encode");
    fs::write(&bep, bytes).expect("bep");
    let error = collect_targets(&bep, "dx_results", dir.path()).expect_err("open");
    assert_eq!(
        error.message(),
        "invalid build events: ended before Bazel's last event"
    );
}

#[test]
fn offline_summary_marks_only_offline_invocations() {
    assert_eq!(
        offline_summary("Running audit security for //...".to_owned(), true),
        "Running audit security for //... (offline, cache-only)"
    );
    assert_eq!(
        offline_summary("Running audit security for //...".to_owned(), false),
        "Running audit security for //..."
    );
}

#[test]
fn failure_events_report_a_broken_stdout() {
    let failure = Failure::new(ErrorCode::InvalidArguments, "boom", 2);
    assert_eq!(
        emit_failure_events(&mut BrokenPipeWriter, &failure),
        Err(128i32 + 13i32)
    );
    assert_eq!(emit_failure_events(&mut FailingWriter, &failure), Err(1i32));
}

#[test]
fn operational_returns_broken_pipe_on_truncated_stdout() {
    use dx_plan::args::parse;
    let invocation = parse(&["status".to_owned(), "--output=json".to_owned()]).expect("parse");
    let mut err = Vec::new();
    let code = operational(
        &invocation,
        &mut BrokenPipeWriter,
        &mut err,
        ErrorCode::LaunchFailed,
        "boom",
    );
    assert_eq!(code, 128i32 + 13i32);
}

#[test]
fn report_dx_error_exits_by_kind_and_keeps_the_code() {
    let table = [
        (dx_error::DxError::usage("bad flag"), 2i32, "operational"),
        (dx_error::DxError::failure("refused"), 1i32, "operational"),
        (dx_error::DxError::infra("disk gone"), 36i32, "operational"),
    ];
    for (error, exit, cause) in table {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let got = report_dx_error(
            OutputMode::Json,
            &mut out,
            &mut err,
            ErrorCode::UpdateFailed,
            &error,
        );
        assert_eq!(got, exit, "{error}");
        let events: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| {
                let mut event: serde_json::Value = serde_json::from_str(line).expect("NDJSON");
                let _schema = event
                    .as_object_mut()
                    .and_then(|fields| fields.remove("schema"));
                event
            })
            .collect();
        assert_eq!(
            events,
            [
                serde_json::json!({
                    "cause": cause,
                    "code": "update_failed",
                    "event": "error",
                    "explanation": ErrorCode::UpdateFailed.explanation(),
                    "message": error.message(),
                    "next": ErrorCode::UpdateFailed.step(),
                }),
                serde_json::json!({
                    "event": "command_finished",
                    "exit_code": exit,
                    "results_complete": false,
                    "status": "failed",
                }),
            ]
        );
    }
}

fn git_failure(code: Option<i32>, stderr: &'static [u8]) -> String {
    let runner = GitStub { code, stderr };
    git_output(&runner, Path::new("."), "diff", &["diff"])
        .expect_err("git failed")
        .message()
        .to_owned()
}

#[test]
fn a_git_failure_names_the_fatal_line_not_a_leading_warning() {
    let message = git_failure(
        Some(128i32),
        b"warning: LF will be replaced by CRLF in a.txt.\r\nfatal: bad revision 'x'\r\n",
    );
    assert_eq!(
        message,
        "git diff failed: fatal: bad revision 'x' (exit 128)"
    );
}

#[test]
fn a_git_failure_without_output_keeps_its_exit_status() {
    assert_eq!(
        git_failure(Some(128i32), b""),
        "git diff failed: no Git diagnostic (exit 128)"
    );
    assert_eq!(
        git_failure(None, b""),
        "git diff failed: no Git diagnostic (ended by a signal)"
    );
}

#[test]
fn a_git_failure_with_a_line_keeps_its_exit_status() {
    let message = git_failure(Some(1i32), b"error: pathspec 'x' did not match\n");
    assert_eq!(
        message,
        "git diff failed: error: pathspec 'x' did not match (exit 1)"
    );
}

#[test]
fn remove_scratch_removes_a_file() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let file = dir.path().join("events.bep");
    fs::write(&file, b"x").expect("write scratch");
    remove_scratch(&file);
    assert!(!file.exists());
}

#[test]
fn remove_scratch_returns_for_a_missing_path() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    remove_scratch(&dir.path().join("absent.bep"));
    assert!(dir.path().is_dir());
}

#[test]
fn remove_scratch_returns_and_keeps_a_directory() {
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let nested = dir.path().join("nested");
    fs::create_dir_all(&nested).expect("create dir");
    remove_scratch(&nested);
    assert!(nested.is_dir());
}

#[test]
fn temp_path_not_utf8_names_the_variable() {
    for (os, var) in [
        (Os::Windows, "TMP or TEMP"),
        (Os::Linux, "TMPDIR"),
        (Os::Macos, "TMPDIR"),
    ] {
        assert_eq!(
            temp_path_not_utf8(os),
            format!(
                "temporary event path is not UTF-8; set {var} to a directory with a UTF-8 path"
            )
        );
    }
}

#[test]
fn wall_time_scales_from_seconds_to_hours() {
    let at = |millis| wall_time(Duration::from_millis(millis));
    assert_eq!(at(300), "0.3s");
    assert_eq!(at(12_340), "12.3s");
    assert_eq!(at(134_000), "2m14s");
    assert_eq!(at(3_723_000), "1h02m03s");
}

#[test]
fn phase_line_adds_the_process_summary_when_there_is_one() {
    let counts = ActionCounts {
        process_kinds: [("remote cache hit", 3), ("linux-sandbox", 1)]
            .map(|(kind, count)| (kind.to_owned(), count))
            .into(),
        process_total: 4,
        ..ActionCounts::default()
    };
    let elapsed = Duration::from_secs(134);
    assert_eq!(
        phase_line("test", elapsed, Some(&counts)),
        "dx: phase test: 2m14s, 4 processes: 3 remote cache hit, 1 linux-sandbox"
    );
    assert_eq!(phase_line("lint", elapsed, None), "dx: phase lint: 2m14s");
}

#[test]
fn print_phase_splits_the_tally_per_phase_and_shows_the_url_once() {
    let tally = ActionTally::default();
    tally.record_bes_url("https://bes.example/invocation/a".to_owned());
    tally.record_bes_url("https://bes.example/invocation/b".to_owned());
    tally.record(&ActionCounts {
        process_kinds: [("local".to_owned(), 2)].into(),
        process_total: 2,
        ..ActionCounts::default()
    });
    let mut first = Vec::new();
    let output = OutputMode::Text { quiet: false };
    let phase = |err: &mut Vec<u8>| {
        print_phase(
            output,
            &tally,
            ("build", Duration::from_secs(1)),
            tally.take_phase(),
            err,
        )
    };
    assert_eq!(
        phase(&mut first).map(|counts| counts.process_total),
        Some(2)
    );
    let mut second = Vec::new();
    assert_eq!(phase(&mut second), None);
    assert_eq!(
        String::from_utf8(first).expect("utf8"),
        "dx: BES results: https://bes.example/invocation/a\ndx: phase build: 1.0s, 2 processes: 2 local\n"
    );
    assert_eq!(
        String::from_utf8(second).expect("utf8"),
        "dx: phase build: 1.0s\n"
    );
    assert_eq!(tally.total().map(|counts| counts.process_total), Some(2));
}

#[test]
fn restore_phase_puts_back_the_phase_counts_and_keeps_the_total() {
    let tally = ActionTally::default();
    let counts = |total: u64| ActionCounts {
        process_total: total,
        ..ActionCounts::default()
    };
    tally.record(&counts(2));
    let prior = tally.take_phase();
    tally.record(&counts(5));
    assert_eq!(tally.take_phase(), Some(counts(5)));
    tally.restore_phase(prior);
    assert_eq!(tally.take_phase(), Some(counts(2)));
    assert_eq!(tally.total().map(|total| total.process_total), Some(7));
}

#[test]
fn windows_env_keys_are_forwarded_only_for_windows() {
    assert_eq!(
        windows_env_keys(Os::Windows),
        ["SYSTEMROOT", "TEMP", "TMP", "USERPROFILE"]
    );
    assert_eq!(windows_env_keys(Os::Linux), Vec::<&str>::new());
    assert_eq!(windows_env_keys(Os::Macos), Vec::<&str>::new());
}

#[test]
fn network_env_covers_proxy_ca_and_cargo_transport_only() {
    for key in [
        "HTTPS_PROXY",
        "http_proxy",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "CARGO_HTTP_CAINFO",
        "CARGO_NET_GIT_FETCH_WITH_CLI",
    ] {
        assert!(is_network_env(key), "{key}");
    }
    for key in [
        "CARGO_HOME",
        "RUSTC",
        "PATH",
        "UV_INDEX_URL",
        "CARGO_REGISTRIES_X_TOKEN",
    ] {
        assert!(!is_network_env(key), "{key}");
    }
}

#[test]
fn network_env_skips_entries_that_are_not_unicode() {
    use dx_test_scratch::non_utf8_name;
    use std::ffi::OsString;
    let vars = vec![
        (
            OsString::from("HTTPS_PROXY"),
            OsString::from("http://proxy:3128"),
        ),
        (OsString::from("HTTP_PROXY"), non_utf8_name("http://", "")),
        (non_utf8_name("NO_PROXY", ""), OsString::from("x")),
        (OsString::from("PATH"), OsString::from("/bin")),
    ];
    assert_eq!(
        network_env_of(vars.into_iter()),
        [("HTTPS_PROXY".to_owned(), "http://proxy:3128".to_owned())]
    );
}

#[test]
fn a_cache_disk_under_the_free_floor_names_the_flag_in_one_notice() {
    let floor = FreeFloor {
        bytes: 5u64 << 30u32,
        dirs: vec![PathBuf::from("/repos")],
        option: "--repo_contents_cache_gc_min_free_space=5G".to_owned(),
    };
    for output in [OutputMode::Text { quiet: false }, OutputMode::Json] {
        let runner = disk_runner(0, Some(1 << 20i32));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        warn_low_disk_below(
            output,
            &mut out,
            &mut err,
            &runner,
            Path::new("/ws"),
            &["bazel".to_owned(), "build".to_owned()],
            Some(&floor),
        )
        .expect("warn");
        let message = "1.0 MiB free at /repos, below --repo_contents_cache_gc_min_free_space=5G, \
                       so Bazel deletes cached downloads and repositories; \
                       free disk space with `dx clean --disk --apply`";
        assert_eq!(
            String::from_utf8(err).expect("utf8"),
            format!("dx: disk_low: {message}\n")
        );
        let events: Vec<serde_json::Value> = String::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("NDJSON"))
            .collect();
        if output == OutputMode::Json {
            assert_eq!(events.len(), 1);
            assert_eq!(events[0]["event"], "notice");
            assert_eq!(events[0]["code"], "disk_low");
            assert_eq!(events[0]["message"], message);
        } else {
            assert_eq!(events, Vec::<serde_json::Value>::new());
        }
    }
}

fn failed_bazel(
    cwd: &Path,
    stderr: &str,
    events: &[u8],
    captured: bool,
    exit: i32,
) -> serde_json::Value {
    let tools = dx_test_scratch::tempdir("dx-exec-core-");
    let bazel = dx_testing::sidecar_named(tools.path(), "bazel", "", stderr, exit);
    let bep = tools.path().join("bep");
    fs::write(&bep, events).expect("bep");
    let argv = [
        bazel.display().to_string(),
        "build".to_owned(),
        format!("--build_event_binary_file={}", bep.display()),
    ];
    let launcher = BinaryLauncher::new(InheritStdout::Never, |_| {});
    let status = if captured {
        launcher.run(&argv, cwd, &[]).expect("run")
    } else {
        launcher
            .run_app(&argv, cwd, &[], None, &[])
            .expect("run")
            .expect("exit")
    };
    assert_eq!(status.code, Some(exit));
    bazel_exit_event(bazel_failure_code(exit), "Bazel failed", exit, "execute").expect("event")
}

#[test]
fn a_failed_build_reports_the_place_of_the_failure_its_step_is_about() {
    let _tail = dx_testing::serial();
    let dir = dx_test_scratch::tempdir("dx-exec-core-");
    let workspace = dir.path().display().to_string().replace('\\', "/");
    let aborted = |id: &str, description: &str, detail: &str| {
        serde_json::json!({
            "id": serde_json::from_str::<serde_json::Value>(id).expect(id),
            "aborted": {
                "reason": "ANALYSIS_FAILURE",
                "description": description,
                "failureDetail": serde_json::from_str::<serde_json::Value>(detail).expect(detail),
            }
        })
        .to_string()
    };
    let finished = |detail: &str| {
        format!(r#"{{"id":{{"buildFinished":{{}}}},"finished":{{"failureDetail":{detail}}}}}"#)
    };
    let detail = |place: &str, subject: &str, kind: &str, code: &str| {
        let at = place
            .split_once(':')
            .map_or_else(String::new, |(file, line)| {
                format!(r#""location":{{"file":"{workspace}/{file}","line":{line}}},"#)
            });
        format!(r#"{{{at}"subject":"{subject}","{kind}":{{"code":"{code}"}}}}"#)
    };
    let summed_up = finished(r#"{"analysis":{"code":"GENERIC_LOADING_PHASE_FAILURE"}}"#);
    let unloaded = |id: &str, message: &str, at: &str, subject: &str, code: &str| {
        let located = detail(at, subject, "packageLoading", code);
        (
            [
                aborted(id, message, &detail("", subject, "packageLoading", code)),
                aborted(r#"{"targetConfigured":{"label":"//a:a"}}"#, "", &located),
            ]
            .join("\n"),
            finished(&located),
        )
    };
    let repository = |name: &str, at: &str, error: &str| {
        unloaded(
            &format!(r#"{{"package":{{"name":"@@{name}//"}}}}"#),
            &format!("no such package '@@{name}//': {error}"),
            at,
            &format!("@@{name}//"),
            "PACKAGE_MISSING",
        )
    };
    let refused = "java.io.IOException: Error downloading [http://127.0.0.1:1/gone.tar.gz] to /ob/gone.tar.gz: Connection refused";
    let fetch = format!(
        "ERROR: /ob/external/bazel_tools/tools/build_defs/repo/http.bzl:204:45: An error occurred during the fetch of repository '+http_archive+gone':\n   Traceback (most recent call last):\n\tFile \"/ob/external/bazel_tools/tools/build_defs/repo/http.bzl\", line 204, column 45, in _http_archive_impl\n\t\tdownload_info = ctx.download_and_extract(\nError in download_and_extract: {refused}\nERROR: no such package '@@+http_archive+gone//': {refused}\n"
    );
    let boom = format!(
        "ERROR: {workspace}/repo.bzl:2:9: An error occurred during the fetch of repository '+boom+boom':\n   Traceback (most recent call last):\n\tFile \"{workspace}/repo.bzl\", line 2, column 9, in _boom\n\t\tfail(\"no build for this host\")\nError: no build for this host\n"
    );
    let gone = repository("+http_archive+gone", "h/BUILD:3", refused);
    let broken_repository = repository("+boom+boom", "r/BUILD:3", "no build for this host");
    let missing = "no such target '//lib:util': target 'util' not declared in package 'lib'";
    let dependency = unloaded(
        r#"{"unconfiguredLabel":{"label":"//lib:util"}}"#,
        missing,
        "d/BUILD:3",
        "//lib:util",
        "TARGET_MISSING",
    );
    let mistyped = |label: &str, error: &str, code: &str| {
        let absent = detail("", label, "packageLoading", "TARGET_MISSING");
        (
            [
                aborted(
                    r#"{"package":{"name":"//s"}}"#,
                    error,
                    &detail("s/BUILD:3", "s", "packageLoading", code),
                ),
                aborted(
                    &format!(r#"{{"pattern":{{"pattern":["{label}"]}}}}"#),
                    &format!("no such target '{label}': not declared in package 's'"),
                    &absent,
                ),
            ]
            .join("\n"),
            finished(&absent),
        )
    };
    let duplicated = mistyped(
        "//s:typo",
        "Label '//s:typo' is duplicated in the 'deps' attribute of rule 'lib'",
        "STARLARK_EVAL_ERROR",
    );
    let unrelated = mistyped("//s:typo", "syntax error at '='", "SYNTAX_ERROR");
    let toolchain = detail(
        "x/BUILD:3",
        "//:type_x",
        "toolchain",
        "NO_MATCHING_TOOLCHAIN",
    );
    let unmatched = (
        aborted(r#"{"targetConfigured":{"label":"//x:x"}}"#, "", &toolchain),
        finished(&toolchain),
    );
    let created = detail(
        "b/BUILD:3",
        "//b:broken",
        "analysis",
        "CONFIGURED_VALUE_CREATION_FAILED",
    );
    let broken = (
        aborted(
            r#"{"targetConfigured":{"label":"//b:broken"}}"#,
            "",
            &created,
        ),
        finished(&created),
    );
    let fail = format!(
        "ERROR: {workspace}/f/BUILD:3:4: in bad rule //f:bad: \nTraceback (most recent call last):\n\tFile \"{workspace}/r.bzl\", line 5, column 9, in _bad\n\t\tfail(\"set main\")\nError: set main\n"
    );
    let transition = format!(
        "ERROR: Traceback (most recent call last):\n\tFile \"{workspace}/r.bzl\", line 2, column 9, in _impl\n\t\tfail(\"bad transition\")\nError: bad transition\nERROR: {workspace}/t/BUILD:3:6: Errors encountered while applying Starlark transition\n"
    );
    let moved = detail(
        "t/BUILD:3",
        "//t:t",
        "analysis",
        "CONFIGURED_VALUE_CREATION_FAILED",
    );
    let unmoved = (
        [
            unmatched.0.clone(),
            broken.0.clone(),
            aborted(
                r#"{"configuredLabel":{"label":"//t:t"}}"#,
                "Errors encountered while applying Starlark transition",
                &moved,
            ),
            aborted(r#"{"targetConfigured":{"label":"//t:t"}}"#, "", &moved),
        ]
        .join("\n"),
        finished(&moved),
    );
    let crash = format!(
        "ERROR: {workspace}/a/BUILD:3:1: in r rule //a:broken: failed\nFATAL: bazel crashed due to an internal error. Printing stack trace:\n"
    );
    for (stderr, captured, (targets, own), code, path) in [
        (
            transition.as_str(),
            true,
            &unmoved,
            ErrorCode::StarlarkFail,
            Some("t/BUILD"),
        ),
        (
            fetch.as_str(),
            true,
            &gone,
            ErrorCode::FetchFailed,
            Some("h/BUILD"),
        ),
        (
            boom.as_str(),
            true,
            &broken_repository,
            ErrorCode::StarlarkFail,
            Some("r/BUILD"),
        ),
        (
            "",
            true,
            &dependency,
            ErrorCode::StaleGenerated,
            Some("d/BUILD"),
        ),
        ("", true, &duplicated, ErrorCode::InvalidScope, None),
        (
            crash.as_str(),
            true,
            &broken,
            ErrorCode::ServerCrashed,
            None,
        ),
        (
            crash.as_str(),
            true,
            &broken,
            ErrorCode::ServerOutOfMemory,
            None,
        ),
        ("", true, &unrelated, ErrorCode::InvalidScope, None),
        (
            fetch.as_str(),
            false,
            &gone,
            ErrorCode::BazelFailed,
            Some("h/BUILD"),
        ),
        (
            fail.as_str(),
            true,
            &unmatched,
            ErrorCode::StarlarkFail,
            Some("f/BUILD"),
        ),
        (
            fail.as_str(),
            false,
            &unmatched,
            ErrorCode::NoToolchain,
            Some("x/BUILD"),
        ),
        (
            fail.as_str(),
            false,
            &broken,
            ErrorCode::BazelFailed,
            Some("b/BUILD"),
        ),
    ] {
        let exit = match code {
            ErrorCode::ServerCrashed => BAZEL_INTERNAL_ERROR,
            ErrorCode::ServerOutOfMemory => BAZEL_OUT_OF_MEMORY,
            _ => 1,
        };
        for last in [own, &summed_up] {
            let events =
                dx_bep_testing::encode_stream(&format!("{targets}\n{last}")).expect("encode");
            let event = failed_bazel(dir.path(), stderr, &events, captured, exit);
            assert_eq!(
                (
                    event["code"].as_str(),
                    event["path"].as_str(),
                    event["line"].as_u64()
                ),
                (Some(code.name()), path, path.map(|_| 3)),
                "{stderr} {targets} {last}"
            );
        }
    }
}
