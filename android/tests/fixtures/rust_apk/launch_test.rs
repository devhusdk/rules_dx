#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::stderr;
    use std::path::Path;
    use std::process::Output;

    fn launch(app: &str, adb: &Path, capture: &Path, exit: &str) -> Output {
        dx_testing::command_for(&dx_testing::env_file("LAUNCH_ADB").with_file_name(app), &[])
            .expect("launcher command")
            .env("ADB", adb)
            .env("ADB_CAPTURE", capture)
            .env("ADB_EXIT", exit)
            .run_output()
            .unwrap_or_else(|error| panic!("{app}: {error}"))
    }

    #[test]
    fn an_app_installs_its_own_packages_and_opens_its_own_id() {
        let scratch = dx_test_scratch::tempdir("launch");
        let adb = dx_testing::env_file("LAUNCH_ADB");
        for (app, verb, id) in [
            ("custom_apk", "install", "org.example.custom.dxrustapk"),
            (
                "test_bundle_set",
                "install-multiple",
                "com.example.dxbundle",
            ),
        ] {
            let capture = scratch.path().join(app);
            let run = launch(app, &adb, &capture, "0");
            assert!(run.status.success(), "{app}: {}", stderr(&run));
            let calls = dx_testing::read(&capture);
            let (install, open) = calls.trim_end().split_once('\n').expect("two calls");
            let apks = install
                .strip_prefix(&format!("-s emulator-5554 {verb} -r "))
                .unwrap_or_else(|| panic!("{app} ran {install}"));
            for apk in apks.split_whitespace() {
                assert!(Path::new(apk).is_file(), "{app} installs no file at {apk}");
            }
            assert_eq!(
                open,
                format!("-s emulator-5554 shell am start -n '{id}/.Main'")
            );
        }
    }

    #[test]
    fn a_failed_adb_is_the_exit_code_of_the_run() {
        let scratch = dx_test_scratch::tempdir("launch_exit");
        let capture = scratch.path().join("calls");
        let adb = dx_testing::env_file("LAUNCH_ADB");
        let failed = launch("custom_apk", &adb, &capture, "3");
        assert_eq!(failed.status.code(), Some(3), "{}", stderr(&failed));
        let missing = launch("custom_apk", Path::new("/nonexistent/adb"), &capture, "0");
        assert_eq!(missing.status.code(), Some(127), "{}", stderr(&missing));
    }
}
