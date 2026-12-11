#[cfg(test)]
mod tests {
    use core::time::Duration;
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
                format!("{}:/usr/bin:/bin", work.join("bin").display()),
            )
            .env("RUNNER_TEMP", work.join("temp"))
            .env("GITHUB_PATH", work.join("github_path"))
            .env("GITHUB_ENV", work.join("github_env"))
            .envs(vars.iter().copied());
        command
    }

    #[test]
    fn dx_is_built_and_located_without_analyzing_again() {
        let scratch = dx_test_scratch::scratch("build_dx").unwrap();
        let work = scratch.path();
        let out = work.join("out");
        fs::create_dir_all(out.join("cli/cli")).expect("out dir");
        fs::write(out.join("cli/cli/dx"), "dx binary").expect("dx");
        let fake = format!(
            "#!/bin/sh\necho \"$*\" >> '{log}'\ncase \"$1\" in\n  info) echo '{out}' ;;\nesac\n",
            log = work.join("calls").display(),
            out = out.display()
        );
        dx_testing::executable_script(&work.join("bazel_fake"), &fake);
        let done = run(
            "DX_BUILD_DX_SH",
            &[],
            work,
            &[
                ("BAZEL_BIN", work.join("bazel_fake").to_str().unwrap()),
                ("BAZEL_CONFIG", "--config=ci"),
                ("BB_ARGS", "--remote_cache=x"),
            ],
        );
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let calls = dx_testing::read(&work.join("calls"));
        let verbs: Vec<&str> = calls
            .lines()
            .filter_map(|line| line.split(' ').next())
            .collect();
        assert_eq!(verbs, ["build", "info"], "{calls}");
        let build_flags = calls.lines().next().unwrap().trim_start_matches("build ");
        let info_flags = calls
            .lines()
            .nth(1)
            .unwrap()
            .trim_start_matches("info ")
            .trim_end_matches(" bazel-bin");
        assert_eq!(build_flags, format!("{info_flags} //cli/cli:dx"));
        assert_eq!(dx_testing::read(&work.join("temp/dx-path/dx")), "dx binary");
        assert_eq!(
            dx_testing::read(&work.join("github_path")).trim_end(),
            work.join("temp/dx-path").to_str().unwrap()
        );
    }

    fn mac(failing_delete: &str, work: &Path, apps_to_make: &[&str]) -> Mac {
        let apps = work.join("Applications");
        for app in apps_to_make {
            fs::create_dir_all(apps.join(app).join("Contents/Developer")).expect("app");
        }
        let android = work.join("android");
        fs::create_dir_all(&android).expect("android");
        dx_testing::executable_script(
            &work.join("bin/xcode-select"),
            &format!(
                "#!/bin/sh\necho '{}'\n",
                apps.join("Xcode_16.app/Contents/Developer").display()
            ),
        );
        dx_testing::executable_script(&work.join("bin/df"), "#!/bin/sh\n");
        dx_testing::executable_script(
            &work.join("bin/sleep"),
            &format!(
                "#!/bin/sh\n[ \"$1\" != 1 ] || echo x >> {}/full_waits\nexec /bin/sleep \"$@\"\n",
                work.display()
            ),
        );
        dx_testing::executable_script(
            &work.join("bin/sudo"),
            "#!/bin/sh\ncase \"$*\" in\n  *\"$ANDROID_HOME\"*) while [ ! -e \"$ANDROID_GO\" ]; do sleep 0.1; done ;;\n  *\"rm -rf\"*\"$FAIL_DELETE\"*) exit 1 ;;\n  *\"rm -rf\"*Xcode*) while [ -n \"$XCODE_HOLD\" ] && [ ! -e \"$XCODE_HOLD\" ]; do sleep 0.1; done ;;\nesac\nexec \"$@\"\n",
        );
        dx_testing::executable_script(
            &work.join("bin/taskpolicy"),
            &format!(
                "#!/bin/sh\necho \"$1\" >> {}/taskpolicy_calls\nshift\nexec \"$@\"\n",
                work.display()
            ),
        );
        dx_testing::executable_script(
            &work.join("bin/lsregister"),
            &format!(
                "#!/bin/sh\nw={0}\ncase \"$1\" in\n  -u) echo \"$*\" >> \"$w/lsregister_calls\"; [ -z \"$LS_FAIL_UNREGISTER\" ] ;;\n  -dump)\n    echo x >> \"$w/dump_calls\"\n    [ ! -e \"$w/ls_empty\" ] || exit 0\n    printf 'path:   /Applications/Other.app (0x1)\\nidentifier:   com.example.other (0x1)\\n\\n'\n    printf 'path:   {1} (0x2)\\nidentifier:   com.apple.dt.Xcode (0x2)\\n\\n'\n    [ -e \"$w/ls_clean\" ] || [ \"$(wc -l < \"$w/dump_calls\")\" -gt \"$STALE_LISTINGS\" ] || printf 'path:   {2} (0x3)\\nidentifier:   com.apple.dt.Xcode (0x3)\\n'\n    ;;\nesac\n",
                work.display(),
                apps.join("Xcode_16.app").display(),
                apps.join("Xcode_15.app").display()
            ),
        );
        dx_testing::executable_script(
            &work.join("bin/stat"),
            "#!/bin/sh\nfor path; do :; done\ncase \"$path\" in\n  *othervolume*) echo 2 ;;\n  *) echo 1 ;;\nesac\n",
        );
        fs::create_dir_all(work.join("temp")).expect("temp");
        let vars = vec![
            (
                "DX_LSREGISTER",
                work.join("bin/lsregister").display().to_string(),
            ),
            ("STALE_LISTINGS", "0".to_owned()),
            ("LS_FAIL_UNREGISTER", String::new()),
            ("XCODE_HOLD", String::new()),
            ("DX_XCODE_POLL_SECONDS", "5".to_owned()),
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
        let waited = Command::new("tail")
            .args(["--pid", pid.trim(), "-f", "/dev/null"])
            .run_output()
            .expect("wait for the cleanup");
        dx_testing::assert_success(&waited);
        dx_testing::read(&work.join("temp/dx-free-disk/status"))
            .trim()
            .to_owned()
    }

    #[test]
    fn the_wait_ends_after_the_xcode_deletes_but_not_the_android_one() {
        let scratch = dx_test_scratch::scratch("free_macos").unwrap();
        let work = scratch.path();
        let mac = mac(
            "no-such-app",
            work,
            &["Xcode_16.app", "Xcode_15.app", "Keep.app"],
        );
        symlink(mac.apps.join("Xcode_16.app"), mac.apps.join("Xcode.app")).expect("link");
        let started = mac_run(&mac, work, "start");
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
        let waited = mac_run(&mac, work, "wait-xcode");
        assert!(
            waited.status.success(),
            "{}",
            String::from_utf8_lossy(&waited.stderr)
        );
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
        let scratch = dx_test_scratch::scratch("free_macos_fail").unwrap();
        let work = scratch.path();
        let mac = mac("Xcode_15.trash", work, &["Xcode_16.app", "Xcode_15.app"]);
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert_ne!(cleanup_status(work), "0");
    }

    #[test]
    fn an_xcode_that_cannot_be_entered_does_not_stop_the_others() {
        let scratch = dx_test_scratch::scratch("free_macos_cd").unwrap();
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
        let scratch = dx_test_scratch::scratch("free_macos_move").unwrap();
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
        let scratch = dx_test_scratch::scratch("free_macos_volume").unwrap();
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
        assert!(!work.join("dump_calls").exists());
        assert!(!work.join("temp/dx-free-disk/xcode.moved").exists());
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn the_wait_ends_once_only_the_kept_xcode_is_listed() {
        let scratch = dx_test_scratch::scratch("free_macos_listed").unwrap();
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
        let polls = dx_testing::read(&work.join("dump_calls")).lines().count();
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

    fn assert_wait_blocks_until(mac: &Mac, work: &Path, dumps: usize, unblock: impl FnOnce()) {
        let vars: Vec<(&str, &str)> = mac
            .vars
            .iter()
            .map(|&(key, ref value)| (key, value.as_str()))
            .collect();
        let moved = dx_test_wait::path_appears(
            &work.join("temp/dx-free-disk/xcode.moved"),
            Duration::from_secs(30),
        );
        assert!(moved.is_ok(), "{moved:?}");
        let mut waiter = command("DX_FREE_MACOS_SH", &["wait-xcode"], work, &vars)
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn wait-xcode");
        let (log, event) = if dumps == 0 {
            (
                work.join("full_waits"),
                "the wait falling back to the full wait",
            )
        } else {
            (work.join("dump_calls"), "the wait listing Xcode again")
        };
        let polled = dx_test_wait::watch_until(&log, event, Duration::from_secs(30), || {
            fs::read_to_string(&log).is_ok_and(|text| text.lines().count() >= dumps.max(1))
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
        let scratch = dx_test_scratch::scratch("free_macos_stale").unwrap();
        let work = scratch.path();
        let mut mac = held_mac(work);
        set_var(&mut mac, "STALE_LISTINGS", "100000".to_owned());
        set_var(&mut mac, "DX_XCODE_POLL_SECONDS", "60".to_owned());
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
        let scratch = dx_test_scratch::scratch("free_macos_empty").unwrap();
        let work = scratch.path();
        let mut mac = held_mac(work);
        set_var(&mut mac, "DX_XCODE_POLL_SECONDS", "60".to_owned());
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
        let scratch = dx_test_scratch::scratch("free_macos_timeout").unwrap();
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
        let scratch = dx_test_scratch::scratch("free_macos_unreg").unwrap();
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(&mut mac, "LS_FAIL_UNREGISTER", "1".to_owned());
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        dx_testing::assert_success(&mac_run(&mac, work, "start"));
        dx_testing::assert_success(&mac_run(&mac, work, "wait-xcode"));
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert_eq!(trash_entries(&mac), Vec::<String>::new());
        assert!(!work.join("dump_calls").exists());
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn waiting_without_a_cleanup_returns_at_once() {
        let scratch = dx_test_scratch::scratch("free_macos_idle").unwrap();
        let done = run("DX_FREE_MACOS_SH", &["wait-xcode"], scratch.path(), &[]);
        dx_testing::assert_success(&done);
    }
}
