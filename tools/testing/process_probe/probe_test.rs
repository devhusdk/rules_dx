#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use core::time::Duration;
    use std::env;
    use std::fs;
    use std::io::{self, Write as _};
    #[cfg(unix)]
    use std::path::Path;
    use std::path::PathBuf;
    #[cfg(unix)]
    use std::process::Child;
    use std::process::Command;
    use std::time::Instant;

    const ABSENT: &str = "DX_PROBE_ABSENT_9F2C1D";

    #[cfg(unix)]
    struct Probe(Child);

    #[cfg(unix)]
    impl Drop for Probe {
        fn drop(&mut self) {
            drop(self.0.kill());
            drop(self.0.wait());
        }
    }

    struct Release(PathBuf);

    impl Release {
        fn fire(&self) {
            if let Err(error) = fs::write(&self.0, b"") {
                drop(writeln!(
                    io::stderr(),
                    "cannot open gate {}: {error}",
                    self.0.display()
                ));
            }
        }
    }

    impl Drop for Release {
        fn drop(&mut self) {
            self.fire();
        }
    }

    fn probe() -> PathBuf {
        dx_testing::process_probe()
    }

    fn run(args: &[&str]) -> dx_testing::Run {
        dx_testing::run(&probe(), args, &[]).expect("probe must execute")
    }

    fn run_with(args: &[&str], envs: &[(&str, &str)]) -> dx_testing::Run {
        dx_testing::run(&probe(), args, envs).expect("probe must execute")
    }

    #[test]
    fn help_names_every_flag_and_exits_zero() {
        let run = run(&["--help"]);
        assert_eq!(run.status.code(), Some(0i32));
        for flag in [
            "--exit-code",
            "--stdout-bytes",
            "--stderr-bytes",
            "--stdout-text",
            "--stderr-text",
            "--sleep-ms",
            "--gate",
            "--require-env",
            "--forbid-env",
            "--print-env",
            "--print-env-all",
            "--print-argv",
            "--print-cwd",
            "--print-exe",
            "--spawn-descendant",
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-exit",
            "--descendant-sleep-ms",
            "--descendant-stdout-bytes",
            "--descendant-marker",
            "--marker",
            "--started",
            "--alive-lock",
            "--descendant-alive-lock",
            "--descendant-gate",
            "--raise-signal",
            "--count-sigint",
            "--ctrl-c-console",
            "--ignore-console-ctrl",
            "--help",
        ] {
            assert!(
                run.stdout.contains(flag),
                "usage must document {flag}: {}",
                run.stdout
            );
        }
    }

    #[test]
    fn chosen_exit_status_reaches_the_parent() {
        assert_eq!(run(&["--exit-code=0"]).status.code(), Some(0i32));
        assert_eq!(run(&["--exit-code=7"]).status.code(), Some(7i32));
        assert_eq!(run(&["--exit-code=255"]).status.code(), Some(255i32));
    }

    #[test]
    fn stdout_and_stderr_byte_counts_are_exact() {
        let run = run(&["--stdout-bytes=5", "--stderr-bytes=3"]);
        assert_eq!(run.status.code(), Some(0i32));
        assert_eq!(run.stdout, "\0\0\0\0\0");
        assert_eq!(run.stderr, "\0\0\0");
    }

    #[test]
    fn text_is_written_before_the_byte_fill() {
        let run = run(&[
            "--stdout-text=hi",
            "--stdout-bytes=2",
            "--stderr-text=oops",
            "--stderr-bytes=1",
        ]);
        assert_eq!(run.stdout, "hi\0\0");
        assert_eq!(run.stderr, "oops\0");
    }

    #[test]
    fn sleeping_holds_the_child_before_it_exits() {
        let started = Instant::now();
        let run = run(&["--sleep-ms=60", "--exit-code=4"]);
        assert_eq!(run.status.code(), Some(4i32));
        assert!(
            started.elapsed().as_millis() >= 50,
            "probe exited after {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_gate_file_ends_the_sleep() {
        let scratch = dx_test_scratch::scratch("probe-gate").unwrap();
        let gate = scratch.path().join("gate");
        fs::write(&gate, b"").expect("gate");
        let run = run(&[
            &format!("--gate={}", gate.display()),
            "--sleep-ms=30000",
            "--exit-code=5",
        ]);
        assert_eq!(run.status.code(), Some(5i32));
    }

    #[test]
    fn required_environment_pins_a_value() {
        let held = run_with(
            &["--require-env=DX_PROBE_HELD=kept"],
            &[("DX_PROBE_HELD", "kept")],
        );
        assert_eq!(held.status.code(), Some(0i32));
        let wrong = run_with(
            &["--require-env=DX_PROBE_HELD=kept"],
            &[("DX_PROBE_HELD", "other")],
        );
        assert_eq!(wrong.status.code(), Some(70i32));
        assert!(
            wrong.stderr.contains("DX_PROBE_HELD must hold kept"),
            "{}",
            wrong.stderr
        );
        let missing = run(&[&format!("--require-env={ABSENT}=kept")]);
        assert_eq!(missing.status.code(), Some(70i32));
        let unset = run(&[&format!("--require-env={ABSENT}")]);
        assert_eq!(unset.status.code(), Some(70i32));
    }

    #[test]
    fn forbidden_environment_reports_a_set_name() {
        let clear = run(&[&format!("--forbid-env={ABSENT}")]);
        assert_eq!(clear.status.code(), Some(0i32));
        let set = run_with(
            &["--forbid-env=DX_PROBE_HELD"],
            &[("DX_PROBE_HELD", "kept")],
        );
        assert_eq!(set.status.code(), Some(71i32));
        assert!(
            set.stderr.contains("DX_PROBE_HELD is set"),
            "{}",
            set.stderr
        );
    }

    #[test]
    fn print_env_reports_set_and_unset_names() {
        let run = run_with(
            &[
                "--print-env=DX_PROBE_HELD",
                &format!("--print-env={ABSENT}"),
            ],
            &[("DX_PROBE_HELD", "kept")],
        );
        assert_eq!(run.status.code(), Some(0i32));
        assert_eq!(run.stdout, "kept\n<unset>\n");
    }

    #[test]
    fn print_env_all_lists_sorted_variables() {
        let run = run_with(
            &["--print-env-all"],
            &[("DX_PROBE_HELD", "kept"), ("DX_PROBE_ALPHA", "1")],
        );
        assert_eq!(run.status.code(), Some(0i32));
        assert!(
            run.stdout.contains("\nDX_PROBE_ALPHA=1\n"),
            "{}",
            run.stdout
        );
        assert!(
            run.stdout.contains("\nDX_PROBE_HELD=kept\n"),
            "{}",
            run.stdout
        );
        let alpha = run.stdout.find("DX_PROBE_ALPHA=1").expect("alpha variable");
        let held = run
            .stdout
            .find("DX_PROBE_HELD=kept")
            .expect("held variable");
        assert!(
            alpha < held,
            "variables print in sorted order: {}",
            run.stdout
        );
    }

    #[test]
    fn print_argv_echoes_one_argument_per_line() {
        let run = run(&["--print-argv", "--descendant-exit=0"]);
        assert_eq!(run.status.code(), Some(0i32));
        assert_eq!(run.stdout, "--print-argv\n--descendant-exit=0\n");
    }

    #[test]
    fn print_cwd_reports_the_working_directory() {
        let run = run(&["--print-cwd"]);
        assert_eq!(run.status.code(), Some(0i32));
        let cwd = env::current_dir().expect("readable working directory");
        assert_eq!(run.stdout, format!("{}\n", cwd.to_string_lossy()));
    }

    #[test]
    fn a_logged_call_records_its_call_and_answers_from_the_environment() {
        let scratch_tmp = dx_test_scratch::scratch("probe-call").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let log = scratch.join("argv.txt");
        let log_text = log.to_string_lossy().into_owned();
        let run = run_with(
            &["--nohome_rc", "query", "kind(rule, //pkg:*)"],
            &[
                ("PROCESS_PROBE_CALL_LOG", &log_text),
                ("PROCESS_PROBE_CALL_STDOUT", "//pkg:alpha\n"),
                ("PROCESS_PROBE_CALL_STDERR", "probe: refused\n"),
                ("PROCESS_PROBE_CALL_EXIT", "3"),
            ],
        );
        assert_eq!(run.status.code(), Some(3i32), "{}", run.stderr);
        assert_eq!(run.stdout, "//pkg:alpha\n");
        assert_eq!(run.stderr, "probe: refused\n");
        let cwd = env::current_dir().expect("readable working directory");
        let recorded = fs::read_to_string(&log).expect("call log");
        assert_eq!(
            recorded,
            format!(
                "{}\n--nohome_rc\nquery\nkind(rule, //pkg:*)\n",
                cwd.to_string_lossy()
            )
        );
    }

    #[test]
    fn print_exe_reports_the_probe_binary() {
        let run = run(&["--print-exe"]);
        assert_eq!(run.status.code(), Some(0i32));
        let printed = fs::canonicalize(run.stdout.trim()).expect("printed path exists");
        let expected = fs::canonicalize(probe()).expect("probe path exists");
        assert_eq!(printed, expected);
    }

    #[test]
    fn a_descendant_contributes_bytes_and_status() {
        let run = run(&[
            "--spawn-descendant",
            "--stdout-bytes=2",
            "--descendant-stdout-bytes=3",
            "--descendant-exit=9",
        ]);
        assert_eq!(run.status.code(), Some(9i32));
        assert_eq!(run.stdout.len(), 5, "both generations write to one pipe");
        assert_eq!(run.stdout, "\0\0\0\0\0");
    }

    #[test]
    fn a_descendant_sleeps_before_the_parent_exits() {
        let started = Instant::now();
        let run = run(&["--spawn-descendant", "--descendant-sleep-ms=60"]);
        assert_eq!(run.status.code(), Some(0i32));
        assert!(
            started.elapsed().as_millis() >= 50,
            "parent exited after {:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_started_file_exists_while_the_probe_still_sleeps() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-started").unwrap();
        let started = scratch_tmp.path().join("started");
        let gate = scratch_tmp.path().join("gate");
        let mut child = Command::new(probe())
            .arg(format!("--started={}", started.display()))
            .arg(format!("--gate={}", gate.display()))
            .arg("--sleep-ms=30000")
            .spawn()
            .expect("probe starts");
        let seen = dx_test_wait::path_appears(&started, Duration::from_secs(20));
        let running = child.try_wait().expect("poll").is_none();
        fs::write(&gate, b"").expect("open the gate");
        let status = child.wait().expect("probe ends");
        assert!(seen.is_ok(), "the started file never appeared: {seen:?}");
        assert!(running, "the probe had already ended");
        assert_eq!(status.code(), Some(0i32));
    }

    #[test]
    fn a_waited_descendant_marker_records_a_normal_end() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-waited-marker").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let marker = scratch.join("descendant.finished");
        let run = run(&[
            "--spawn-descendant",
            "--descendant-sleep-ms=10",
            &format!("--descendant-marker={}", marker.display()),
        ]);
        assert_eq!(run.status.code(), Some(0i32));
        assert!(
            marker.exists(),
            "a surviving descendant creates its marker: {}",
            marker.display()
        );
    }

    #[test]
    fn a_detached_descendant_runs_without_supplying_the_exit_status() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-detached-marker").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let marker = scratch.join("descendant.finished");
        let run = run(&[
            "--detached-descendant",
            "--exit-code=3",
            "--descendant-exit=9",
            "--descendant-sleep-ms=50",
            &format!("--descendant-marker={}", marker.display()),
        ]);
        assert_eq!(
            run.status.code(),
            Some(3i32),
            "the parent exits with its own code while the descendant runs"
        );
        assert!(
            marker.exists(),
            "the detached descendant runs to its normal end: {}",
            marker.display()
        );
    }

    #[test]
    fn a_missing_value_is_a_usage_error() {
        for arg in [
            "--exit-code",
            "--stdout-bytes",
            "--require-env",
            "--forbid-env",
            "--print-env",
            "--marker",
            "--descendant-marker",
            "--alive-lock",
            "--descendant-alive-lock",
        ] {
            let run = run(&[arg]);
            assert_eq!(run.status.code(), Some(64i32), "{arg} must be rejected");
            assert!(run.stderr.contains("needs a value"), "{}", run.stderr);
        }
        for arg in ["--alive-lock=", "--descendant-alive-lock="] {
            let run = run(&[arg]);
            assert_eq!(run.status.code(), Some(64i32), "{arg} must be rejected");
            assert!(run.stderr.contains("needs a path"), "{}", run.stderr);
        }
    }

    #[test]
    fn a_malformed_value_is_a_usage_error() {
        for arg in [
            "--exit-code=abc",
            "--exit-code=256",
            "--sleep-ms=-1",
            "--nope=1",
        ] {
            let run = run(&[arg]);
            assert_eq!(run.status.code(), Some(64i32), "{arg} must be rejected");
            assert!(run.stderr.contains("process_probe:"), "{}", run.stderr);
        }
    }

    #[test]
    fn a_switch_with_a_value_is_a_usage_error() {
        for arg in [
            "--print-cwd=1",
            "--print-argv=",
            "--spawn-descendant=yes",
            "--detached-descendant=1",
        ] {
            let run = run(&[arg]);
            assert_eq!(run.status.code(), Some(64i32), "{arg} must be rejected");
            assert!(run.stderr.contains("takes no value"), "{}", run.stderr);
        }
    }

    #[test]
    fn a_usage_error_documents_the_grammar() {
        let run = run(&["--nope=1"]);
        assert_eq!(run.status.code(), Some(64i32));
        assert!(
            run.stderr.contains("Usage: process_probe"),
            "{}",
            run.stderr
        );
    }

    #[test]
    fn the_console_ctrl_flags_parse_and_fail_off_windows() {
        let bad = run(&["--ctrl-c-console=abc"]);
        assert_eq!(bad.status.code(), Some(64i32));
        assert!(bad.stderr.contains("needs a number"), "{}", bad.stderr);
        let switch = run(&["--ignore-console-ctrl=1"]);
        assert_eq!(switch.status.code(), Some(64i32));
        assert!(
            switch.stderr.contains("takes no value"),
            "{}",
            switch.stderr
        );
        if cfg!(not(windows)) {
            for flag in ["--ctrl-c-console=1", "--ignore-console-ctrl"] {
                let run = run(&[flag]);
                assert_eq!(run.status.code(), Some(64i32), "{flag}");
                assert!(run.stderr.contains("need windows"), "{}", run.stderr);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_raised_signal_kills_the_probe() {
        use std::os::unix::process::ExitStatusExt as _;
        let run = run(&["--raise-signal=15"]);
        assert_eq!(run.status.code(), None);
        assert_eq!(run.status.signal(), Some(15i32));
    }

    #[cfg(unix)]
    fn sigints_logged(log: &Path, expected: usize) -> Vec<u8> {
        let logged = || fs::read(log).expect("log");
        let what = format!("the probe logging {expected} SIGINTs");
        if let Err(error) = dx_test_wait::watch_until(log, &what, Duration::from_secs(10), || {
            logged().len() >= expected
        }) {
            panic!("{error}; it logged {}", logged().len());
        }
        logged()
    }

    #[cfg(unix)]
    #[test]
    fn counted_sigints_are_logged_and_do_not_stop_the_probe() {
        unsafe extern "C" {
            fn kill(pid: i32, signo: i32) -> i32;
        }
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-sigint").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let log = scratch.join("sigint.log");
        let gate = scratch.join("probe.release");
        let mut child = Probe(
            Command::new(probe())
                .arg(format!("--count-sigint={}", log.display()))
                .arg(format!("--gate={}", gate.display()))
                .arg("--sleep-ms=30000")
                .spawn()
                .expect("probe starts"),
        );
        dx_testing::wait_armed(&log);
        for n in 1..=2 {
            let pid = i32::try_from(child.0.id()).unwrap();
            // SAFETY: kill takes plain integers and has no memory preconditions.
            let rc = unsafe { kill(pid, 2i32) };
            assert_eq!(rc, 0i32);
            drop(sigints_logged(&log, n));
        }
        assert_eq!(
            child.0.try_wait().expect("probe status"),
            None,
            "the probe died from a SIGINT"
        );
        assert_eq!(fs::read(&log).expect("log"), b"II");
        fs::write(&gate, b"").expect("release the probe");
        let status = dx_test_wait::child_exits(&mut child.0, Duration::from_secs(10))
            .unwrap_or_else(|error| {
                panic!("the probe did not exit after its gate opened: {error}")
            });
        assert_eq!(status.code(), Some(0i32), "the probe must exit cleanly");
    }

    #[cfg(unix)]
    #[test]
    fn a_marked_stop_is_logged_and_the_probe_resumes() {
        unsafe extern "C" {
            fn kill(pid: i32, signo: i32) -> i32;
        }
        const SIGTSTP: i32 = if cfg!(target_os = "linux") { 20 } else { 18 };
        const SIGCONT: i32 = if cfg!(target_os = "linux") { 18 } else { 19 };
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-stop").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let log = scratch.join("stopped");
        let gate = scratch.join("probe.release");
        let mut child = Probe(
            Command::new(probe())
                .arg(format!("--stop-marker={}", log.display()))
                .arg(format!("--gate={}", gate.display()))
                .arg("--sleep-ms=30000")
                .spawn()
                .expect("probe starts"),
        );
        dx_testing::wait_armed(&log);
        let pid = i32::try_from(child.0.id()).unwrap();
        // SAFETY: kill takes plain integers and has no memory preconditions.
        assert_eq!(unsafe { kill(pid, SIGTSTP) }, 0i32);
        let marked =
            dx_test_wait::watch_until(&log, "the stop marker", Duration::from_secs(10), || {
                fs::metadata(&log).is_ok_and(|meta| meta.len() > 0)
            });
        assert!(marked.is_ok(), "{marked:?}");
        // SAFETY: kill takes plain integers and has no memory preconditions.
        assert_eq!(unsafe { kill(pid, SIGCONT) }, 0i32);
        fs::write(&gate, b"").expect("release the probe");
        let status = dx_test_wait::child_exits(&mut child.0, Duration::from_secs(10))
            .unwrap_or_else(|error| panic!("the probe did not exit after resuming: {error}"));
        assert_eq!(status.code(), Some(0i32), "the probe must exit cleanly");
    }

    #[test]
    fn an_own_group_descendant_does_not_hold_the_parent_output() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-own-group").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let marker = scratch.join("descendant.finished");
        let lock = scratch.join("descendant.alive");
        let release = Release(scratch.join("descendant.release"));
        let run = run(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            "--descendant-stdout-bytes=16",
            &format!("--descendant-marker={}", marker.display()),
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-gate={}", release.0.display()),
        ]);
        assert_eq!(run.status.code(), Some(0i32));
        assert!(run.stdout.is_empty(), "{:?}", run.stdout);
        assert!(
            !marker.exists(),
            "the parent waited for its descendant: {}",
            marker.display()
        );
        assert!(
            dx_testing::alive_lock_held(&lock),
            "output() must return while the descendant lives"
        );
        release.fire();
        dx_testing::assert_alive_lock_released(&lock);
    }

    #[test]
    fn an_alive_lock_is_held_until_the_probe_dies() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-alive-lock").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let lock = scratch.join("probe.alive");
        let mut child = Command::new(probe())
            .arg(format!("--alive-lock={}", lock.display()))
            .arg("--sleep-ms=30000")
            .spawn()
            .expect("probe starts");
        dx_testing::wait_armed(&lock);
        assert!(
            dx_testing::alive_lock_held(&lock),
            "a live probe must hold its lock"
        );
        child.kill().expect("probe is killed");
        let status = child.wait().expect("probe is reaped");
        assert!(!status.success(), "a killed probe must not report success");
        dx_testing::assert_alive_lock_released(&lock);
    }

    #[test]
    fn a_detached_descendant_holds_its_lock_before_the_parent_exits() {
        let scratch_tmp = dx_test_scratch::scratch("dx-probe-descendant-lock").unwrap();
        let scratch = scratch_tmp.path().to_path_buf();
        let lock = scratch.join("descendant.alive");
        let release = Release(scratch.join("descendant.release"));
        let run = run(&[
            "--detached-descendant",
            "--descendant-own-group",
            "--descendant-sleep-ms=30000",
            &format!("--descendant-alive-lock={}", lock.display()),
            &format!("--descendant-gate={}", release.0.display()),
        ]);
        assert_eq!(run.status.code(), Some(0i32), "{}", run.stderr);
        assert!(
            lock.exists(),
            "the parent exited before its descendant armed"
        );
        assert!(
            dx_testing::alive_lock_held(&lock),
            "the descendant must hold its lock"
        );
        release.fire();
        dx_testing::assert_alive_lock_released(&lock);
    }

    #[test]
    fn a_fake_bazel_run_records_its_launch_and_holds_an_app() {
        let scratch_tmp = dx_test_scratch::scratch("probe-fake-bazel").unwrap();
        let dir = scratch_tmp.path().to_path_buf();
        let dir_text = dir.to_string_lossy().into_owned();
        let envs = [("PROCESS_PROBE_BAZEL_DIR", dir_text.as_str())];
        assert_eq!(
            dx_testing::run(&probe(), &["info"], &envs)
                .expect("probe must execute")
                .status
                .code(),
            Some(0i32)
        );
        assert_eq!(
            dx_testing::run(&probe(), &["build", "//app:bin"], &envs)
                .expect("probe must execute")
                .status
                .code(),
            Some(0i32)
        );
        fs::write(dir.join("stop"), "").expect("stop file");
        let run =
            dx_testing::run(&probe(), &["run", "//app:bin"], &envs).expect("probe must execute");
        assert_eq!(run.status.code(), Some(0i32), "{}", run.stderr);
        assert_eq!(
            fs::read_to_string(dir.join("start-1")).expect("first launch"),
            "build //app:bin"
        );
        assert_eq!(
            fs::read_to_string(dir.join("start-2")).expect("second launch"),
            "run //app:bin"
        );
        assert!(dir.join("alive-2").exists());
        assert!(!dir.join("start-3").exists());
    }
}
