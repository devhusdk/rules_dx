#[cfg(test)]
mod tests {
    use dx_test_scratch::KillOnDrop;
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    struct Mac {
        android: PathBuf,
        apps: PathBuf,
        vars: Vec<(&'static str, String)>,
    }

    fn run(script: &str, args: &[&str], work: &Path, vars: &[(&str, &str)]) -> Output {
        command(script, args, work, vars)
            .run_output()
            .expect("run script")
    }

    fn command(script: &str, args: &[&str], work: &Path, vars: &[(&str, &str)]) -> Command {
        let mut command = Command::new("bash");
        let _unused: &mut Command = command
            .arg(dx_testing::env_file(script))
            .args(args)
            .current_dir(work)
            .env_clear()
            .env(
                "PATH",
                dx_testing::path_with_system_tools(&work.join("bin")),
            )
            .env("RUNNER_TEMP", work.join("temp"))
            .env("GITHUB_PATH", work.join("github_path"))
            .env("GITHUB_ENV", work.join("github_env"))
            .envs(vars.iter().copied());
        command
    }

    fn build_dx(work: &Path, vars: &[(&str, &str)]) -> String {
        let out = work.join("out");
        fs::create_dir_all(out.join("cli/cli")).expect("out dir");
        fs::write(out.join("cli/cli/dx"), "dx binary").expect("dx");
        let fake = format!(
            "echo \"$*\" >> '{log}'\nln -s '{out}' bazel-bin\n",
            log = work.join("calls").display(),
            out = out.display()
        );
        let bazel = work.join("bazel_fake");
        dx_testing::shell_script(&bazel, &fake);
        let done = command("DX_BUILD_DX_SH", &[], work, vars)
            .env("BAZEL_BIN", &bazel)
            .run_output()
            .expect("run build_dx.sh");
        dx_testing::assert_success(&done);
        dx_testing::read(&work.join("calls"))
    }

    #[test]
    fn dx_is_built_and_located_with_one_bazel_command() {
        let scratch = dx_test_scratch::tempdir("build_dx");
        let work = scratch.path();
        let calls = build_dx(
            work,
            &[
                ("BAZEL_CONFIG", "--config=ci"),
                ("BB_ARGS", "--remote_cache=x"),
            ],
        );
        let words: Vec<&str> = calls.split_whitespace().collect();
        assert_eq!(calls.lines().count(), 1, "{calls}");
        assert_eq!(words.first(), Some(&"build"), "{calls}");
        assert_eq!(words.last(), Some(&"//cli/cli:dx"), "{calls}");
        assert!(words.contains(&"--config=ci"), "{calls}");
        assert!(words.contains(&"--remote_cache=x"), "{calls}");
        assert_eq!(dx_testing::read(&work.join("temp/dx-path/dx")), "dx binary");
        assert_eq!(
            dx_testing::read(&work.join("github_path")).trim_end(),
            work.join("temp/dx-path").to_str().unwrap()
        );
    }

    #[test]
    fn the_dx_build_writes_its_profile_next_to_those_of_dx() {
        let scratch = dx_test_scratch::tempdir("build_dx_profile");
        let work = scratch.path();
        let profiles = work.join("profiles");
        let calls = build_dx(
            work,
            &[("DX_PROFILE_DIR", profiles.to_str().expect("utf-8 path"))],
        );
        let flag = format!("--profile={}/setup-dx.json.gz", profiles.display());
        assert!(calls.split_whitespace().any(|word| word == flag), "{calls}");
        assert!(profiles.is_dir(), "Bazel does not create the directory");
        assert!(!build_dx(&work.join("other"), &[]).contains("--profile"));
    }

    fn mac(failing_delete: &str, work: &Path, apps_to_make: &[&str]) -> Mac {
        let apps = work.join("Applications");
        for app in apps_to_make {
            fs::create_dir_all(apps.join(app).join("Contents/Developer")).expect("app");
        }
        let android = work.join("android");
        fs::create_dir_all(&android).expect("android");
        dx_testing::shell_script(
            &work.join("bin/xcode-select"),
            &format!(
                "echo '{}'\n",
                apps.join("Xcode_16.app/Contents/Developer").display()
            ),
        );
        dx_testing::shell_script(&work.join("bin/df"), "");
        dx_testing::shell_script(
            &work.join("bin/sleep"),
            &format!(
                "[ \"$1\" != 1 ] || echo x >> {}/full_waits\n",
                work.display()
            ),
        );
        dx_testing::shell_script(
            &work.join("bin/sudo"),
            "case \"$*\" in\n  *\"$ANDROID_HOME\"*) \"$DX_PROCESS_PROBE\" --hold --gate=\"$ANDROID_GO\" ;;\n  *\"rm -rf\"*\"$FAIL_DELETE\"*) exit 1 ;;\n  *\"rm -rf\"*Xcode*) [ -z \"$XCODE_HOLD\" ] || \"$DX_PROCESS_PROBE\" --hold --gate=\"$XCODE_HOLD\" ;;\nesac\nexec \"$@\"\n",
        );
        dx_testing::shell_script(
            &work.join("bin/taskpolicy"),
            &format!(
                "echo \"$1\" >> {}/taskpolicy_calls\nshift\nexec \"$@\"\n",
                work.display()
            ),
        );
        dx_testing::shell_script(
            &work.join("bin/lsregister"),
            &format!(
                "case \"$1\" in\n  -u) echo \"$*\" >> {}/lsregister_calls; [ -z \"$LS_FAIL_UNREGISTER\" ] ;;\nesac\n",
                work.display()
            ),
        );
        dx_testing::shell_script(
            &work.join("bin/osascript"),
            &format!(
                "w={0}\ncase \"$*\" in\n  *com.apple.dt.Xcode*) ;;\n  *) exit 0 ;;\nesac\necho x >> \"$w/listing_calls\"\n[ ! -e \"$w/ls_empty\" ] || exit 0\n[ -e \"$w/ls_clean\" ] || [ \"$(wc -l < \"$w/listing_calls\")\" -gt \"$STALE_LISTINGS\" ] || echo '{2}'\necho '{1}'\n",
                work.display(),
                apps.join("Xcode_16.app").display(),
                apps.join("Xcode_15.app").display()
            ),
        );
        dx_testing::shell_script(
            &work.join("bin/stat"),
            "for path; do :; done\ncase \"$path\" in\n  *othervolume*) echo 2 ;;\n  *) echo 1 ;;\nesac\n",
        );
        fs::create_dir_all(work.join("temp")).expect("temp");
        let vars = vec![
            (
                "DX_LSREGISTER",
                work.join("bin/lsregister").display().to_string(),
            ),
            (
                "DX_PROCESS_PROBE",
                dx_testing::process_probe().display().to_string(),
            ),
            ("STALE_LISTINGS", "0".to_owned()),
            ("LS_FAIL_UNREGISTER", String::new()),
            ("XCODE_HOLD", String::new()),
            ("DX_XCODE_POLL_SECONDS", "3600".to_owned()),
            ("DX_APPLICATIONS", apps.display().to_string()),
            ("ANDROID_HOME", android.display().to_string()),
            ("ANDROID_GO", work.join("android_go").display().to_string()),
            ("FAIL_DELETE", failing_delete.to_owned()),
        ];
        Mac {
            android,
            apps,
            vars,
        }
    }

    fn mac_run(mac: &Mac, work: &Path, mode: &str) -> Output {
        let vars: Vec<(&str, &str)> = mac
            .vars
            .iter()
            .map(|&(key, ref value)| (key, value.as_str()))
            .collect();
        run("DX_FREE_MACOS_SH", &[mode], work, &vars)
    }

    fn cleanup_status(work: &Path) -> String {
        let pid = dx_testing::read(&work.join("temp/dx-free-disk/pid"));
        let pid = pid.trim().parse().expect("cleanup pid");
        let gone = dx_test_wait::pid_gone(pid, dx_test_wait::time_left());
        assert!(gone.is_ok(), "{gone:?}");
        dx_testing::read(&work.join("temp/dx-free-disk/status"))
            .trim()
            .to_owned()
    }

    #[test]
    fn the_wait_ends_after_the_xcode_deletes_but_not_the_android_one() {
        let scratch = dx_test_scratch::tempdir("free_macos");
        let work = scratch.path();
        let mac = mac(
            "no-such-app",
            work,
            &["Xcode_16.app", "Xcode_15.app", "Keep.app"],
        );
        symlink(mac.apps.join("Xcode_16.app"), mac.apps.join("Xcode.app")).expect("link");
        let started = mac_run(&mac, work, "start");
        dx_testing::assert_success(&started);
        let waited = mac_run(&mac, work, "wait-xcode");
        dx_testing::assert_success(&waited);
        assert!(mac.apps.join("Xcode_16.app").exists());
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert!(mac.apps.join("Keep.app").exists());
        assert!(mac.android.exists(), "the Android delete is still running");
        assert!(!work.join("temp/dx-free-disk/status").exists());
        let env = dx_testing::read(&work.join("github_env"));
        assert!(env.contains("ANDROID_HOME=\n"), "{env}");
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert_eq!(cleanup_status(work), "0");
        assert!(!mac.android.exists());
    }

    #[test]
    fn a_failed_delete_of_the_moved_xcode_fails_the_cleanup() {
        let scratch = dx_test_scratch::tempdir("free_macos_fail");
        let work = scratch.path();
        let mac = mac("Xcode_15.trash", work, &["Xcode_16.app", "Xcode_15.app"]);
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert_ne!(cleanup_status(work), "0");
    }

    #[test]
    fn an_xcode_that_cannot_be_entered_does_not_stop_the_others() {
        let scratch = dx_test_scratch::tempdir("free_macos_cd");
        let work = scratch.path();
        let mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        fs::write(mac.apps.join("Xcode_13.app"), "not a directory").expect("broken app");
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert_eq!(cleanup_status(work), "0");
    }

    fn set_var(mac: &mut Mac, key: &'static str, value: String) {
        mac.vars.retain(|&(name, _)| name != key);
        mac.vars.push((key, value));
    }

    fn trash_entries(mac: &Mac) -> Vec<String> {
        fs::read_dir(mac.apps.join(".dx-xcode-trash"))
            .map(|dir| {
                dir.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn an_xcode_on_the_same_volume_is_unregistered_and_moved_aside() {
        let scratch = dx_test_scratch::tempdir("free_macos_move");
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(
            &mut mac,
            "XCODE_HOLD",
            work.join("xcode_go").display().to_string(),
        );
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert!(mac.apps.join("Xcode_16.app").exists());
        assert_eq!(
            trash_entries(&mac),
            ["Xcode_15.trash"],
            "the delete is still held"
        );
        let unregistered = dx_testing::read(&work.join("lsregister_calls"));
        assert_eq!(
            unregistered.trim_end(),
            format!("-u {}", mac.apps.join("Xcode_15.app").display())
        );
        fs::write(work.join("xcode_go"), "").expect("release the delete");
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert_eq!(cleanup_status(work), "0");
        assert_eq!(trash_entries(&mac), Vec::<String>::new());
        assert_eq!(
            dx_testing::read(&work.join("taskpolicy_calls")).trim_end(),
            "-b"
        );
    }

    #[test]
    fn a_trash_on_another_volume_deletes_in_place_and_blocks_the_wait() {
        let scratch = dx_test_scratch::tempdir("free_macos_volume");
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(
            &mut mac,
            "DX_XCODE_TRASH",
            work.join("othervolume/trash").display().to_string(),
        );
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert!(!work.join("othervolume/trash/Xcode_15.trash").exists());
        assert!(!work.join("lsregister_calls").exists());
        assert!(!work.join("listing_calls").exists());
        assert!(!work.join("temp/dx-free-disk/xcode.moved").exists());
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn the_wait_ends_once_only_the_kept_xcode_is_listed() {
        let scratch = dx_test_scratch::tempdir("free_macos_listed");
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(
            &mut mac,
            "XCODE_HOLD",
            work.join("xcode_go").display().to_string(),
        );
        set_var(&mut mac, "STALE_LISTINGS", "3".to_owned());
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        let polls = dx_testing::read(&work.join("listing_calls"))
            .lines()
            .count();
        assert_eq!(polls, 4, "polled until the stale listing cleared");
        assert_eq!(
            trash_entries(&mac),
            ["Xcode_15.trash"],
            "the delete is still held"
        );
        fs::write(work.join("xcode_go"), "").expect("release the delete");
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert_eq!(cleanup_status(work), "0");
    }

    fn assert_wait_blocks_until(mac: &Mac, work: &Path, listings: usize, unblock: impl FnOnce()) {
        let vars: Vec<(&str, &str)> = mac
            .vars
            .iter()
            .map(|&(key, ref value)| (key, value.as_str()))
            .collect();
        let moved = dx_test_wait::path_appears(
            &work.join("temp/dx-free-disk/xcode.moved"),
            dx_test_wait::time_left(),
        );
        assert!(moved.is_ok(), "{moved:?}");
        let mut waiter = KillOnDrop::new(
            command("DX_FREE_MACOS_SH", &["wait-xcode"], work, &vars)
                .stdout(Stdio::null())
                .spawn()
                .expect("spawn wait-xcode"),
        );
        let (log, event) = if listings == 0 {
            (
                work.join("full_waits"),
                "the wait falling back to the full wait",
            )
        } else {
            (work.join("listing_calls"), "the wait listing Xcode again")
        };
        let polled = dx_test_wait::watch_until(&log, event, dx_test_wait::time_left(), || {
            fs::read_to_string(&log).is_ok_and(|text| text.lines().count() >= listings.max(1))
        });
        assert!(polled.is_ok(), "{polled:?}");
        assert!(
            waiter.try_wait().expect("poll the wait").is_none(),
            "the wait returned while the Xcode delete was still held"
        );
        unblock();
        assert!(waiter.wait().expect("finish the wait").success());
    }

    fn held_mac(work: &Path) -> Mac {
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(
            &mut mac,
            "XCODE_HOLD",
            work.join("xcode_go").display().to_string(),
        );
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        mac
    }

    #[test]
    fn a_listing_that_still_has_a_moved_xcode_keeps_the_wait_going() {
        let scratch = dx_test_scratch::tempdir("free_macos_stale");
        let work = scratch.path();
        let mut mac = held_mac(work);
        set_var(&mut mac, "STALE_LISTINGS", "100000".to_owned());
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        assert_wait_blocks_until(&mac, work, 2, || {
            fs::write(work.join("ls_clean"), "").expect("clear the listing");
        });
        assert_eq!(trash_entries(&mac), ["Xcode_15.trash"]);
        fs::write(work.join("xcode_go"), "").expect("release the delete");
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn an_empty_listing_does_not_end_the_wait() {
        let scratch = dx_test_scratch::tempdir("free_macos_empty");
        let work = scratch.path();
        let mac = held_mac(work);
        fs::write(work.join("ls_empty"), "").expect("empty listing");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        assert_wait_blocks_until(&mac, work, 2, || {
            fs::write(work.join("xcode_go"), "").expect("release the delete");
        });
        assert_eq!(trash_entries(&mac), Vec::<String>::new());
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn a_poll_that_times_out_falls_back_to_the_full_wait() {
        let scratch = dx_test_scratch::tempdir("free_macos_timeout");
        let work = scratch.path();
        let mut mac = held_mac(work);
        set_var(&mut mac, "STALE_LISTINGS", "100000".to_owned());
        set_var(&mut mac, "DX_XCODE_POLL_SECONDS", "0".to_owned());
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        assert_wait_blocks_until(&mac, work, 0, || {
            fs::write(work.join("xcode_go"), "").expect("release the delete");
        });
        assert_eq!(trash_entries(&mac), Vec::<String>::new());
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn an_xcode_that_cannot_be_unregistered_is_deleted_in_place() {
        let scratch = dx_test_scratch::tempdir("free_macos_unreg");
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        let link = mac.apps.join("Xcode.app");
        symlink(mac.apps.join("Xcode_15.app"), &link).expect("link");
        set_var(&mut mac, "LS_FAIL_UNREGISTER", "1".to_owned());
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert_eq!(trash_entries(&mac), Vec::<String>::new());
        assert!(!work.join("listing_calls").exists());
        assert_eq!(cleanup_status(work), "0");
        assert!(!link.is_symlink(), "the link to the deleted Xcode stays");
    }

    #[test]
    fn waiting_without_a_cleanup_returns_at_once() {
        let scratch = dx_test_scratch::tempdir("free_macos_idle");
        let done = run("DX_FREE_MACOS_SH", &["wait-xcode"], scratch.path(), &[]);
        dx_testing::assert_success(&done);
    }

    fn cleanup_state(work: &Path, pid: u32, status: Option<&str>) {
        let state = work.join("temp/dx-free-disk");
        fs::create_dir_all(&state).expect("state");
        dx_testing::shell_script(&work.join("bin/df"), "");
        fs::write(state.join("pid"), pid.to_string()).expect("pid");
        fs::write(state.join("log"), "removed the preinstalled tools\n").expect("log");
        if let Some(status) = status {
            fs::write(state.join("status"), status).expect("status");
        }
    }

    const GONE_PID: u32 = 4_194_305;

    fn finished_cleanup(work: &Path, status: &str) {
        cleanup_state(work, GONE_PID, Some(status));
    }

    fn report(work: &Path, level: &str) -> (Output, Vec<String>) {
        let done = run("DX_FREE_DISK_REPORT_SH", &[level], work, &[]);
        let lines = dx_testing::exit_codes::stdout(&done)
            .lines()
            .map(str::to_owned)
            .collect();
        (done, lines)
    }

    #[test]
    fn a_runtime_is_declared_only_when_its_simulator_exists() {
        let scratch = dx_test_scratch::tempdir("ios_simulator");
        let work = scratch.path();
        dx_testing::shell_script(
            &work.join("bin/xcrun"),
            "echo \"$*\" >> calls\ncase \"$2\" in\n  create) echo UDID-1; exit \"$CREATE\" ;;\nesac\n",
        );
        let create = |runtime: &str, code: &str| {
            run(
                "DX_CREATE_SIMULATOR_SH",
                &[runtime],
                work,
                &[("CREATE", code)],
            )
        };
        assert_eq!(create("17.5", "5").status.code(), Some(5));
        assert!(!work.join("user.bazelrc").exists());
        fs::remove_file(work.join("calls")).expect("forget the failed creation");
        dx_testing::assert_success(&create("17.5", "0"));
        dx_testing::assert_success(&create("", "0"));
        assert_eq!(
            dx_testing::read(&work.join("calls")),
            "simctl create dx-template iPhone 16 iOS 17.5 iPhone 16 com.apple.CoreSimulator.SimRuntime.iOS-17-5\nsimctl create dx-template iPhone 16 iOS 18.5 iPhone 16 com.apple.CoreSimulator.SimRuntime.iOS-18-5\n"
        );
        assert_eq!(
            dx_testing::read(&work.join("user.bazelrc")),
            "common --@rules_dx//apple:simulator_runtime=17.5\ncommon --@rules_dx//apple:simulator_runtime=18.5\n"
        );
    }

    #[test]
    fn only_an_intel_runner_boots_the_simulator_it_creates() {
        let boot = "simctl bootstatus dx-template iPhone 16 iOS 18.5 -b";
        for (arch, booted) in [("X64", true), ("ARM64", false)] {
            let scratch = dx_test_scratch::tempdir("ios_simulator_boot");
            let work = scratch.path();
            dx_testing::shell_script(&work.join("bin/xcrun"), "echo \"$*\" >> calls\n");
            dx_testing::assert_success(&run("DX_CREATE_SIMULATOR_SH", &["", arch], work, &[]));
            let calls = dx_testing::read(&work.join("calls"));
            assert_eq!(
                calls.lines().any(|call| call == boot),
                booted,
                "{arch}: {calls}"
            );
        }
    }

    #[test]
    fn a_report_without_a_cleanup_prints_nothing() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_idle");
        let (done, lines) = report(scratch.path(), "error");
        dx_testing::assert_success(&done);
        assert_eq!(lines, Vec::<String>::new());
    }

    #[test]
    fn a_failed_cleanup_fails_the_error_report() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_error");
        finished_cleanup(scratch.path(), "1\n");
        let (done, lines) = report(scratch.path(), "error");
        assert_eq!(done.status.code(), Some(1), "{lines:?}");
        assert_eq!(
            lines,
            [
                "disk at the end of the main step",
                "removed the preinstalled tools",
                "::error::the background disk cleanup ended with 1",
            ]
        );
    }

    #[test]
    fn a_failed_cleanup_only_warns_in_the_warning_report() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_warning");
        finished_cleanup(scratch.path(), "1\n");
        let (done, lines) = report(scratch.path(), "warning");
        dx_testing::assert_success(&done);
        assert_eq!(
            lines.last().map(String::as_str),
            Some("::warning::the background disk cleanup ended with 1")
        );
    }

    #[test]
    fn a_finished_cleanup_passes_both_reports() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_clean");
        finished_cleanup(scratch.path(), "0\n");
        for level in ["error", "warning"] {
            let (done, lines) = report(scratch.path(), level);
            dx_testing::assert_success(&done);
            assert_eq!(
                lines,
                [
                    "disk at the end of the main step",
                    "removed the preinstalled tools",
                ]
            );
        }
    }

    #[test]
    fn the_warning_report_does_not_wait_for_a_running_cleanup() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_running");
        let mut cleanup = KillOnDrop::new(
            Command::new(dx_testing::process_probe())
                .arg("--hold")
                .spawn()
                .expect("spawn the cleanup"),
        );
        cleanup_state(scratch.path(), cleanup.id(), None);
        let (done, lines) = report(scratch.path(), "warning");
        cleanup.stop().expect("stop the cleanup");
        dx_testing::assert_success(&done);
        assert_eq!(
            lines.last().map(String::as_str),
            Some("the background disk cleanup is still running")
        );
    }

    #[test]
    fn the_report_rejects_an_unknown_level() {
        let scratch = dx_test_scratch::tempdir("free_disk_report_level");
        finished_cleanup(scratch.path(), "1\n");
        let (done, lines) = report(scratch.path(), "notice");
        assert_eq!(done.status.code(), Some(2), "{lines:?}");
        assert_eq!(lines, Vec::<String>::new());
    }
}
