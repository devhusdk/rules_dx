#[cfg(test)]
mod tests {
    use dx_os_sys_core::process::{SIGKILL, SIGTERM, signal};
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::os::unix::process::CommandExt as _;
    use std::process::Command;
    use std::time::Duration;

    const START: Duration = Duration::from_secs(30);
    const STOP: Duration = Duration::from_secs(5);

    fn ending(name: &str) -> Command {
        let launcher = dx_testing::env_rootpath_ending("DX_ENDINGS", "endings.launcher/endings");
        let binary = launcher.as_str().replace("endings.launcher/", "");
        let mut command = Command::new(launcher.resolve());
        let _unused = command
            .env("DX_TEST_BINARY", dx_testing::rlocation_key(&binary))
            .args(["--exact", "--nocapture", name]);
        command
    }

    fn run(name: &str) -> (Option<i32>, String) {
        let output = ending(name)
            .run_output()
            .unwrap_or_else(|error| panic!("start {name}: {error}"));
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (output.status.code(), text)
    }

    #[test]
    fn a_passing_test_exits_with_0() {
        let (code, text) = run("passes");
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains("passing"), "{text}");
    }

    #[test]
    fn a_failing_test_exits_with_the_code_of_its_binary() {
        let (code, text) = run("fails");
        assert_eq!(code, Some(101), "{text}");
        assert!(text.contains("failing"), "{text}");
    }

    #[test]
    fn a_crashing_test_fails() {
        let (code, text) = run("aborts");
        assert!(text.contains("aborting"), "exit code {code:?}: {text}");
        assert_ne!(code, Some(0), "{text}");
    }

    #[test]
    fn stopping_the_launcher_stops_the_test() {
        let scratch = dx_test_scratch::tempdir("simulator_endings");
        let pid_file = scratch.path().join("pid");
        let mut launcher = ending("hangs")
            .env("DX_PID_FILE", &pid_file)
            .process_group(0)
            .spawn()
            .unwrap_or_else(|error| panic!("start the launcher: {error}"));
        let group = launcher.id().cast_signed().saturating_neg();
        let started = dx_test_wait::path_appears(&pid_file, START);
        drop(signal(group, SIGTERM));
        if dx_test_wait::child_exits(&mut launcher, STOP).is_err() {
            drop(signal(group, SIGKILL));
            let _unused = launcher
                .wait()
                .unwrap_or_else(|error| panic!("reap the launcher: {error}"));
        }
        started.unwrap_or_else(|error| panic!("the test never started: {error}"));
        let text = fs::read_to_string(&pid_file)
            .unwrap_or_else(|error| panic!("read {}: {error}", pid_file.display()));
        let pid: u32 = text
            .parse()
            .unwrap_or_else(|error| panic!("pid {text:?}: {error}"));
        let gone = dx_test_wait::pid_gone(pid, STOP);
        if gone.is_err() {
            drop(signal(pid.cast_signed(), SIGKILL));
        }
        gone.unwrap_or_else(|error| panic!("the simulator still runs the test: {error}"));
    }
}
