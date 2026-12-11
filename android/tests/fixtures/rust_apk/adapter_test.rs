//! Checks the argv the adb install, install-multiple, start and log runners send to adb, and how they surface adb failures.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::{stderr, text};
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    const SERIAL: &str = "emulator-5554";
    const DEFAULT_APP: &str = "com.example.dxrustapk";
    const MISSING_ADB_EXIT: i32 = 127;

    fn launcher(capture: &Path) -> Command {
        let mut command = dx_testing::command_for(&dx_testing::env_file("ADAPTER_LAUNCHER"), &[])
            .expect("launcher command");
        let _env = command.env("ADB_CAPTURE", capture);
        command
    }

    fn run_with_adb(capture: &Path) -> Output {
        let fake_adb = dx_testing::env_file("ADAPTER_ADB");
        launcher(capture)
            .arg(format!("--adb={}", fake_adb.display()))
            .run_output()
            .expect("launcher runs")
    }

    fn captured(capture: &Path) -> String {
        dx_testing::read(capture).trim_end_matches('\n').to_owned()
    }

    fn assert_apk_file(apk: &str, what: &str) {
        assert!(Path::new(apk).is_file(), "{what} names no apk file: {apk}");
    }

    #[test]
    fn adapter_sends_the_expected_adb_argv() {
        let scratch = dx_test_scratch::scratch("adapter").expect("scratch");
        let capture = scratch.path().join("adb_capture");
        fs::write(&capture, "").expect("capture file");
        let op = dx_testing::env_text("ADAPTER_OP");

        if op == "missing" {
            let run = launcher(&capture)
                .arg("--adb=/nonexistent/adb")
                .run_output()
                .expect("launcher runs");
            assert_eq!(
                run.status.code(),
                Some(MISSING_ADB_EXIT),
                "missing adb exits {:?}, want {MISSING_ADB_EXIT}",
                run.status.code()
            );
            assert!(
                stderr(&run).contains("dx-android-adb: no adb executable"),
                "missing adb names the fix: {}",
                stderr(&run)
            );
            return;
        }

        if let Some(want) = std::env::var("ADB_EXIT")
            .ok()
            .and_then(|code| code.parse::<i32>().ok())
            .filter(|code| *code != 0)
        {
            let run = run_with_adb(&capture);
            let code = run.status.code();
            assert_ne!(code, Some(0i32), "adapter hid adb failure");
            assert_eq!(code, Some(want), "adapter exits {code:?}, want {want}");
            return;
        }

        let run = run_with_adb(&capture);
        assert!(
            run.status.success(),
            "launcher failed:\n{}\n{}",
            text(&run.stdout),
            stderr(&run)
        );
        let argv = captured(&capture);
        match op.as_str() {
            "install" => {
                let prefix = format!("-s {SERIAL} install -r ");
                let apk = argv
                    .strip_prefix(&prefix)
                    .unwrap_or_else(|| panic!("install argv '{argv}' misses '{prefix}'"));
                assert_apk_file(apk, "install");
            }
            "install-multiple" => {
                let prefix = format!("-s {SERIAL} install-multiple -r ");
                let rest = argv
                    .strip_prefix(&prefix)
                    .unwrap_or_else(|| panic!("install-multiple argv '{argv}' misses '{prefix}'"));
                assert!(!rest.is_empty(), "install-multiple names no apk");
                for apk in rest.split_whitespace() {
                    assert!(
                        Path::new(apk)
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("apk")),
                        "install-multiple names a non-apk: {apk}"
                    );
                    assert_apk_file(apk, "install-multiple");
                }
            }
            "start" => {
                let app = std::env::var("ADAPTER_APP").unwrap_or_else(|_| DEFAULT_APP.to_owned());
                let want =
                    format!("-s {SERIAL} shell am start -n {app}/android.app.NativeActivity");
                assert_eq!(argv, want, "start argv differs");
            }
            "log" => {
                let want = format!("-s {SERIAL} logcat -d");
                assert_eq!(argv, want, "log argv differs");
            }
            other => panic!("unknown adapter op '{other}'"),
        }
    }
}
