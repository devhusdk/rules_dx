#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! The setup-bazel scripts build dx without a second analysis and wait only for the Xcode deletes.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::thread;

    struct Mac {
        android: PathBuf,
        apps: PathBuf,
        vars: Vec<(&'static str, String)>,
    }

    fn executable(path: &Path, text: &str) {
        dx_testing::write(path, text);
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make it executable");
    }

    fn run(script: &str, args: &[&str], work: &Path, vars: &[(&str, &str)]) -> Output {
        Command::new("bash")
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
            .envs(vars.iter().copied())
            .output()
            .expect("run script")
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
        executable(&work.join("bazel_fake"), &fake);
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
        executable(
            &work.join("bin/xcode-select"),
            &format!(
                "#!/bin/sh\necho '{}'\n",
                apps.join("Xcode_16.app/Contents/Developer").display()
            ),
        );
        executable(&work.join("bin/df"), "#!/bin/sh\n");
        executable(
            &work.join("bin/sudo"),
            "#!/bin/sh\ncase \"$*\" in\n  *\"$ANDROID_HOME\"*) while [ ! -e \"$ANDROID_GO\" ]; do sleep 0.1; done ;;\n  *\"$FAIL_DELETE\"*) exit 1 ;;\n  *\"rm -rf\"*Xcode*) while [ -n \"$XCODE_HOLD\" ] && [ ! -e \"$XCODE_HOLD\" ]; do sleep 0.1; done; sleep 1 ;;\n  *Xcode*) sleep 1 ;;\nesac\nexec \"$@\"\n",
        );
        executable(
            &work.join("bin/lsregister"),
            &format!(
                "#!/bin/sh\necho \"$*\" >> {}/lsregister_calls\n",
                work.display()
            ),
        );
        executable(
            &work.join("bin/stat"),
            "#!/bin/sh\nfor path; do :; done\ncase \"$path\" in\n  *othervolume*) echo 2 ;;\n  *) echo 1 ;;\nesac\n",
        );
        executable(
            &work.join("bin/mdfind"),
            &format!(
                "#!/bin/sh\ncalls={0}/mdfind_calls\necho x >> \"$calls\"\necho '{1}'\n[ \"$(wc -l < \"$calls\")\" -gt \"$STALE_LISTINGS\" ] || echo '{2}'\n",
                work.display(),
                apps.join("Xcode_16.app").display(),
                apps.join("Xcode_15.app").display()
            ),
        );
        fs::create_dir_all(work.join("temp")).expect("temp");
        let vars = vec![
            (
                "DX_LSREGISTER",
                work.join("bin/lsregister").display().to_string(),
            ),
            ("STALE_LISTINGS", "0".to_owned()),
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
            .output()
            .expect("wait for the cleanup");
        assert!(waited.status.success());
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
    fn a_failed_xcode_delete_fails_the_cleanup() {
        let scratch = dx_test_scratch::scratch("free_macos_fail").unwrap();
        let work = scratch.path();
        let mac = mac("Xcode_15", work, &["Xcode_16.app", "Xcode_15.app"]);
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
        assert_ne!(cleanup_status(work), "0");
    }

    #[test]
    fn an_xcode_that_cannot_be_entered_does_not_stop_the_others() {
        let scratch = dx_test_scratch::scratch("free_macos_cd").unwrap();
        let work = scratch.path();
        let mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        fs::write(mac.apps.join("Xcode_13.app"), "not a directory").expect("broken app");
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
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
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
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
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
        assert!(!mac.apps.join("Xcode_15.app").exists());
        assert!(!work.join("othervolume/trash/Xcode_15.trash").exists());
        assert!(!work.join("lsregister_calls").exists());
        assert!(!work.join("mdfind_calls").exists());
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
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
        let polls = dx_testing::read(&work.join("mdfind_calls")).lines().count();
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

    #[test]
    fn a_listing_that_never_clears_falls_back_to_the_full_wait() {
        let scratch = dx_test_scratch::scratch("free_macos_stale").unwrap();
        let work = scratch.path();
        let mut mac = mac("no-such-app", work, &["Xcode_16.app", "Xcode_15.app"]);
        set_var(
            &mut mac,
            "XCODE_HOLD",
            work.join("xcode_go").display().to_string(),
        );
        let release = work.join("xcode_go");
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_secs(3));
            fs::write(release, "").expect("release the delete");
        });
        set_var(&mut mac, "STALE_LISTINGS", "1000".to_owned());
        set_var(&mut mac, "DX_XCODE_POLL_SECONDS", "1".to_owned());
        fs::write(work.join("android_go"), "").expect("release the Android delete");
        assert!(mac_run(&mac, work, "start").status.success());
        assert!(mac_run(&mac, work, "wait-xcode").status.success());
        assert_eq!(
            trash_entries(&mac),
            Vec::<String>::new(),
            "the wait covered the delete"
        );
        releaser.join().expect("releaser");
        assert_eq!(cleanup_status(work), "0");
    }

    #[test]
    fn waiting_without_a_cleanup_returns_at_once() {
        let scratch = dx_test_scratch::scratch("free_macos_idle").unwrap();
        let done = run("DX_FREE_MACOS_SH", &["wait-xcode"], scratch.path(), &[]);
        assert!(done.status.success());
    }
}
