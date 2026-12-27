#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Child, Command, ExitStatus, Stdio};

    use dx_os_sys_core::process::{SIGTERM, signal};

    const CANARY: &str = "canaryvalue";
    const SESSION_LOG: &str = "\
2026-12-27 10:00:00.123 xcodebuild[12:34] [MT] IDETestOperationsObserver: 5.0 elapsed
10:00:01.000 xcodebuild[12:34] Beginning test session Ledger-1A at 2026
10:00:02.000 xcodebuild[12:34] Launching with DX_KEY=canaryvalue
10:00:03.000 xcodebuild[12:34] Launching with --key=canaryvalue
10:00:04.000 xcodebuild[12:34] {\\\"DX_KEY\\\": \\\"canaryvalue\\\"}
    DX_KEY = canaryvalue;
canaryvalue
";
    const KEPT: &str = "\
== Session-Ledger.log
2026-12-27 10:00:00.123 xcodebuild[12:34] IDETestOperationsObserver
10:00:01.000 xcodebuild[12:34] Beginning test session
10:00:02.000 xcodebuild[12:34] Launching with
10:00:03.000 xcodebuild[12:34] Launching with
10:00:04.000 xcodebuild[12:34]
";

    fn xcodebuild_step() -> String {
        let script = dx_testing::read(&dx_testing::env_file("DX_RUNNER_SCRIPT"));
        let start = script
            .find("  trap 'wait; exit 143' TERM\n")
            .expect("the runner script starts xcodebuild under the watcher");
        let end = "|| test_exit_code=$?\n";
        let step = script.get(start..).expect("the step");
        let length = step.find(end).expect("the end of the step") + end.len();
        step.get(..length).expect("the step").to_owned()
    }

    fn start(work: &Path, ending: &str) -> Child {
        for directory in ["bin", "outputs", "run"] {
            fs::create_dir_all(work.join(directory)).expect("create a directory");
        }
        dx_testing::shell_script(
            &work.join("bin/xcodebuild"),
            &format!(
                "logs='{work}/run/derived_data/Logs/Test'\nmkdir -p \"$logs\"\nprintf '%s' \"{SESSION_LOG}\" > \"$logs/Session-Ledger.log\"\nmkfifo '{work}/never'\n: > '{work}/started'\n{ending}\n",
                work = work.display()
            ),
        );
        let runner = work.join("runner.sh");
        dx_testing::shell_script(
            &runner,
            &format!(
                "set -euo pipefail\ntest_tmp_dir='{work}/run'\ntestlog='{work}/run/test.log'\ntest_exit_code=0\nargs=(-key {CANARY})\ntrap 'rm -rf \"$test_tmp_dir\"' EXIT\n{step}exit \"$test_exit_code\"\n",
                work = work.display(),
                step = xcodebuild_step()
            ),
        );
        Command::new("bash")
            .arg(&runner)
            .env(
                "PATH",
                dx_testing::path_with_system_tools(&work.join("bin")),
            )
            .env("DX_KEY", CANARY)
            .env("TEST_UNDECLARED_OUTPUTS_DIR", work.join("outputs"))
            .stdout(Stdio::null())
            .stderr(File::create(work.join("stderr")).expect("create the log"))
            .process_group(0)
            .spawn()
            .expect("start the runner")
    }

    fn finish(mut child: Child) -> ExitStatus {
        dx_test_wait::child_exits(&mut child, dx_test_wait::time_left()).expect("the runner ends")
    }

    #[test]
    fn a_stopped_run_reports_the_machine_and_keeps_the_logs_without_values() {
        let scratch = dx_test_scratch::tempdir("xcodebuild_stopped");
        let work = scratch.path();
        let child = start(work, &format!("read -r _ < '{}/never'", work.display()));
        dx_test_wait::path_appears(&work.join("started"), dx_test_wait::time_left())
            .expect("xcodebuild starts");
        dx_test_wait::path_appears(&work.join("run/test.log"), dx_test_wait::time_left())
            .expect("tee starts");
        let group = i32::try_from(child.id()).expect("pid");
        signal(-group, SIGTERM).expect("stop the runner as Bazel does");
        let status = finish(child);
        let report = dx_testing::read(&work.join("stderr"));
        assert_eq!(status.code(), Some(143), "{report}");
        let order: Vec<usize> = [
            "xcodebuild was stopped after",
            "load average",
            "process\n",
            "CPU time of this script",
        ]
        .iter()
        .map(|part| {
            report
                .find(part)
                .unwrap_or_else(|| panic!("no {part:?} in {report}"))
        })
        .collect();
        assert!(order.is_sorted(), "{report}");
        let processes = report
            .lines()
            .skip_while(|line| !line.ends_with("| process"))
            .skip(1)
            .take_while(|line| !line.starts_with("CPU time"));
        assert!(
            processes.clone().count() > 0
                && processes.clone().all(|line| {
                    let mut columns = line.split_whitespace();
                    let cpu = columns.next().expect("CPU %");
                    let memory = columns.next().expect("memory");
                    cpu.replace(',', ".").parse::<f64>().is_ok() && memory.parse::<u64>().is_ok()
                }),
            "{report}"
        );
        assert!(!report.contains(CANARY), "{report}");
        assert_eq!(
            dx_testing::read(&work.join("outputs/xcodebuild_logs.txt")),
            KEPT
        );
        assert!(!work.join("run").exists(), "the runner cleans up");
    }

    #[test]
    fn a_failed_run_keeps_its_exit_code_and_the_logs_without_values() {
        let scratch = dx_test_scratch::tempdir("xcodebuild_failed");
        let status = finish(start(scratch.path(), "exit 65"));
        assert_eq!(status.code(), Some(65));
        assert_eq!(
            dx_testing::read(&scratch.path().join("outputs/xcodebuild_logs.txt")),
            KEPT
        );
    }

    #[test]
    fn a_passed_run_keeps_nothing() {
        let scratch = dx_test_scratch::tempdir("xcodebuild_passed");
        let status = finish(start(scratch.path(), "exit 0"));
        assert_eq!(status.code(), Some(0));
        let kept = fs::read_dir(scratch.path().join("outputs")).expect("outputs");
        assert_eq!(kept.count(), 0);
    }
}
