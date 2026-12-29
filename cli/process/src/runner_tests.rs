use core::sync::atomic::AtomicI32;

use super::*;
use crate::lib_tests::{link, probe_argv};
use dx_atomic_fs::lease;
use dx_path::host::Os;
#[cfg(not(unix))]
use dx_test_wait as _;
use std::fs;
use std::path::PathBuf;

static STOPPED: AtomicI32 = AtomicI32::new(0);

static HELD_STOPPED: AtomicI32 = AtomicI32::new(0);

static NESTED_STOPPED: AtomicI32 = AtomicI32::new(0);

static VERSION_STOPPED: AtomicI32 = AtomicI32::new(0);

fn runner() -> BinaryLauncher {
    BinaryLauncher {
        cleanup: STREAM_CLEANUP,
        inherit_stdout: InheritStdout::Never,
        on_stop: |_| {}, // LCOV_EXCL_LINE - reason: the stop hook is never called by these tests, issue: 8104
        stop: || None,
    }
}

pub(crate) fn cancelling_with(on_stop: fn(i32)) -> BinaryLauncher {
    BinaryLauncher {
        on_stop,
        ..cancelling()
    }
}

fn cancelling() -> BinaryLauncher {
    BinaryLauncher {
        cleanup: STREAM_CLEANUP,
        inherit_stdout: InheritStdout::Never,
        on_stop: |signo| STOPPED.store(signo, Ordering::SeqCst),
        stop: || Some(15i32),
    }
}

#[test]
fn run_keeps_exit_codes() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    for code in [0i32, 3i32, 42i32] {
        let argv = probe_argv(&[&format!("--exit-code={code}")]);
        let status = runner().run(&argv, cwd, &[]).expect("run");
        assert_eq!(status.code, Some(code));
    }
}

#[test]
fn a_quiet_run_shows_its_output_only_when_it_matters() {
    let _fork = dx_testing::forking();
    let _tail = dx_testing::serial();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let bazel_scratch = dx_test_scratch::tempdir("dx-runner-bazel-quiet");
    let bazel = bazel_probe(bazel_scratch.path());
    for (stderr, code, want) in [
        ("Copying file a to b", 0i32, vec![]),
        (
            "Copying file a to b",
            4i32,
            vec!["wrote b", "Copying file a to b"],
        ),
        (
            "DEBUG: /w/a.bzl:1:2: WARNING: old name",
            0i32,
            vec!["DEBUG: /w/a.bzl:1:2: WARNING: old name"],
        ),
    ] {
        let argv = [
            bazel.clone(),
            "--stdout-text=wrote b\n".to_owned(),
            format!("--stderr-text={stderr}\n"),
            format!("--exit-code={code}"),
        ];
        let mut shown = Vec::new();
        let status = runner()
            .run_held(&argv, scratch.path(), &[], &mut shown)
            .expect("run");
        assert_eq!(status.code, Some(code));
        let text = String::from_utf8(shown).expect("utf-8");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines, want, "{stderr}: {code}");
    }
}

#[test]
fn run_without_stdout_keeps_the_child_off_our_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let argv = probe_argv(&["--stdout-text=graph\n", "--exit-code=7"]);
    let taken = Held::default();
    let status = BinaryLauncher::new(InheritStdout::Always, |_| {})
        .run_with_stdout_into(&argv, scratch.path(), &[], Box::new(taken.clone()))
        .expect("run");
    assert_eq!(status.code, Some(7i32));
    assert_eq!(taken.take(), b"graph\n");
}

#[test]
fn run_passes_extra_env() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--require-env=DX_RUNNER_PROBE=forwarded"]);
    let ok = runner()
        .run(&argv, cwd, &[("DX_RUNNER_PROBE", "forwarded")])
        .expect("run");
    assert_eq!(ok.code, Some(0i32));
    let bad = runner()
        .run(&argv, cwd, &[("DX_RUNNER_PROBE", "other")])
        .expect("run");
    assert_eq!(bad.code, Some(70i32));
}

#[test]
fn run_hermetic_clears_ambient_env() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--forbid-env=TEST_SRCDIR"]);
    let hermetic = runner().run_hermetic(&argv, cwd, &[]).expect("hermetic");
    assert_eq!(hermetic.code, Some(0i32));
    let plain = runner().run(&argv, cwd, &[]).expect("run");
    assert_ne!(plain.code, Some(0i32));
}

#[test]
fn run_hermetic_forwards_extra_env() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--require-env=DX_RUNNER_PROBE=forwarded"]);
    let status = runner()
        .run_hermetic(&argv, cwd, &[("DX_RUNNER_PROBE", "forwarded")])
        .expect("hermetic");
    assert_eq!(status.code, Some(0i32));
}

#[test]
fn bad_invocations_are_errors() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let empty = runner().run(&[], cwd, &[]).expect_err("empty argv");
    assert_eq!(empty.kind(), io::ErrorKind::InvalidInput);
    let missing = ["/nonexistent/dx-runner-binary".to_owned()];
    let _error = runner()
        .run(&missing, cwd, &[])
        .expect_err("missing program");
}

#[test]
fn run_withdrawable_honours_withdraw() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--exit-code=5"]);
    let withdrawn = runner()
        .run_withdrawable(&argv, cwd, &[], &|| true)
        .expect("withdrawable");
    assert_eq!(withdrawn, None);
    let ran = runner()
        .run_withdrawable(&argv, cwd, &[], &|| false)
        .expect("withdrawable");
    assert_eq!(ran.and_then(|status| status.code), Some(5i32));
}

#[test]
fn cancellation_reports_through_on_stop() {
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--exit-code=0"]);
    let status = cancelling().run(&argv, cwd, &[]).expect("run");
    assert_eq!(status, ChildStatus::signalled(None));
    assert_eq!(STOPPED.load(Ordering::SeqCst), 15i32);
    let withdrawable = cancelling()
        .run_withdrawable(&argv, cwd, &[], &|| false)
        .expect("withdrawable");
    assert_eq!(withdrawable, Some(ChildStatus::signalled(None)));
    let spec = stream_spec(&argv, cwd, &[], false, false, Vec::new(), true);
    assert_eq!(
        cancelling().stream(spec).expect("stream"),
        Some(ChildStatus::signalled(None))
    );
}

#[test]
fn a_held_stop_reaches_the_stop_hook_when_the_hold_ends() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let argv = probe_argv(&["--exit-code=0"]);
    let launcher = BinaryLauncher {
        on_stop: |signo| HELD_STOPPED.store(signo, Ordering::SeqCst),
        ..cancelling()
    };
    let hold = StopHold::start();
    let status = launcher.run(&argv, scratch.path(), &[]).expect("run");
    assert_eq!(status, ChildStatus::signalled(None));
    assert_eq!(HELD_STOPPED.load(Ordering::SeqCst), 0i32);
    drop(hold);
    assert_eq!(HELD_STOPPED.swap(0i32, Ordering::SeqCst), 15i32);
    drop(StopHold::start());
    assert_eq!(HELD_STOPPED.load(Ordering::SeqCst), 0i32);
}

#[test]
fn only_the_outermost_hold_lets_a_stop_through() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let argv = probe_argv(&["--exit-code=0"]);
    let launcher = BinaryLauncher {
        on_stop: |signo| NESTED_STOPPED.store(signo, Ordering::SeqCst),
        ..cancelling()
    };
    let outer = StopHold::start();
    let inner = StopHold::start();
    let status = launcher.run(&argv, scratch.path(), &[]).expect("run");
    assert_eq!(status, ChildStatus::signalled(None));
    drop(inner);
    assert_eq!(NESTED_STOPPED.load(Ordering::SeqCst), 0i32);
    drop(outer);
    assert_eq!(NESTED_STOPPED.load(Ordering::SeqCst), 15i32);
}

#[test]
fn stream_spec_follows_flags() {
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&[]);
    let hermetic = stream_spec(&argv, cwd, &[("A", "b")], true, true, Vec::new(), true);
    assert!(matches!(
        hermetic.env,
        EnvPolicy::Controlled { vars: _vars }
    ));
    assert!(matches!(hermetic.stdout, StreamOutput::Inherit));
    assert!(matches!(hermetic.stdin, StreamStdin::Inherit));
    assert!(matches!(hermetic.stderr, StreamOutput::Inherit));
    let plain = stream_spec(&argv, cwd, &[], false, false, Vec::new(), true);
    assert!(matches!(plain.env, EnvPolicy::Inherited { extra: _extra }));
    assert!(matches!(plain.stdout, StreamOutput::Forward(_)));
    let bazel = ["bazel".to_owned(), "run".to_owned()];
    let _tail = dx_testing::serial();
    let app = stream_spec(&bazel, cwd, &[], false, false, Vec::new(), false);
    assert!(matches!(app.stderr, StreamOutput::Inherit));
}

#[test]
fn bazel_stderr_is_teed_only_off_a_terminal() {
    use std::io::IsTerminal as _;
    let _tail = dx_testing::serial();
    let teed = matches!(
        bazel_stderr(vec!["bazel".to_owned()], Path::new("."), true).1,
        StreamOutput::Forward(_)
    );
    let expected = stderr_tail::copy_on("bazel".as_ref(), io::stderr().is_terminal(), Os::host());
    assert_eq!(teed, expected);
    assert!(matches!(
        bazel_stderr(Vec::new(), Path::new("."), true).1,
        StreamOutput::Inherit
    ));
    assert!(matches!(
        bazel_stderr(vec!["bazel".to_owned()], Path::new("."), false).1,
        StreamOutput::Inherit
    ));
}

#[test]
fn a_captured_quiet_bazel_shows_its_prints_even_on_a_terminal() {
    use std::io::IsTerminal as _;
    let _tail = dx_testing::serial();
    let quiet: Vec<String> = ["bazel", "build", bazel_prints::QUIET_EVENT_FILTERS, "//a"]
        .map(str::to_owned)
        .to_vec();
    let teed = stderr_tail::copy_on("bazel".as_ref(), io::stderr().is_terminal(), Os::host());
    for capture in [true, false] {
        let (argv, stderr) = bazel_stderr(quiet.clone(), Path::new("."), capture);
        assert_eq!(
            matches!(stderr, StreamOutput::Forward(_)),
            capture && teed,
            "{capture}"
        );
        assert_eq!(argv == quiet, !capture, "{capture}: {argv:?}");
    }
}

fn bazel_probe(dir: &Path) -> String {
    let probe = PathBuf::from(&probe_argv(&[])[0]);
    let mut pointer = dir.join("bazel-probe");
    if let Some(extension) = probe.extension() {
        let _renamed = pointer.set_extension(extension);
    }
    let target = fs::canonicalize(&probe).expect("canonical probe");
    link(&target, &pointer).expect("link probe");
    pointer.to_string_lossy().into_owned()
}

#[test]
fn a_withdrawable_bazel_build_keeps_its_stderr() {
    use std::io::IsTerminal as _;
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let tail_scratch = dx_test_scratch::tempdir("dx-runner-bazel-tail");
    let argv = [
        bazel_probe(tail_scratch.path()),
        "--stderr-text=lockfile_mode=error".to_owned(),
        "--exit-code=1".to_owned(),
    ];
    let _tail = dx_testing::serial();
    stderr_tail::push(b"an earlier run");
    let status = runner()
        .run_withdrawable(&argv, cwd, &[], &|| false)
        .expect("withdrawable");
    assert_eq!(status.and_then(|finished| finished.code), Some(1i32));
    let tail = stderr_tail::last_bazel_stderr();
    assert!(!tail.contains("an earlier run"));
    if !io::stderr().is_terminal() {
        assert!(tail.contains("lockfile_mode=error"));
    }
}

#[test]
fn a_captured_bazel_keeps_what_it_prints_on_stdout() {
    use std::io::IsTerminal as _;
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let bazel_scratch = dx_test_scratch::tempdir("dx-runner-bazel-stdout");
    let argv = [
        bazel_probe(bazel_scratch.path()),
        "--stdout-text=compile: warnings being treated as errors".to_owned(),
        "--exit-code=1".to_owned(),
    ];
    let _tail = dx_testing::serial();
    let status = runner().run(&argv, scratch.path(), &[]).expect("run");
    assert_eq!(status.code, Some(1i32));
    if !io::stderr().is_terminal() {
        assert!(stderr_tail::last_bazel_stderr().contains("warnings being treated as errors"));
    }
}

#[test]
fn free_disk_bytes_delegates() {
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    assert_ne!(runner().free_disk_bytes(cwd), None);
}

#[test]
fn the_low_disk_warning_is_claimed_once_across_runners() {
    let held = runner();
    assert!(runner().claim_low_disk_warning());
    assert!(!runner().claim_low_disk_warning());
    assert!(!Holding::new(&held, Vec::new()).claim_low_disk_warning());
}

#[test]
fn a_stopped_version_probe_reports_through_on_stop() {
    let _fork = dx_testing::forking();
    let tool = PathBuf::from(&probe_argv(&[])[0]);
    let stopping = BinaryLauncher {
        cleanup: STREAM_CLEANUP,
        inherit_stdout: InheritStdout::Never,
        on_stop: |signo| VERSION_STOPPED.store(signo, Ordering::SeqCst),
        stop: || Some(15i32),
    };
    assert_eq!(stopping.tool_version(&tool), None);
    assert_eq!(VERSION_STOPPED.load(Ordering::SeqCst), 15i32);
}

#[test]
fn a_failing_version_probe_does_not_report_a_stop() {
    let _fork = dx_testing::forking();
    let tool = PathBuf::from("/nonexistent-dx-tool");
    assert_eq!(runner().tool_version(&tool), None);
}

fn detached_descendant_argv(gate: &Path) -> Vec<String> {
    probe_argv(&[
        "--detached-descendant",
        "--descendant-own-group",
        "--descendant-hold",
        &format!("--descendant-gate={}", gate.display()),
    ])
}

#[cfg(unix)]
#[test]
fn run_returns_while_a_descendant_keeps_stdout() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-held-stdout");
    let cwd = scratch.path();
    let alive = cwd.join("descendant.alive");
    let finished = cwd.join("descendant.finished");
    let argv = probe_argv(&[
        "--stdout-text=early",
        "--detached-descendant",
        "--descendant-hold",
        &format!("--descendant-alive-lock={}", alive.display()),
        &format!("--descendant-marker={}", finished.display()),
    ]);
    let tight = BinaryLauncher {
        cleanup: CleanupBudget::new(
            Duration::from_millis(400),
            STREAM_CLEANUP.forced,
            STREAM_CLEANUP.graceful,
        ),
        ..runner()
    };
    let status = tight.run(&argv, cwd, &[]).expect("run");
    assert_eq!(status.code, Some(0i32));
    dx_testing::assert_alive_lock_released(&alive);
    assert!(!finished.exists(), "the run waited for the descendant");
}

#[cfg(unix)]
#[test]
fn run_app_hands_held_lock_to_detached_descendant() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let gate = cwd.join("descendant.gate");
    let held_scratch = dx_test_scratch::tempdir("dx-run-app-held");
    let path = held_scratch.path().join("busy");
    let held = lease::acquire_shared_at(&path, Duration::ZERO)
        .expect("free")
        .into_file();
    let status = runner()
        .run_app(&detached_descendant_argv(&gate), cwd, &[], None, &[&held])
        .expect("run_app")
        .expect("ran");
    assert_eq!(status.code, Some(0i32));
    drop(held);
    assert!(
        lease::try_lock_file(&path, false).expect("probe").is_none(),
        "the descendant keeps the lock"
    );
    fs::write(&gate, b"").expect("open the descendant gate");
    assert!(lock_comes_free(&path), "the descendant ends at the gate");
}

#[test]
fn holding_run_does_not_inherit_held() {
    let _serial = dx_testing::spawning();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let gate = cwd.join("descendant.gate");
    let holding_scratch = dx_test_scratch::tempdir("dx-holding-run");
    let path = holding_scratch.path().join("busy");
    let held = lease::acquire_shared_at(&path, Duration::ZERO)
        .expect("free")
        .into_file();
    let inner = runner();
    let holding = Holding::new(&inner, vec![&held]);
    let status = holding
        .run(&detached_descendant_argv(&gate), cwd, &[])
        .expect("run");
    assert_eq!(status.code, Some(0i32));
    drop(held);
    assert!(
        lease::try_lock_file(&path, false).expect("probe").is_some(),
        "plain runs carry no held handle; holders: {}",
        lock_holders(&path) // LCOV_EXCL_LINE - reason: failure-only message, issue: 8104
    );
    fs::write(&gate, b"").expect("open the descendant gate");
}

#[cfg(unix)]
fn lock_comes_free(path: &Path) -> bool {
    dx_test_wait::lock_free(path, dx_test_wait::time_left()).is_ok()
}

// LCOV_EXCL_START - reason: failure-only message, never evaluated when the test passes, issue: 8104
#[cfg(not(unix))]
fn lock_holders(path: &Path) -> String {
    let _: &Path = path;
    "unknown".to_owned()
}

#[cfg(unix)]
fn lock_holders(path: &Path) -> String {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(inode) = fs::metadata(path).map(|meta| meta.ino()) else {
        return "unknown".to_owned();
    };
    let Ok(locks) = fs::read_to_string("/proc/locks") else {
        return "no /proc/locks".to_owned();
    };
    let suffix = format!(":{inode}");
    let mut holders = Vec::new();
    for line in locks.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(index) = fields.iter().position(|field| field.ends_with(&suffix)) else {
            continue;
        };
        let Some(pid) = fields.get(index.saturating_sub(1)) else {
            continue;
        };
        let cmdline = fs::read(format!("/proc/{pid}/cmdline"))
            .map(|raw| String::from_utf8_lossy(&raw).replace('\0', " "))
            .unwrap_or_default();
        holders.push(format!("[{line}] pid {pid}: {}", cmdline.trim_end()));
    }
    if holders.is_empty() {
        "none".to_owned()
    } else {
        holders.join("; ")
    }
}
// LCOV_EXCL_STOP - reason: end of excluded branch, issue: 8104

#[test]
fn new_stops_on_process_interrupts() {
    let runner = BinaryLauncher::new(InheritStdout::Always, |_| {});
    assert_eq!(runner.inherit_stdout, InheritStdout::Always);
    assert_eq!((runner.stop)(), crate::interrupted());
}

#[test]
fn pinned_tool_reads_the_environment() {
    assert_eq!(
        runner().pinned_tool("DX_RUNNER_UNSET_PIN_VAR"),
        crate::PinnedVar::Unset
    );
}

#[test]
fn run_app_with_withdraw_runs_and_withdraws() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let argv = probe_argv(&["--exit-code=4"]);
    let ran = runner()
        .run_app(&argv, cwd, &[], Some(&|| false), &[])
        .expect("run_app");
    assert_eq!(ran.and_then(|status| status.code), Some(4i32));
    let withdrawn = runner()
        .run_app(&argv, cwd, &[], Some(&|| true), &[])
        .expect("run_app");
    assert_eq!(withdrawn, None);
}

#[test]
fn holding_forwards_every_runner_call() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-");
    let cwd = scratch.path();
    let inner = runner();
    let holding = Holding::new(&inner, Vec::new());
    let ok = probe_argv(&["--exit-code=0"]);
    let seven = probe_argv(&["--exit-code=7"]);
    assert_eq!(holding.run(&seven, cwd, &[]).expect("run").code, Some(7i32));
    assert_eq!(
        holding
            .run_hermetic(&seven, cwd, &[])
            .expect("hermetic")
            .code,
        Some(7i32)
    );
    assert_eq!(
        holding
            .run_without_stdout(&seven, cwd, &[])
            .expect("without stdout")
            .code,
        Some(7i32)
    );
    let withdrawn = holding
        .run_withdrawable(&ok, cwd, &[], &|| true)
        .expect("withdrawable");
    assert_eq!(withdrawn, None);
    let app = holding
        .run_app(&seven, cwd, &[], None, &[])
        .expect("run_app");
    assert_eq!(app.and_then(|status| status.code), Some(7i32));
    assert_eq!(
        holding.pinned_tool("DX_RUNNER_UNSET_PIN_VAR"),
        crate::PinnedVar::Unset
    );
    assert_eq!(
        holding.tool_version(Path::new("/nonexistent-dx-tool")),
        None
    );
    assert_ne!(holding.free_disk_bytes(cwd), None);
    assert_eq!(holding.vars(), inner.vars());
}

#[test]
fn tool_version_returns_the_first_line() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-runner-version");
    let tool = dx_testing::stub_tool(scratch.path(), "version-line");
    assert_eq!(runner().tool_version(&tool).as_deref(), Some("tool 1.2.3"));
}
