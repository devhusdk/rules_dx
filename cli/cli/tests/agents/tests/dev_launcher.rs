//! The dev launcher crate.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
#[cfg(test)]
mod tests {

    #[cfg(unix)]
    mod sh {
        use super::*;
        use core::fmt::Write as _;
        use core::time::Duration;
        use dx_test_scratch::{TempDir, scratch};
        use dx_testing::shell_script;
        use std::collections::HashMap;
        use std::fs;
        use std::fs::File;
        use std::io::ErrorKind;
        use std::path::Path;
        use std::process;
        use std::process::Child;
        use std::process::Command;
        use std::process::Stdio;
        use std::time::SystemTime;

        const PAYLOAD: &str = "#!/bin/sh\necho ran \"$@\"\n";

        const LAUNCHER_FLAGS: [&str; 3] = ["--config=bb-ro", "--ui_event_filters=+info", "*"];

        struct SourceRepo {
            _guard: TempDir,
            base: PathBuf,
            root: PathBuf,
        }

        impl SourceRepo {
            fn assert_inputs_filtered(&self) {
                let inputs = self.inputs();
                assert!(
                    inputs.lines().any(|line| line == "//cli/cli:BUILD.bazel"),
                    "{inputs}"
                );
                assert!(
                    inputs.lines().all(|line| line.starts_with("//")),
                    "{inputs}"
                );
            }

            fn assert_state(&self, present: &[&str], absent: &[&str]) {
                let files = self.state_files();
                for name in present {
                    assert!(
                        files.iter().any(|item| item == name),
                        "{name} missing: {files:?}"
                    );
                }
                for name in absent {
                    assert!(
                        !files.iter().any(|item| item == name),
                        "{name} kept: {files:?}"
                    );
                }
            }

            fn break_build(&self) {
                self.break_build_at(&self.base.join("stub/bazel"));
            }

            fn break_build_at(&self, stub: &Path) {
                dx_testing::executable_script(
                    stub,
                    "#!/bin/sh\nfor a in \"$@\"; do\n  case \"$a\" in\n    build)\n      echo build >> \"$STUB_LOG\"\n      rm -f bazel-bin/cli/cli/dx\n      exit 1\n      ;;\n  esac\ndone\nexit 2\n",
                );
            }

            fn builds(&self) -> usize {
                fs::read_to_string(self.base.join("calls")).map_or(0, |text| {
                    text.lines().filter(|line| *line == "build").count()
                })
            }

            fn command(&self) -> Command {
                self.command_in(&self.root(), &["status"])
            }

            fn command_in(&self, cwd: &Path, args: &[&str]) -> Command {
                let base = &self.base;
                let applets = dx_testing::env_files("DX_COREUTILS");
                let mut cmd = Command::new(self.root.join("tools/dx"));
                cmd.args(args)
                    .current_dir(cwd)
                    .env_clear()
                    .env(
                        "PATH",
                        format!(
                            "{}:{}",
                            base.join("stub").display(),
                            applets[0].parent().expect("applet directory").display()
                        ),
                    )
                    .env("HOME", base.join("home"))
                    .env("STUB_LOG", base.join("calls"))
                    .env("STUB_PAYLOAD", base.join("payload"))
                    .env("STUB_QUERY_FAIL", base.join("query-fails"))
                    .env("STUB_CQUERY_FAIL", base.join("cquery-fails"))
                    .env("STUB_KEEP", base.join("keep-dx"))
                    .env("STUB_PROBE", dx_testing::process_probe());
                cmd
            }

            fn crash_build(&self, code: i32, times: usize) {
                let stub = self.base.join("stub/bazel");
                let real = self.base.join("stub/bazel.real");
                if !real.exists() {
                    fs::rename(&stub, &real).expect("keep the real stub");
                }
                let left = self.base.join("crash-build");
                fs::write(&left, times.to_string()).expect("crash counter");
                dx_testing::executable_script(
                    &stub,
                    &format!(
                        "#!/bin/sh\nfor a in \"$@\"; do\n  case \"$a\" in\n    build)\n      n=$(cat '{left}')\n      if [ \"$n\" -gt 0 ]; then\n        echo $((n - 1)) > '{left}'\n        echo build >> \"$STUB_LOG\"\n        exit {code}\n      fi\n      ;;\n  esac\ndone\nexec '{real}' \"$@\"\n",
                        left = left.display(),
                        real = real.display(),
                    ),
                );
            }

            fn fake(&self, name: &str, body: &str) {
                shell_script(&self.base.join("stub").join(name), &format!("{body}\n"));
            }

            fn inputs(&self) -> String {
                fs::read_to_string(state(&self.root()).join("inputs")).expect("inputs")
            }

            fn repin_gated(&self) {
                let stub = self.base.join("stub/bazel");
                dx_testing::executable_script(
                    &stub,
                    "#!/bin/sh\n[ -z \"${STUB_ARGS:-}\" ] || { printf '%s\\t' \"$@\"; echo; } >> \"$STUB_ARGS\"\nfor a in \"$@\"; do\n  case \"$a\" in\n    build)\n      echo build >> \"$STUB_LOG\"\n      if [ \"${CARGO_BAZEL_REPIN-}\" != 1 ]; then rm -f bazel-bin/cli/cli/dx; exit 1; fi\n      echo repin >> \"$STUB_LOG\"\n      mkdir -p bazel-bin/cli/cli\n      cp \"$STUB_PAYLOAD\" bazel-bin/cli/cli/dx.$$\n      chmod +x bazel-bin/cli/cli/dx.$$\n      mv bazel-bin/cli/cli/dx.$$ bazel-bin/cli/cli/dx\n      exit 0\n      ;;\n    cquery)\n      exit 0\n      ;;\n    query)\n      echo //cli/cli:BUILD.bazel\n      exit 0\n      ;;\n  esac\ndone\nexit 2\n",
                );
                fs::write(
                    self.base.join("payload"),
                    "#!/bin/sh\necho ran \"$@\" ${CARGO_BAZEL_REPIN-unset}\n",
                )
                .expect("payload");
            }

            fn repins(&self) -> usize {
                fs::read_to_string(self.base.join("calls")).map_or(0, |text| {
                    text.lines().filter(|line| *line == "repin").count()
                })
            }

            fn root(&self) -> PathBuf {
                self.root.clone()
            }

            fn run(&self) -> (Option<i32>, String, String) {
                let out = self.spawn().wait_with_output().expect("launcher runs");
                (
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                )
            }

            fn run_in(&self, cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
                let out = spawn(&mut self.command_in(cwd, args))
                    .wait_with_output()
                    .expect("launcher runs");
                (
                    out.status.code(),
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    String::from_utf8_lossy(&out.stderr).into_owned(),
                )
            }

            fn run_ok(&self) {
                let out = self.spawn().wait_with_output().expect("launcher runs");
                assert_eq!(
                    (
                        out.status.code(),
                        String::from_utf8_lossy(&out.stdout).into_owned()
                    ),
                    (Some(0i32), "ran status\n".to_owned()),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }

            fn spawn(&self) -> Child {
                spawn(&mut self.command())
            }

            fn state_files(&self) -> Vec<String> {
                let mut names: Vec<String> = fs::read_dir(state(&self.root()))
                    .expect("state dir")
                    .flatten()
                    .map(|item| item.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                names
            }

            fn touch_build_file(&self) {
                edit_later(&self.root().join("cli/cli/BUILD.bazel"));
            }

            fn touch_root_build_file(&self) {
                edit_later(&self.root().join("BUILD.bazel"));
            }
        }

        fn spawn(cmd: &mut Command) -> Child {
            cmd.stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("launcher starts")
        }

        fn touch_later(path: &Path) {
            if !path.exists() {
                fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
                fs::write(path, "\n").expect("create");
            }
            let file = File::options().write(true).open(path).expect("open");
            file.set_modified(SystemTime::now() + Duration::from_secs(3600))
                .expect("touch");
        }

        fn edit_later(path: &Path) {
            let mut text = fs::read_to_string(path).unwrap_or_default();
            text.push_str("# edited\n");
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, text).expect("edit");
            touch_later(path);
        }

        fn backdate(path: &Path, ago: Duration) {
            set_mtime(path, ago_from_now(ago));
        }

        fn ago_from_now(ago: Duration) -> SystemTime {
            SystemTime::now()
                .checked_sub(ago)
                .expect("clock past epoch")
        }

        fn set_mtime(path: &Path, when: SystemTime) {
            let file = File::options().write(true).open(path).expect("open");
            file.set_modified(when).expect("backdate");
        }

        fn backdate_tree(dir: &Path, ago: Duration) {
            set_tree_mtime(dir, ago_from_now(ago));
        }

        fn set_tree_mtime(dir: &Path, when: SystemTime) {
            for entry in fs::read_dir(dir).expect("read_dir") {
                let path = entry.expect("entry").path();
                let kind = fs::symlink_metadata(&path).expect("metadata").file_type();
                if kind.is_dir() {
                    set_tree_mtime(&path, when);
                } else if kind.is_file() {
                    set_mtime(&path, when);
                }
            }
        }

        fn checkout(root: &Path) {
            fs::create_dir_all(root.join("cli/cli")).expect("cli dir");
            fs::create_dir_all(root.join(".dx")).expect("dx dir");
            fs::create_dir_all(root.join("tools")).expect("tools dir");
            fs::copy(env_file("DX_MODULE"), root.join("MODULE.bazel")).expect("module");
            fs::write(root.join("cli/cli/BUILD.bazel"), "").expect("build file");
            fs::write(root.join("BUILD.bazel"), "").expect("root build file");
            fs::write(root.join(".dx/bazelrc"), "").expect("preset");
            let launcher = root.join("tools/dx");
            let text = fs::read_to_string(env_file("DX_LAUNCHER_SH")).expect("launcher");
            dx_testing::executable_script(&launcher, &text);
        }

        fn source_repo(name: &str) -> SourceRepo {
            source_repo_in(name, "repo")
        }

        fn source_repo_in(name: &str, dir: &str) -> SourceRepo {
            let guard = scratch(name).unwrap();
            let base = guard.path().to_path_buf();
            let root = base.join(dir);
            checkout(&root);
            fs::create_dir_all(base.join("stub")).expect("stub dir");
            fs::create_dir_all(base.join("home")).expect("home");
            fs::write(base.join("payload"), PAYLOAD).expect("payload");
            let stub = base.join("stub/bazel");
            dx_testing::executable_script(
                &stub,
                "#!/bin/sh\n[ -z \"${STUB_ARGS:-}\" ] || { printf '%s\\t' \"$@\"; echo; } >> \"$STUB_ARGS\"\nfor a in \"$@\"; do\n  case \"$a\" in\n    build)\n      echo build >> \"$STUB_LOG\"\n      [ -z \"${STUB_BUILD_EDIT:-}\" ] || { echo '# edited during the build' >> \"$STUB_BUILD_EDIT\"; touch -t 203001010000 \"$STUB_BUILD_EDIT\"; }\n      if [ -n \"${STUB_BUILD_HOLD:-}\" ]; then\n        : > \"$STUB_BUILD_HOLD.started\"\n        \"$STUB_PROBE\" --gate=\"$STUB_BUILD_HOLD\" --sleep-ms=30000 </dev/null >/dev/null 2>&1\n        [ -e \"$STUB_BUILD_HOLD\" ] || { echo 'stub bazel: hold timeout' >&2; exit 3; }\n      fi\n      if [ -n \"${STUB_BARRIER:-}\" ]; then\n        : > \"$STUB_BARRIER/$$\"\n        [ \"$(ls \"$STUB_BARRIER\" | wc -l)\" -lt \"$STUB_BARRIER_N\" ] || : > \"$STUB_BARRIER.open\"\n        \"$STUB_PROBE\" --gate=\"$STUB_BARRIER.open\" --sleep-ms=30000 </dev/null >/dev/null 2>&1\n        [ -e \"$STUB_BARRIER.open\" ] || { echo 'stub bazel: barrier timeout' >&2; exit 3; }\n      fi\n      mkdir -p bazel-bin/cli/cli\n      exe=\n      case \"$(uname -s)\" in MINGW*|MSYS*|CYGWIN*) exe=.exe;; esac\n      if [ -f \"$STUB_KEEP\" ] && [ -x \"bazel-bin/cli/cli/dx$exe\" ]; then exit 0; fi\n      src=\"$STUB_PAYLOAD\"\n      [ -f payload ] && src=payload\n      cp \"$src\" \"bazel-bin/cli/cli/dx.$$\"\n      chmod +x \"bazel-bin/cli/cli/dx.$$\"\n      mv \"bazel-bin/cli/cli/dx.$$\" \"bazel-bin/cli/cli/dx$exe\"\n      exit 0\n      ;;\n    cquery)\n      [ -z \"${STUB_NOTRACK:-}\" ] || case \"$*\" in *--track_incremental_state*) ;; *) echo 'ERROR: Queries based on analysis results are not allowed if incrementality state is not being kept' >&2; exit 2;; esac\n      [ ! -f \"$STUB_CQUERY_FAIL\" ] || { echo 'Server shut down explicitly' >&2; exit 37; }\n      case \"$*\" in *'deps(//cli/cli:dx)'*) echo '\"//cli/cli:dx\"';; esac\n      exit 0\n      ;;\n    query)\n      case \"$*\" in *--jobs=*) echo 'Unrecognized option: --jobs=4' >&2; exit 2;; esac\n      [ ! -f \"$STUB_QUERY_FAIL\" ] || { echo 'Server shut down explicitly' >&2; exit 37; }\n      for q in \"$@\"; do\n        case \"$q\" in --query_file=*) while IFS= read -r l; do [ \"$l\" != '\"//cli/cli:dx\"' ] || echo //:BUILD.bazel; done < \"${q#--query_file=}\";; esac\n      done\n      echo //cli/cli:BUILD.bazel\n      echo @rules_rust//rust:defs.bzl\n      exit 0\n      ;;\n  esac\ndone\nexit 2\n",
            );
            SourceRepo {
                _guard: guard,
                base,
                root,
            }
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn source_launcher_defaults_malloc_arena_max_on_linux() {
            let cases: [(&[(&str, &str)], &str); 3] = [
                (&[], "ran status 2\n"),
                (&[("MALLOC_ARENA_MAX", "8")], "ran status 8\n"),
                (
                    &[("GLIBC_TUNABLES", "glibc.malloc.arena_max=4")],
                    "ran status unset\n",
                ),
            ];
            for (env, want) in cases {
                let repo = source_repo("arena-max");
                fs::write(
                    repo.base.join("payload"),
                    "#!/bin/sh\necho ran \"$@\" ${MALLOC_ARENA_MAX-unset}\n",
                )
                .expect("payload");
                let mut cmd = repo.command();
                cmd.envs(env.iter().copied());
                let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
                assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{env:?}");
            }
        }

        #[test]
        fn source_launcher_reads_the_remote_cache_only_with_a_key_outside_ci() {
            for entry in REMOTE_CACHE_CASES {
                let (env, want) = (&entry.0, &entry.1);
                for before in [None, Some(REMOTE_CACHE_ON)] {
                    let repo = source_repo("remote-cache");
                    let rc = remote_cache_rc(&repo.root());
                    if let Some(text) = before {
                        fs::create_dir_all(rc.parent().expect("rc dir")).expect("mkdir");
                        fs::write(&rc, text).expect("earlier rc");
                    }
                    let mut cmd = repo.command();
                    cmd.envs(env.iter().copied());
                    let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
                    assert_eq!(
                        String::from_utf8_lossy(&out.stdout),
                        "ran status\n",
                        "{env:?}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert_eq!(
                        remote_cache_text(&repo.root()).as_deref(),
                        *want,
                        "{env:?} {before:?}"
                    );
                }
            }
        }

        #[test]
        fn source_launcher_runs_the_previous_dx_when_dx_does_not_build() {
            let repo = source_repo("dx-launcher-fallback-");
            repo.run_ok();
            assert!(state(&repo.root()).join("dx").exists());
            repo.break_build();
            repo.touch_build_file();
            let (code, out, err) = repo.run();
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(err.contains("dx: building //cli/cli:dx\n"), "{err}");
            assert!(
                err.contains("dx: //cli/cli:dx does not build; running the previous dx\n"),
                "{err}"
            );
            assert!(!err.contains("bazel run @rules_dx"), "{err}");
            assert!(!repo.root().join("bazel-bin/cli/cli/dx").exists());
            assert_eq!(repo.builds(), 2);
            repo.assert_state(&["built", "dx", "inputs"], &[]);
            let (retry_code, retry_out, retry_err) = repo.run();
            assert_eq!(
                (retry_code, retry_out.as_str()),
                (Some(0i32), "ran status\n"),
                "{retry_err}"
            );
            assert_eq!(repo.builds(), 3, "a failed build is tried again");
        }

        #[test]
        fn self_build_through_the_bazel_wrapper_does_not_loop() {
            let repo = source_repo("dx-launcher-wrapper-");
            let base = &repo.base;
            let wrapper = fs::read_to_string(env_file("DX_BAZEL_WRAPPER")).expect("wrapper");
            dx_testing::executable_script(&repo.root().join("tools/bazel"), &wrapper);
            let real = base.join("stub/bazel.real");
            fs::rename(base.join("stub/bazel"), &real).expect("keep the real stub");
            repo.fake(
                "bazel",
                &format!("BAZEL_REAL='{}' exec ./tools/bazel \"$@\"", real.display()),
            );
            fs::write(
                base.join("payload"),
                format!("{PAYLOAD}[ \"$1\" != worktree ] || echo \"hook $5\" >> \"$STUB_LOG\"\n"),
            )
            .expect("payload");
            repo.run_ok();
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            let calls = fs::read_to_string(base.join("calls")).expect("calls");
            assert!(
                !calls.lines().any(|line| line == "hook build"),
                "the self-build ran the worktree hook it is started from: {calls}"
            );
            for verb in ["cquery", "query"] {
                assert!(
                    calls.lines().any(|item| item == format!("hook {verb}")),
                    "{verb} bypassed the hook: {calls}"
                );
            }
        }

        #[test]
        fn a_dx_built_before_the_bazel_hook_does_not_block_the_self_build() {
            let repo = source_repo("dx-launcher-wrapper-stale-");
            let base = &repo.base;
            let wrapper = fs::read_to_string(env_file("DX_BAZEL_WRAPPER")).expect("wrapper");
            dx_testing::executable_script(&repo.root().join("tools/bazel"), &wrapper);
            let real = base.join("stub/bazel.real");
            fs::rename(base.join("stub/bazel"), &real).expect("keep the real stub");
            repo.fake(
                "bazel",
                &format!("BAZEL_REAL='{}' exec ./tools/bazel \"$@\"", real.display()),
            );
            repo.run_ok();
            let old = "case \"$1 $2\" in\n'worktree hook') echo 'dx: worktree: want one of: create, remove, stop, guard' >&2; exit 2 ;;\nesac\necho old \"$@\"\n";
            shell_script(&state(&repo.root()).join("dx"), old);
            shell_script(&repo.root().join("bazel-bin/cli/cli/dx"), old);
            repo.touch_build_file();
            let (code, out, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(
            err.contains("tools/bazel: tools/dx worktree hook bazel failed (exit 2); running Bazel without it"),
            "{err}"
        );
            assert_eq!(repo.builds(), 2, "{err}");
        }

        #[test]
        fn source_launcher_rebuilds_after_the_root_build_file_changes() {
            let repo = source_repo("dx-launcher-root-build-");
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            assert!(
                repo.inputs().contains("//:BUILD.bazel"),
                "{}",
                repo.inputs()
            );
            repo.touch_root_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
        }

        #[test]
        fn source_launcher_does_not_retry_a_build_that_exits_with_a_server_crash() {
            for code in [33i32, 37i32] {
                let repo = source_repo("dx-launcher-crash-once-");
                repo.crash_build(code, 1);
                let (exit, out, err) = repo.run();
                assert_eq!((exit, out.as_str()), (Some(1i32), ""), "{err}");
                assert!(
                    err.contains("dx: bazel build //cli/cli:dx failed\n"),
                    "{err}"
                );
                assert_eq!(repo.builds(), 1, "{err}");
            }
        }

        #[test]
        fn source_launcher_tags_its_state_as_a_cache() {
            let repo = source_repo("dx-launcher-tag-");
            repo.run_ok();
            let tag = fs::read_to_string(state(&repo.root()).join("CACHEDIR.TAG")).expect("tag");
            assert!(
                tag.starts_with("Signature: 8a477f597d28d172789f06886806bc55\n"),
                "{tag}"
            );
        }

        #[test]
        fn update_apply_dx_crates_repins_when_dx_does_not_build() {
            for args in [
                &["update", "--apply", "dx_crates"][..],
                &["update", "--apply"][..],
            ] {
                let repo = source_repo("dx-launcher-repin-");
                repo.repin_gated();
                let (code, out, err) = repo.run_in(&repo.root(), args);
                assert_eq!(code, Some(0i32), "{err}");
                assert!(out.ends_with(" unset\n"), "{out}");
                assert_eq!((repo.builds(), repo.repins()), (2, 1));
                repo.assert_state(&["built", "dx", "inputs"], &[]);
            }
        }

        #[test]
        fn checks_and_other_launches_never_repin() {
            for args in [
                &["update", "dx_crates"][..],
                &["update", "--apply", "--frozen", "dx_crates"][..],
                &["update", "--apply", "--offline", "dx_crates"][..],
                &["update", "--apply", "cargo"][..],
                &["update", "--apply", "dx_crates:anyhow"][..],
                &["update", "--apply", "npm"][..],
                &["status"][..],
            ] {
                let repo = source_repo("dx-launcher-norepin-");
                repo.repin_gated();
                let (code, _, err) = repo.run_in(&repo.root(), args);
                assert_eq!(code, Some(1i32), "{args:?} {err}");
                assert_eq!((repo.builds(), repo.repins()), (1, 0), "{args:?}");
                assert!(
                    err.contains("run tools/dx update --apply dx_crates to repin"),
                    "{err}"
                );
            }
        }

        #[test]
        fn a_healthy_build_does_not_repin() {
            let repo = source_repo("dx-launcher-healthy-");
            let (code, _, err) = repo.run_in(&repo.root(), &["update", "--apply", "dx_crates"]);
            assert_eq!(code, Some(0i32), "{err}");
            assert_eq!((repo.builds(), repo.repins()), (1, 0));
        }

        #[test]
        fn a_failed_repin_without_a_previous_dx_reports_the_failed_build() {
            let repo = source_repo("dx-launcher-repin-fails-");
            repo.break_build();
            let (code, _, err) = repo.run_in(&repo.root(), &["update", "--apply", "dx_crates"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(err.contains("dx: bazel build //cli/cli:dx failed"), "{err}");
            assert_eq!(repo.builds(), 2);
            repo.assert_state(&[], &["dx", "built", "inputs"]);
        }

        #[test]
        fn source_launcher_seeds_the_previous_dx_when_dx_is_up_to_date() {
            let repo = source_repo("dx-launcher-seed-");
            repo.run_ok();
            fs::remove_file(state(&repo.root()).join("dx")).expect("remove the copy");
            repo.run_ok();
            assert_eq!(repo.builds(), 1, "seeding the copy does not rebuild");
            repo.assert_state(&["built", "dx", "inputs"], &[]);
            repo.break_build();
            repo.touch_build_file();
            let (code, out, err) = repo.run();
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(
                err.contains("dx: //cli/cli:dx does not build; running the previous dx\n"),
                "{err}"
            );
            assert_eq!(repo.builds(), 2);
        }

        #[test]
        fn a_worktree_hook_run_does_not_seed_the_previous_dx() {
            let repo = source_repo("dx-launcher-hook-seed-");
            repo.run_ok();
            fs::remove_file(state(&repo.root()).join("dx")).expect("remove the copy");
            let (code, out, err) = repo.run_in(&repo.root(), &["worktree", "hook", "guard"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "ran worktree hook guard\n"),
                "{err}"
            );
            repo.assert_state(&["built", "inputs"], &["dx"]);
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn the_git_hook_never_runs_a_built_dx() {
            let repo = source_repo("dx-launcher-git-hook-");
            repo.run_ok();
            let (code, out, err) =
                repo.run_in(&repo.root(), &["worktree", "hook", "git", "committed"]);
            assert_eq!((code, out.as_str()), (Some(0i32), ""), "{err}");
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn the_copy_follows_a_dx_rebuilt_outside_the_launcher() {
            let repo = source_repo("dx-launcher-follow-");
            repo.run_ok();
            let bin = repo.root().join("bazel-bin/cli/cli/dx");
            fs::remove_file(&bin).expect("remove bin");
            dx_testing::executable_script(
                &bin,
                "#!/bin/sh\necho outside \"$@\"\n# longer payload\n",
            );
            let (code, out, err) = repo.run();
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "outside status\n"),
                "{err}"
            );
            assert_eq!(repo.builds(), 1);
            repo.assert_state(&["built", "dx", "inputs"], &[]);
        }

        #[test]
        fn the_copy_keeps_the_bazel_bin_mtime() {
            let repo = source_repo("dx-launcher-mtime-");
            repo.run_ok();
            let mtime = |path: PathBuf| {
                fs::metadata(path)
                    .and_then(|item| item.modified())
                    .expect("mtime")
            };
            assert_eq!(
                mtime(repo.root().join("bazel-bin/cli/cli/dx")),
                mtime(state(&repo.root()).join("dx"))
            );
        }

        #[test]
        fn worktree_add_and_release_run_the_built_dx_without_bazel() {
            let repo = source_repo("dx-launcher-fast-");
            repo.run_ok();
            repo.touch_build_file();
            let files = repo.state_files();
            for sub in [&["add", "x"][..], &["release", "x"], &["hook", "guard"]] {
                let mut args = vec!["worktree"];
                args.extend_from_slice(sub);
                let (code, out, err) = repo.run_in(&repo.root(), &args);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0i32), format!("ran {}\n", args.join(" ")).as_str()),
                    "{err}"
                );
                assert!(!err.contains("dx: building"), "{err}");
            }
            assert_eq!(repo.builds(), 1);
            assert_eq!(repo.state_files(), files);
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "a plain run still rebuilds");
        }

        #[test]
        fn help_and_version_never_build_dx() {
            for args in [
                &["--help"][..],
                &["-h"],
                &["check", "--help"],
                &["worktree", "--help"],
                &["version"],
            ] {
                let repo = source_repo("dx-launcher-text-only-");
                let (code, out, err) = repo.run_in(&repo.root(), args);
                assert_eq!(code, Some(0i32), "{args:?}: {err}");
                assert!(out.contains("tools/dx"), "{args:?}: {out}");
                assert!(!err.contains("dx: building"), "{args:?}: {err}");
                assert_eq!(repo.builds(), 0, "{args:?}");
                assert!(!state(&repo.root()).exists(), "{args:?}");
            }
        }

        #[test]
        fn help_and_version_run_the_last_built_dx_even_when_it_is_stale() {
            let repo = source_repo("dx-launcher-text-only-built-");
            repo.run_ok();
            repo.touch_build_file();
            for args in [&["--help"][..], &["check", "--help"], &["version"]] {
                let (code, out, err) = repo.run_in(&repo.root(), args);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0i32), format!("ran {}\n", args.join(" ")).as_str()),
                    "{err}"
                );
            }
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn touching_inputs_without_changing_them_does_not_rebuild_dx() {
            let repo = source_repo("dx-launcher-touch-");
            let root = repo.root();
            fs::write(root.join("MODULE.bazel.lock"), "{}\n").expect("lock");
            repo.run_ok();
            for name in [
                "MODULE.bazel.lock",
                "MODULE.bazel",
                ".dx/bazelrc",
                "cli/cli/BUILD.bazel",
            ] {
                touch_later(&root.join(name));
                repo.run_ok();
                assert_eq!(repo.builds(), 1, "{name}");
            }
        }

        #[test]
        fn a_real_input_change_rebuilds_dx_once() {
            let repo = source_repo("dx-launcher-real-edit-");
            repo.run_ok();
            for (i, name) in ["MODULE.bazel.lock", "cli/cli/BUILD.bazel"]
                .into_iter()
                .enumerate()
            {
                edit_later(&repo.root().join(name));
                repo.run_ok();
                repo.run_ok();
                assert_eq!(repo.builds(), 2 + i, "{name}");
            }
        }

        #[test]
        fn an_input_edited_during_the_build_rebuilds_dx_on_the_next_run() {
            for (name, seeded) in [
                ("dx-launcher-midbuild-seeded-", true),
                ("dx-launcher-midbuild-first-", false),
            ] {
                let repo = source_repo(name);
                let edited = repo.root().join("cli/cli/BUILD.bazel");
                if seeded {
                    repo.run_ok();
                    edit_later(&edited);
                }
                let before = repo.builds();
                let out = repo
                    .command()
                    .env("STUB_BUILD_EDIT", &edited)
                    .output()
                    .expect("launcher runs");
                assert_eq!(out.status.code(), Some(0), "{name}");
                assert_eq!(repo.builds(), before + 1, "{name}");
                repo.run_ok();
                assert_eq!(repo.builds(), before + 2, "{name}");
                repo.run_ok();
                assert_eq!(repo.builds(), before + 2, "{name}");
            }
        }

        #[test]
        fn worktree_help_runs_the_built_dx_without_bazel() {
            let repo = source_repo("dx-launcher-fast-help-");
            repo.run_ok();
            repo.touch_build_file();
            let (code, out, err) = repo.run_in(&repo.root(), &["worktree", "--help"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "ran worktree --help\n"),
                "{err}"
            );
            assert!(!err.contains("dx: building"), "{err}");
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn a_main_checkout_builds_dx_whatever_its_git_holds() {
            for (entry, text) in MAIN_CHECKOUT_LAYOUTS {
                let repo = source_repo("dx-launcher-main-");
                lay_out_git(&repo.root(), entry, text);
                repo.run_ok();
                shell_script(
                    &state(&repo.root()).join("dx"),
                    "case \"$*\" in\n'worktree hook bazel '*) echo 'dx: refused: no' >&2; exit 77 ;;\nesac\necho ran \"$@\"\n",
                );
                repo.touch_build_file();
                let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
                let case = format!("{entry} {text:?}: {err}");
                assert_eq!(code, Some(0i32), "{case}");
                assert_eq!(repo.builds(), 2, "{case}");
            }
        }

        #[test]
        fn worktree_add_and_release_rebuild_a_dx_older_than_the_worktree_sources() {
            let repo = source_repo("dx-launcher-fast-worktree-src-");
            repo.run_ok();
            let inputs = state(&repo.root()).join("inputs");
            for (i, (sub, src)) in [
                ("add", "cli/worktree/src/ops.rs"),
                ("release", "cli/process/src/lib.rs"),
            ]
            .into_iter()
            .enumerate()
            {
                let mut text = fs::read_to_string(&inputs).expect("inputs");
                writeln!(text, "//{}", src.replacen("/src/", ":src/", 1)).expect("inputs");
                fs::write(&inputs, text).expect("inputs");
                touch_later(&repo.root().join(src));
                let (code, out, err) = repo.run_in(&repo.root(), &["worktree", sub, "x"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0i32), format!("ran worktree {sub} x\n").as_str()),
                    "{err}"
                );
                assert!(err.contains("worktree sources are newer"), "{err}");
                assert_eq!(repo.builds(), 2 + i, "{sub}");
            }
        }

        #[test]
        fn worktree_add_prefers_the_copy_then_the_bazel_bin_dx() {
            let repo = source_repo("dx-launcher-fast-copy-");
            repo.run_ok();
            let root = repo.root();
            let bin = root.join("bazel-bin/cli/cli/dx");
            fs::write(&bin, "#!/bin/sh\necho bin \"$@\"\n").expect("bin payload");
            let (_, out, err) = repo.run_in(&root, &["worktree", "add", "x"]);
            assert_eq!(out, "ran worktree add x\n", "{err}");
            fs::remove_file(state(&root).join("dx")).expect("remove the copy");
            let (_, again, again_err) = repo.run_in(&root, &["worktree", "add", "x"]);
            assert_eq!(again, "bin worktree add x\n", "{again_err}");
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn worktree_add_without_a_dx_builds_once() {
            let repo = source_repo("dx-launcher-fast-first-");
            let (code, out, err) = repo.run_in(&repo.root(), &["worktree", "add", "x"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "ran worktree add x\n"),
                "{err}"
            );
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn worktree_add_does_not_wait_for_a_running_build() {
            let repo = source_repo("dx-launcher-fast-hold-");
            repo.run_ok();
            repo.touch_build_file();
            let hold = repo.base.join("hold");
            let child = spawn(repo.command().env("STUB_BUILD_HOLD", &hold));
            let started = dx_test_wait::path_appears(
                &repo.base.join("hold.started"),
                Duration::from_secs(30),
            );
            assert!(started.is_ok(), "stub build never started: {started:?}");
            let (code, out, err) = repo.run_in(&repo.root(), &["worktree", "add", "x"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "ran worktree add x\n"),
                "{err}"
            );
            assert!(!hold.exists(), "the build is still held");
            assert_eq!(repo.builds(), 2, "only the held build ran");
            fs::write(&hold, "").expect("release the build");
            child.wait_with_output().expect("launcher exits");
        }

        #[test]
        fn other_worktree_commands_still_rebuild_when_stale() {
            let repo = source_repo("dx-launcher-fast-other-");
            repo.run_ok();
            for (i, args) in [vec!["worktree", "list"], vec!["status", "worktree", "add"]]
                .iter()
                .enumerate()
            {
                repo.touch_build_file();
                let (code, _, err) = repo.run_in(&repo.root(), args);
                assert_eq!(code, Some(0i32), "{err}");
                assert_eq!(repo.builds(), 2 + i, "{args:?}");
            }
        }

        #[test]
        fn worktree_add_from_a_slot_runs_the_slot_dx_without_building() {
            let repo = source_repo("dx-launcher-fast-slot-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            fs::write(slot.join("payload"), "#!/bin/sh\necho slot \"$@\"\n").expect("slot payload");
            repo.run_in(&slot, &["status"]);
            assert_eq!(repo.builds(), 1);
            let (code, out, err) = repo.run_in(&slot, &["worktree", "add", "x"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(0i32), "slot worktree add x\n"),
                "{err}"
            );
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn source_launcher_without_a_previous_dx_reports_the_failed_build() {
            let repo = source_repo("dx-launcher-no-fallback-");
            repo.break_build();
            let (code, out, err) = repo.run();
            assert_eq!((code, out.as_str()), (Some(1i32), ""), "{err}");
            assert!(err.contains("dx: building //cli/cli:dx\n"), "{err}");
            assert!(
                err.contains("dx: bazel build //cli/cli:dx failed\n"),
                "{err}"
            );
            assert!(!err.contains("bazel run @rules_dx"), "{err}");
            assert!(!err.contains("previous dx"), "{err}");
            assert_eq!(repo.builds(), 1, "a compile error is not tried again");
            repo.assert_state(&[], &["dx", "built", "inputs"]);
        }

        #[test]
        fn the_launcher_sweeps_temp_files_of_dead_pids_and_keeps_live_ones() {
            let repo = source_repo("dx-launcher-dead-pid-");
            let dir = state(&repo.root());
            fs::create_dir_all(&dir).expect("state dir");
            let gone = Command::new("sh")
                .args(["-c", ":"])
                .spawn()
                .expect("child starts");
            let dead_pid = gone.id();
            gone.wait_with_output().expect("child exits");
            let dead =
                ["dx", "built", "inputs", "query", "deps"].map(|item| format!("{item}.{dead_pid}"));
            for name in &dead {
                fs::write(dir.join(name), "").expect("dead temp");
            }
            let live = format!("dx.{}", process::id());
            fs::write(dir.join(&live), "").expect("live temp");
            repo.run_ok();
            for name in &dead {
                assert!(!dir.join(name).exists(), "{name} belongs to a dead pid");
            }
            assert!(dir.join(&live).exists(), "{live} belongs to a live pid");
        }

        #[test]
        fn source_launcher_runs_from_a_path_with_a_backslash() {
            let repo = source_repo_in("dx-launcher-backslash-", "my\\bx");
            repo.run_ok();
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
        }

        #[test]
        fn the_source_launcher_uses_the_disk_cache_dx_picks() {
            let repo = source_repo("dx-launcher-disk-cache-");
            let home = repo.base.join("home");
            let args = repo.base.join("args");
            let xdg = repo.base.join("xdg cache");
            let host_sets = fs::read_to_string("/etc/bazel.bazelrc")
                .unwrap_or_default()
                .contains("disk_cache");
            let in_home = home.join(".cache/dx/disk-cache");
            let in_xdg = xdg.join("dx/disk-cache");
            let xdg_value = xdg.to_string_lossy().into_owned();
            for rc in RC_CASES
                .iter()
                .filter(|rc| !rc.files.iter().any(|entry| matches!(entry.0, Rc::System)))
            {
                let expected = match rc.expect {
                    Expect::Default => Some(in_home.as_path()),
                    Expect::Xdg => Some(in_xdg.as_path()),
                    Expect::Unset => None,
                };
                let policy = run_disk_cache_case(&repo, rc, &xdg_value, &args);
                if expected.is_none() || !host_sets {
                    assert_eq!(
                        policy.disk_cache,
                        expected.map(|path| path.to_string_lossy().into_owned()),
                        "{}",
                        rc.name
                    );
                }
                let logged = fs::read_to_string(&args).expect("bazel argv");
                assert_disk_cache_argv(&logged, rc, &policy, expected.is_some(), host_sets);
            }
        }

        fn run_disk_cache_case(
            repo: &SourceRepo,
            rc: &RcCase,
            xdg_value: &str,
            args: &Path,
        ) -> BazelRcPolicy {
            let root = repo.root();
            let home = repo.base.join("home");
            let mut paths = vec![home.join(".bazelrc"), root.join(".bazelrc")];
            paths.extend(rc_names().iter().map(|extra| root.join(extra)));
            for path in &paths {
                dx_atomic_fs::discard_file(path);
            }
            for &(slot, text) in rc.files {
                let path = match slot {
                    Rc::Workspace => root.join(".bazelrc"),
                    Rc::Home => home.join(".bazelrc"),
                    Rc::Extra(extra) => root.join(extra),
                    Rc::System => unreachable!("{}: /etc is not writable", rc.name),
                };
                fs::write(path, text).expect("rc file");
            }
            dx_atomic_fs::discard_dir(state(&root));
            dx_atomic_fs::discard_file(args);
            let vars: Vec<(String, String)> = rc
                .env
                .iter()
                .map(|entry| (entry.0.to_owned(), entry.1.replace("{xdg}", xdg_value)))
                .collect();
            let mut cmd = repo.command_in(&root, &["status"]);
            cmd.env("STUB_ARGS", args);
            for entry in &vars {
                cmd.env(&entry.0, &entry.1);
            }
            let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(0i32), "{}: {stderr}", rc.name);
            assert!(
                stderr.contains("dx: building //cli/cli:dx"),
                "{}: {stderr}",
                rc.name
            );
            let mut lookup: HashMap<String, String> = vars.into_iter().collect();
            lookup.insert("HOME".to_owned(), home.to_string_lossy().into_owned());
            BazelRcPolicy::from_env(&|key| lookup.get(key).cloned(), &root, &|path| {
                fs::read_to_string(path).ok()
            })
        }

        fn assert_disk_cache_argv(
            logged: &str,
            rc: &RcCase,
            policy: &BazelRcPolicy,
            cache_on: bool,
            host_sets: bool,
        ) {
            let name = rc.name;
            let startup: Vec<String> = policy
                .startup_opts()
                .iter()
                .map(ToString::to_string)
                .collect();
            let builds = calls_of(logged, "build");
            assert!(!builds.is_empty(), "{name}: {logged}");
            let build = &builds[0];
            let build_at = position(build, "build");
            for flag in policy_flags(policy) {
                assert!(
                    position(build, &flag) > build_at,
                    "{name}: {flag} not after build in {build:?}"
                );
            }
            let bounded = build
                .iter()
                .any(|arg| arg.starts_with("--experimental_disk_cache_gc_max_size="));
            if !host_sets {
                assert_eq!(bounded, cache_on && !rc.rc_gc, "{name}");
            }
            for verb in ["build", "cquery", "query"] {
                let calls = calls_of(logged, verb);
                assert!(!calls.is_empty(), "{name}: no {verb}: {logged}");
                for call in calls {
                    let verb_at = position(&call, verb);
                    for flag in &startup {
                        assert!(
                            position(&call, flag) < verb_at,
                            "{name}: startup option {flag} after {verb}: {call:?}"
                        );
                    }
                    if verb != "build" {
                        assert!(
                            !call.iter().any(|arg| arg.contains("disk_cache")),
                            "{name}: {logged}"
                        );
                    }
                }
            }
        }

        fn calls_of<'a>(logged: &'a str, verb: &str) -> Vec<Vec<&'a str>> {
            logged
                .lines()
                .map(|line| {
                    let mut args: Vec<&str> = line.split('\t').collect();
                    assert_eq!(args.pop(), Some(""), "unterminated argv: {line:?}");
                    assert!(
                        args.iter().all(|arg| !arg.is_empty()),
                        "empty argument: {line:?}"
                    );
                    args
                })
                .filter(|call: &Vec<&str>| call.contains(&verb))
                .collect()
        }

        fn position(call: &[&str], flag: &str) -> usize {
            call.iter()
                .position(|arg| *arg == flag)
                .unwrap_or_else(|| panic!("{flag} missing: {call:?}"))
        }

        fn assert_user_flags_between(call: &[&str], defaults: &[&str], forced: &[&str]) {
            let user: Vec<usize> = LAUNCHER_FLAGS
                .iter()
                .map(|item| position(call, item))
                .collect();
            let (first, last) = (user.iter().min().unwrap(), user.iter().max().unwrap());
            for flag in defaults {
                assert!(position(call, flag) < *first, "{flag}: {call:?}");
            }
            for flag in forced {
                assert!(*last < position(call, flag), "{flag}: {call:?}");
            }
        }

        fn build_defaults<'a>(call: &[&'a str]) -> Vec<&'a str> {
            let mut defaults = vec!["--curses=no", "--ui_event_filters=-info"];
            defaults.extend(call.iter().filter(|arg| arg.starts_with("--disk_cache=")));
            defaults
        }

        fn assert_launcher_flags(logged: &str) {
            let builds = calls_of(logged, "build");
            assert!(!builds.is_empty(), "{logged}");
            for call in &builds {
                assert_user_flags_between(call, &build_defaults(call), &["//cli/cli:dx"]);
            }
            let cqueries = calls_of(logged, "cquery");
            assert!(!cqueries.is_empty(), "{logged}");
            for call in &cqueries {
                assert_user_flags_between(
                    call,
                    &["--ui_event_filters=-info"],
                    &["--track_incremental_state", "--keep_state_after_build"],
                );
            }
            let queries = calls_of(logged, "query");
            assert!(!queries.is_empty(), "{logged}");
            for call in &queries {
                assert!(
                    !call.iter().any(|arg| LAUNCHER_FLAGS.contains(arg)),
                    "build-only flags reach the inputs query: {call:?}"
                );
            }
        }

        #[test]
        fn source_launcher_appends_dx_launcher_bazel_flags() {
            let repo = source_repo("dx-launcher-flags-");
            let args = repo.base.join("args");
            let mut cmd = repo.command();
            cmd.env("STUB_ARGS", &args)
                .env("DX_LAUNCHER_BAZEL_FLAGS", LAUNCHER_FLAGS.join(" "));
            let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
            assert_eq!(
                out.status.code(),
                Some(0i32),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_launcher_flags(&fs::read_to_string(&args).expect("bazel argv"));

            let repin = source_repo("dx-launcher-flags-repin-");
            repin.repin_gated();
            let repin_args = repin.base.join("args");
            let mut repin_cmd =
                repin.command_in(&repin.root(), &["update", "--apply", "dx_crates"]);
            repin_cmd
                .env("STUB_ARGS", &repin_args)
                .env("DX_LAUNCHER_BAZEL_FLAGS", LAUNCHER_FLAGS.join(" "));
            let repin_out = spawn(&mut repin_cmd)
                .wait_with_output()
                .expect("launcher runs");
            assert_eq!(
                repin_out.status.code(),
                Some(0i32),
                "{}",
                String::from_utf8_lossy(&repin_out.stderr)
            );
            assert!(repin.repins() > 0, "the repin build never ran");
            let logged = fs::read_to_string(&repin_args).expect("bazel argv");
            assert!(calls_of(&logged, "build").len() > 1, "{logged}");
            assert_launcher_flags(&logged);
        }

        #[test]
        fn repository_launcher_flags_reach_the_inputs_query() {
            let repo = source_repo("dx-launcher-flags-repository-");
            let args = repo.base.join("args");
            let mut cmd = repo.command();
            cmd.env("STUB_ARGS", &args).env(
                "DX_LAUNCHER_BAZEL_FLAGS",
                "--lockfile_mode=error --jobs=4 --repo_env=A=1 --config=bb-ro",
            );
            let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
            assert_eq!(
                out.status.code(),
                Some(0i32),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let logged = fs::read_to_string(&args).expect("bazel argv");
            let queries = calls_of(&logged, "query");
            assert!(!queries.is_empty(), "{logged}");
            for query in &queries {
                for flag in ["--lockfile_mode=error", "--repo_env=A=1"] {
                    assert!(query.contains(&flag), "{flag}: {logged}");
                }
                for flag in ["--jobs=4", "--config=bb-ro"] {
                    assert!(!query.contains(&flag), "{flag}: {logged}");
                }
            }
        }

        #[test]
        fn build_only_launcher_flags_never_reach_query_so_the_built_marker_is_written() {
            for flags in ["--jobs=4", "--config=bb-ro --jobs=4"] {
                let repo = source_repo("dx-launcher-flags-query-");
                let mut cmd = repo.command();
                cmd.env("DX_LAUNCHER_BAZEL_FLAGS", flags);
                let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
                assert_eq!(
                    out.status.code(),
                    Some(0i32),
                    "{flags}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                assert!(state(&repo.root()).join("built").exists(), "{flags}");
                let mut rerun = repo.command();
                rerun.env("DX_LAUNCHER_BAZEL_FLAGS", flags);
                spawn(&mut rerun).wait_with_output().expect("launcher runs");
                assert_eq!(repo.builds(), 1, "{flags}: the second run must not rebuild");
            }
        }

        #[test]
        fn source_launcher_rebuilds_only_when_an_input_is_newer() {
            let repo = source_repo("dx-launcher-source-");
            repo.run_ok();
            assert_eq!(repo.builds(), 1, "a missing dx is built");
            repo.assert_inputs_filtered();
            repo.run_ok();
            assert_eq!(repo.builds(), 1, "an unchanged tree runs dx without Bazel");
            touch_later(&repo.root().join("cli/cli/tests/new_test.rs"));
            repo.run_ok();
            assert_eq!(repo.builds(), 1, "files dx does not build from are ignored");
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "a newer input rebuilds dx");
        }

        #[test]
        fn a_launcher_run_from_another_checkout_runs_that_checkout_dx() {
            let repo = source_repo("dx-launcher-slot-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            fs::write(slot.join("payload"), "#!/bin/sh\necho slot \"$@\"\n").expect("slot payload");
            let (code, out, err) = repo.run_in(&slot.join("cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "slot status\n"), "{err}");
            assert!(state(&slot).join("built").exists());
            assert!(!state(&repo.root()).exists());
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "the repo builds its own dx");
            let (hook_code, hook_out, hook_err) =
                repo.run_in(&slot, &["worktree", "hook", "guard"]);
            assert_eq!(
                (hook_code, hook_out.as_str()),
                (Some(0i32), "ran worktree hook guard\n"),
                "{hook_err}"
            );
            assert_eq!(repo.builds(), 2, "a hook never builds the slot dx");
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "the repo runs its dx in place");
        }

        #[test]
        fn a_slot_release_runs_the_slot_dx_when_the_inputs_query_fails() {
            let repo = source_repo("dx-launcher-slot-release-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            fs::write(
                slot.join("payload"),
                "#!/bin/sh\necho slot \"$@\"\nexit 3\n",
            )
            .expect("slot payload");
            fs::write(repo.base.join("query-fails"), "").expect("flag");
            let (code, out, err) = repo.run_in(&slot, &["worktree", "release", "--force"]);
            assert_eq!(
                (code, out.as_str()),
                (Some(3i32), "slot worktree release --force\n"),
                "{err}"
            );
            assert!(err.contains("running the fresh dx anyway"), "{err}");
            assert!(!err.contains("bazel build //cli/cli:dx failed"), "{err}");
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
            assert!(!state(&repo.root()).exists());
            assert!(!state(&slot).join("built").exists(), "the slot stays stale");
        }

        fn execroot(base: &Path, name: &str, workspace: &Path, marker: Option<&str>) -> PathBuf {
            use std::os::unix::fs::symlink;
            let ob = base.join(name);
            let main = ob.join("execroot/_main");
            fs::create_dir_all(main.join("bazel-out/k8-fastbuild/bin/cli")).expect("bin");
            for entry in ["cli", "tools", "MODULE.bazel"] {
                symlink(workspace.join(entry), main.join(entry)).expect("link");
            }
            if let Some(text) = marker {
                fs::write(ob.join("execroot/DO_NOT_BUILD_HERE"), text).expect("marker");
            }
            dx_atomic_fs::discard_file(workspace.join("bazel-bin"));
            symlink(
                main.join("bazel-out/k8-fastbuild/bin"),
                workspace.join("bazel-bin"),
            )
            .expect("bazel-bin");
            main
        }

        fn assert_nothing_built_in(main: &Path) {
            assert!(!main.join(".dx").exists(), "no dx state in the execroot");
            assert!(!main.join("bazel-bin").exists(), "no build in the execroot");
        }

        #[test]
        fn a_launcher_run_from_bazel_bin_runs_its_checkout_dx() {
            let repo = source_repo("dx-launcher-execroot-");
            let marker = repo.root().display().to_string();
            let main = execroot(&repo.base, "ob", &repo.root(), Some(&marker));
            let (code, out, err) = repo.run_in(&repo.root().join("bazel-bin/cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert_eq!(repo.builds(), 1);
            assert_nothing_built_in(&main);
        }

        #[test]
        fn a_launcher_run_from_another_checkout_bazel_bin_runs_that_checkout_dx() {
            let repo = source_repo("dx-launcher-execroot-slot-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            fs::write(slot.join("payload"), "#!/bin/sh\necho slot \"$@\"\n").expect("payload");
            let marker = slot.display().to_string();
            let main = execroot(&repo.base, "ob", &slot, Some(&marker));
            let (code, out, err) = repo.run_in(&slot.join("bazel-bin/cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "slot status\n"), "{err}");
            assert!(state(&slot).join("built").exists());
            assert!(!state(&repo.root()).exists());
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
            assert_nothing_built_in(&main);
        }

        #[test]
        fn an_execroot_with_an_unusable_marker_is_never_entered() {
            for (i, marker) in [Some(""), Some("/nonexistent/checkout")]
                .into_iter()
                .enumerate()
            {
                let repo = source_repo("dx-launcher-execroot-bad-");
                let main = execroot(&repo.base, "ob", &repo.root(), marker);
                let (code, out, err) = repo.run_in(&repo.root().join("bazel-bin/cli"), &["status"]);
                assert_eq!(
                    (code, out.as_str()),
                    (Some(0i32), "ran status\n"),
                    "{i}: {err}"
                );
                assert_nothing_built_in(&main);
            }
        }

        fn signalled_rebuild(name: &str, sig: &str, signo: i32, seeded: bool) {
            use std::os::unix::process::ExitStatusExt as _;
            let repo = source_repo(name);
            if seeded {
                repo.run_ok();
                repo.touch_build_file();
            }
            let hold = repo.base.join("hold");
            let child = spawn(repo.command().env("STUB_BUILD_HOLD", &hold));
            let started = dx_test_wait::path_appears(
                &repo.base.join("hold.started"),
                Duration::from_secs(30),
            );
            assert!(started.is_ok(), "stub build never started: {started:?}");
            let built = state(&repo.root()).join(format!("built.{}", child.id()));
            assert!(built.exists(), "{}", built.display());
            let status = Command::new("kill")
                .args(["-s", sig, &child.id().to_string()])
                .status()
                .expect("kill runs");
            assert!(status.success());
            fs::write(&hold, "").expect("release the build");
            let out = child.wait_with_output().expect("launcher exits");
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.signal(), Some(signo), "{err}");
            assert!(out.stdout.is_empty(), "{:?}", out.stdout);
            assert!(!err.contains("running the previous dx"), "{err}");
            assert!(!err.contains("bazel build //cli/cli:dx failed"), "{err}");
            let files = repo.state_files();
            assert!(
                files
                    .iter()
                    .all(|file_name| !file_name.rsplit('.').next().is_some_and(
                        |x| !x.is_empty() && x.bytes().all(|item| item.is_ascii_digit())
                    )),
                "{files:?}"
            );
            if seeded {
                repo.assert_state(&["built", "dx", "inputs"], &[]);
                let before = repo.builds();
                repo.run_ok();
                assert_eq!(repo.builds(), before + 1, "the input is still stale");
            }
        }

        #[test]
        fn a_symlinked_alias_marker_runs_the_checkout_once() {
            let repo = source_repo("dx-launcher-execroot-alias-");
            let alias = repo.base.join("alias");
            std::os::unix::fs::symlink(repo.root(), &alias).expect("alias");
            let marker = alias.display().to_string();
            let main = execroot(&repo.base, "ob", &repo.root(), Some(&marker));
            let (code, out, err) = repo.run_in(&repo.root().join("bazel-bin/cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert_eq!(repo.builds(), 1);
            assert_nothing_built_in(&main);
        }

        #[test]
        fn a_marker_naming_another_execroot_is_not_followed() {
            let repo = source_repo("dx-launcher-execroot-chain-");
            let other = execroot(&repo.base, "ob2", &repo.root(), Some("unused"));
            let marker = other.display().to_string();
            let main = execroot(&repo.base, "ob", &repo.root(), Some(&marker));
            let (code, out, err) =
                repo.run_in(&main.join("bazel-out/k8-fastbuild/bin/cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert_nothing_built_in(&main);
            assert_nothing_built_in(&other);
        }

        #[test]
        fn an_execroot_inside_another_execroot_never_reaches_the_outer_checkout() {
            let repo = source_repo("dx-launcher-execroot-nested-");
            let decoy = repo.base.join("decoy");
            checkout(&decoy);
            shell_script(&decoy.join("tools/dx"), "echo decoy \"$@\"\n");
            let marker = decoy.display().to_string();
            let outer = execroot(&repo.base, "outer", &repo.root(), Some(&marker));
            let inner = execroot(&outer.join("_tmp"), "ob", &repo.root(), Some(""));
            let (code, out, err) =
                repo.run_in(&inner.join("bazel-out/k8-fastbuild/bin/cli"), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert_nothing_built_in(&inner);
            assert_nothing_built_in(&outer);
        }

        #[test]
        fn a_signalled_rebuild_leaves_no_temp_files() {
            for (sig, signo) in [("TERM", 15i32), ("INT", 2i32), ("HUP", 1i32)] {
                signalled_rebuild(&format!("dx-launcher-sig-{sig}-"), sig, signo, true);
                signalled_rebuild(&format!("dx-launcher-sig-fresh-{sig}-"), sig, signo, false);
            }
        }

        #[test]
        fn concurrent_stale_runs_all_succeed_and_keep_the_inputs() {
            let repo = source_repo("dx-launcher-concurrent-");
            let barrier = repo.base.join("barrier");
            fs::create_dir_all(&barrier).expect("barrier dir");
            let children: Vec<_> = (0i32..4i32)
                .map(|_| {
                    spawn(
                        repo.command()
                            .env("STUB_BARRIER", &barrier)
                            .env("STUB_BARRIER_N", "4"),
                    )
                })
                .collect();
            for child in children {
                let out = child.wait_with_output().expect("launcher runs");
                assert_eq!(
                    (
                        out.status.code(),
                        String::from_utf8_lossy(&out.stdout).into_owned()
                    ),
                    (Some(0i32), "ran status\n".to_owned()),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            assert_eq!(repo.builds(), 4, "all four runs really built concurrently");
            repo.assert_state(&["built", "dx", "inputs"], &[]);
            repo.assert_inputs_filtered();
            let before = repo.builds();
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), before + 1, "a newer input still rebuilds dx");
        }

        #[test]
        fn an_empty_input_list_rebuilds() {
            let repo = source_repo("dx-launcher-empty-inputs-");
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            fs::write(state(&repo.root()).join("inputs"), "").expect("truncate");
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "an empty input list rebuilds dx");
            repo.assert_inputs_filtered();
        }
        #[test]
        fn source_launcher_runs_the_fresh_dx_when_the_inputs_query_fails() {
            let repo = source_repo("dx-launcher-query-fails-");
            let flag = repo.base.join("query-fails");
            fs::write(&flag, "").expect("flag");
            let (code, out, err) = repo.run();
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(
            err.contains(
                "dx: bazel query for the inputs of //cli/cli:dx failed; running the fresh dx anyway\n"
            ),
            "{err}"
        );
            assert!(err.contains("Server shut down explicitly"), "{err}");
            assert_eq!(repo.builds(), 1);
            repo.assert_state(&["dx"], &["built", "inputs"]);
            let (retry_code, retry_out, retry_err) = repo.run();
            assert_eq!(
                (retry_code, retry_out.as_str()),
                (Some(0i32), "ran status\n"),
                "{retry_err}"
            );
            assert_eq!(repo.builds(), 2, "still stale, so it rebuilds");
            repo.assert_state(&["dx"], &["built", "inputs"]);
            fs::remove_file(&flag).expect("clear flag");
            repo.run_ok();
            assert_eq!(repo.builds(), 3);
            repo.assert_inputs_filtered();
            repo.run_ok();
            assert_eq!(repo.builds(), 3, "a recorded stamp skips Bazel");
            fs::write(&flag, "").expect("flag");
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 4);
            repo.assert_inputs_filtered();
            repo.assert_state(&["built", "dx", "inputs"], &[]);
            repo.run_ok();
            assert_eq!(repo.builds(), 5, "the stamp did not move, so it is stale");
        }

        #[test]
        fn the_inputs_cquery_keeps_analysis_state_when_the_build_discards_it() {
            let repo = source_repo("dx-launcher-notrack-");
            let run = |src: &SourceRepo| {
                let mut cmd = src.command();
                cmd.env("STUB_NOTRACK", "1").env(
                    "DX_LAUNCHER_BAZEL_FLAGS",
                    "--notrack_incremental_state --nokeep_state_after_build",
                );
                let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
                assert_eq!(out.status.code(), Some(0i32));
                String::from_utf8_lossy(&out.stderr).into_owned()
            };
            let err = run(&repo);
            assert!(
                !err.contains("failed; running the fresh dx anyway"),
                "{err}"
            );
            repo.assert_inputs_filtered();
            run(&repo);
            assert_eq!(repo.builds(), 1, "the recorded inputs skip the rebuild");
        }

        #[test]
        fn source_launcher_runs_the_fresh_dx_when_the_deps_cquery_fails() {
            let repo = source_repo("dx-launcher-cquery-fails-");
            let flag = repo.base.join("cquery-fails");
            fs::write(&flag, "").expect("flag");
            let args = repo.base.join("args");
            let mut cmd = repo.command();
            cmd.env("STUB_ARGS", &args);
            let out = spawn(&mut cmd).wait_with_output().expect("launcher runs");
            let err = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                (out.status.code(), String::from_utf8_lossy(&out.stdout)),
                (Some(0i32), "ran status\n".into()),
                "{err}"
            );
            assert!(
            err.contains(
                "dx: bazel query for the inputs of //cli/cli:dx failed; running the fresh dx anyway\n"
            ),
            "{err}"
        );
            let logged = fs::read_to_string(&args).expect("stub args");
            let verbs: Vec<&str> = logged
                .lines()
                .filter_map(|line| {
                    line.split('\t')
                        .find(|arg| ["build", "cquery", "query"].contains(arg))
                })
                .collect();
            assert_eq!(
                verbs,
                ["build", "cquery"],
                "a crashed cquery is not retried and never reaches the query: {logged}"
            );
            assert_eq!(repo.builds(), 1);
            repo.assert_state(&["dx"], &["built", "inputs"]);
            fs::remove_file(&flag).expect("clear flag");
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "the failed cquery left dx stale");
            repo.assert_inputs_filtered();
        }

        #[test]
        fn source_launcher_rebuilds_after_a_preset_edit() {
            let repo = source_repo("dx-launcher-preset-");
            repo.run_ok();
            edit_later(&repo.root().join(".dx/bazelrc"));
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
        }

        #[test]
        fn source_launcher_calls_no_host_text_tools() {
            let repo = source_repo("dx-launcher-no-text-tools-");
            let log = repo.base.join("text-tools.log");
            for tool in ["awk", "dirname", "find", "grep", "sed", "tr", "xargs"] {
                repo.fake(tool, &format!("echo {tool} >> '{}'\nexit 1", log.display()));
            }
            repo.run_ok();
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
            assert!(!log.exists(), "{:?}", fs::read_to_string(&log));
        }

        #[test]
        fn source_launcher_does_not_rebuild_when_bazel_leaves_dx_untouched() {
            let hour = Duration::from_secs(3600);
            let repo = source_repo("dx-launcher-untouched-");
            fs::write(repo.base.join("keep-dx"), "").expect("flag");
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            backdate_tree(&repo.root(), hour * 2);
            repo.run_ok();
            assert_eq!(
                repo.builds(),
                1,
                "a backdated, unedited tree is not rebuilt"
            );
            let build_file = repo.root().join("cli/cli/BUILD.bazel");
            fs::write(&build_file, "# edited\n").expect("edit");
            backdate(&build_file, hour);
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
            repo.run_ok();
            assert_eq!(repo.builds(), 2, "an unchanged dx is not rebuilt again");
        }

        #[test]
        fn source_launcher_reports_a_missing_bazel() {
            let repo = source_repo("dx-launcher-no-bazel-");
            fs::remove_file(repo.base.join("stub/bazel")).expect("remove stub");
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(err.contains("bazel is not on PATH"), "{err}");
            assert!(!err.contains("bazel run @rules_dx"), "{err}");
        }

        fn hook_without_dx(hook: &str, command: &str) -> (Option<i32>, String, usize) {
            use std::io::Write as _;
            let repo = source_repo("dx-launcher-hook-no-dx-");
            let mut cmd = repo.command_in(&repo.root(), &["worktree", "hook", hook]);
            cmd.stdin(Stdio::piped());
            let mut child = spawn(&mut cmd);
            let input = format!(r#"{{"tool_name":"Bash","tool_input":{{"command":"{command}"}}}}"#);
            match child
                .stdin
                .take()
                .expect("stdin")
                .write_all(input.as_bytes())
            {
                Err(error) if error.kind() != ErrorKind::BrokenPipe => {
                    panic!("write stdin: {error}")
                }
                _ => {}
            }
            let out = child.wait_with_output().expect("launcher runs");
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
                repo.builds(),
            )
        }

        #[test]
        fn a_tool_call_hook_without_a_dx_passes_without_building() {
            for hook in ["guard", "stop", "git"] {
                let (code, err, builds) = hook_without_dx(hook, "tools/dx test //cli/path:all");
                assert_eq!((code, builds), (Some(0i32), 0), "{hook}: {err}");
            }
        }

        #[test]
        fn the_guard_without_a_dx_holds_back_a_deploy_with_apply() {
            let (code, err, builds) =
                hook_without_dx("guard", "tools/dx deploy --apply //app:push");
            assert_eq!((code, builds), (Some(2i32), 0), "{err}");
            assert!(err.contains("dx is not built yet"), "{err}");
            let (pass_code, pass_err, _) = hook_without_dx("guard", "tools/dx deploy //app:push");
            assert_eq!(pass_code, Some(0i32), "{pass_err}");
        }

        fn bazelisk_host(name: &str, pinned: bool) -> SourceRepo {
            let repo = source_repo(name);
            let served = repo.base.join("served-bazelisk");
            fs::rename(repo.base.join("stub/bazel"), &served).expect("move stub");
            let applets = dx_testing::env_files("DX_COREUTILS");
            let sha256sum = applets[0].parent().expect("applets").join("sha256sum");
            let out = Command::new(sha256sum)
                .arg(&served)
                .output()
                .expect("sha256sum");
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let sum = if pinned {
                text.split(' ').next().expect("sum").to_owned()
            } else {
                "0".repeat(64)
            };
            fs::create_dir_all(repo.root().join("tools/bazelisk")).expect("pin dir");
            fs::write(
                repo.root().join("tools/bazelisk/pin.env"),
                format!("BAZELISK_VERSION=9.9.9\nBAZELISK_SHA256_LINUX_AMD64={sum}\n"),
            )
            .expect("pin");
            repo.fake(
                "uname",
                "case $1 in -m) echo x86_64 ;; *) echo Linux ;; esac",
            );
            repo.fake(
            "curl",
            &format!(
                "out=\nfor a in \"$@\"; do\n  [ \"$prev\" = -o ] && out=$a\n  prev=$a\ndone\nprintf '%s\\n' \"$a\" >> '{}'\ncp '{}' \"$out\"",
                repo.base.join("fetches").display(),
                served.display()
            ),
        );
            repo
        }

        #[test]
        fn source_launcher_fetches_the_pinned_bazelisk_once_when_bazel_is_missing() {
            let repo = bazelisk_host("dx-launcher-fetch-bazelisk-", true);
            repo.run_ok();
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
            let fetches = fs::read_to_string(repo.base.join("fetches")).expect("fetch log");
            assert_eq!(
                fetches,
                "https://github.com/bazelbuild/bazelisk/releases/download/v9.9.9/bazelisk-linux-amd64\n"
            );
            let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
            let names: Vec<String> = fs::read_dir(&dir)
                .expect("bazelisk dir")
                .flatten()
                .map(|item| item.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, ["bazel"]);
        }

        fn rekey_host(repo: &SourceRepo, key: &str, kernel: &str, machine: &str) {
            let pin = repo.root().join("tools/bazelisk/pin.env");
            let text = fs::read_to_string(&pin).expect("pin");
            let rekeyed = text.replace("BAZELISK_SHA256_LINUX_AMD64", key);
            fs::write(&pin, rekeyed).expect("pin");
            repo.fake(
                "uname",
                &format!("case $1 in -m) echo {machine} ;; *) echo {kernel} ;; esac"),
            );
        }

        #[test]
        fn source_launcher_fetches_the_pinned_bazelisk_for_each_host() {
            for (key, kernel, machine, asset, exe) in [
                (
                    "BAZELISK_SHA256_DARWIN_ARM64",
                    "Darwin",
                    "arm64",
                    "bazelisk-darwin-arm64",
                    "bazel",
                ),
                (
                    "BAZELISK_SHA256_DARWIN_AMD64",
                    "Darwin",
                    "x86_64",
                    "bazelisk-darwin-amd64",
                    "bazel",
                ),
                (
                    "BAZELISK_SHA256_LINUX_ARM64",
                    "Linux",
                    "aarch64",
                    "bazelisk-linux-arm64",
                    "bazel",
                ),
                (
                    "BAZELISK_SHA256_WINDOWS_AMD64",
                    "MINGW64_NT-10.0",
                    "x86_64",
                    "bazelisk-windows-amd64.exe",
                    "bazel.exe",
                ),
                (
                    "BAZELISK_SHA256_WINDOWS_ARM64",
                    "MINGW64_NT-10.0",
                    "aarch64",
                    "bazelisk-windows-arm64.exe",
                    "bazel.exe",
                ),
            ] {
                let repo = bazelisk_host("dx-launcher-bazelisk-hosts-", true);
                rekey_host(&repo, key, kernel, machine);
                let (_, _, err) = repo.run_in(&repo.root(), &["status"]);
                let fetches = fs::read_to_string(repo.base.join("fetches")).expect("fetch log");
                assert_eq!(
                    fetches,
                    format!(
                        "https://github.com/bazelbuild/bazelisk/releases/download/v9.9.9/{asset}\n"
                    ),
                    "{key}: {err}"
                );
                let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
                assert!(dir.join(exe).is_file(), "{key}: {err}");
            }
        }

        #[test]
        fn source_launcher_refuses_a_bazelisk_that_does_not_match_its_pin() {
            let repo = bazelisk_host("dx-launcher-bad-bazelisk-", false);
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(err.contains("does not match its sha256"), "{err}");
            assert!(err.contains("bazel is not on PATH"), "{err}");
            assert_eq!(repo.builds(), 0);
            let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
            assert_eq!(fs::read_dir(&dir).expect("bazelisk dir").count(), 0);
        }

        #[test]
        fn the_fetched_bazelisk_downloads_bazel_from_github_unless_told_otherwise() {
            let repo = bazelisk_host("dx-launcher-bazelisk-base-", true);
            shell_script(&repo.base.join("payload"), "echo \"$BAZELISK_BASE_URL\"\n");
            let (code, out, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(
                (code, out.as_str()),
                (
                    Some(0i32),
                    "https://github.com/bazelbuild/bazel/releases/download\n"
                ),
                "{err}"
            );
            let (mirror_code, mirror_out, mirror_err) = spawn(
                repo.command_in(&repo.root(), &["status"])
                    .env("BAZELISK_BASE_URL", "https://mirror.example"),
            )
            .wait_with_output()
            .map(|item| {
                (
                    item.status.code(),
                    String::from_utf8_lossy(&item.stdout).into_owned(),
                    String::from_utf8_lossy(&item.stderr).into_owned(),
                )
            })
            .expect("launcher runs");
            assert_eq!(
                (mirror_code, mirror_out.as_str()),
                (Some(0i32), "https://mirror.example\n"),
                "{mirror_err}"
            );
        }

        #[test]
        fn a_blocked_bazelisk_download_names_its_host() {
            let repo = bazelisk_host("dx-launcher-blocked-bazelisk-", true);
            repo.fake("curl", "exit 22");
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(
                err.contains("cannot download Bazelisk from github.com"),
                "{err}"
            );
            assert!(!err.contains("dx: bazel is not on PATH\n"), "{err}");
            assert_eq!(repo.builds(), 0);
            let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
            assert_eq!(fs::read_dir(&dir).expect("bazelisk dir").count(), 0);
        }

        fn released(name: &str, pinned: bool) -> SourceRepo {
            let repo = source_repo(name);
            let served = repo.base.join("payload");
            let applets = dx_testing::env_files("DX_COREUTILS");
            let sha256sum = applets[0].parent().expect("applets").join("sha256sum");
            let out = Command::new(sha256sum)
                .arg(&served)
                .output()
                .expect("sha256sum");
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let sum = if pinned {
                text.split(' ').next().expect("sum").to_owned()
            } else {
                "0".repeat(64)
            };
            fs::create_dir_all(repo.root().join("cli/prebuilt")).expect("prebuilt dir");
            fs::write(
            repo.root().join("cli/prebuilt/pins.bzl"),
            format!(
                "SCHEMA = 1\n\nDX_VERSION = \"1.2.3\"\n\nURL_TEMPLATE = \"https://github.com/devhusdk/rules_dx/releases/download/v{{version}}/{{asset}}\"\n\nPINS = {{\n    \"dx\": {{\n        \"linux_arm64\": \"{zero}\",\n        \"linux_x86_64\": \"{sum}\",\n    }},\n    \"launcher\": {{\n        \"linux_x86_64\": \"{zero}\",\n    }},\n}}\n",
                zero = "1".repeat(64)
            ),
        )
        .expect("pins");
            repo.fake(
                "uname",
                "case $1 in -m) echo x86_64 ;; *) echo Linux ;; esac",
            );
            repo.fake(
            "curl",
            &format!(
                "out=\nfor a in \"$@\"; do\n  [ \"$prev\" = -o ] && out=$a\n  prev=$a\ndone\nprintf '%s\\n' \"$a\" >> '{}'\ncp '{}' \"$out\"",
                repo.base.join("fetches").display(),
                served.display()
            ),
        );
            repo
        }

        #[test]
        fn a_release_checkout_runs_the_pinned_dx_without_building() {
            let repo = released("dx-launcher-prebuilt-", true);
            repo.run_ok();
            repo.run_ok();
            assert_eq!(repo.builds(), 0);
            let fetches = fs::read_to_string(repo.base.join("fetches")).expect("fetch log");
            assert_eq!(
                fetches,
                "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-linux-x86_64\n",
                "the second run reuses the fetched dx"
            );
        }

        #[test]
        fn a_release_checkout_builds_dx_when_the_download_does_not_match_its_pin() {
            let repo = released("dx-launcher-prebuilt-bad-", false);
            let (code, out, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(
            err.contains(
                "dx: the released dx download does not match its sha256 in cli/prebuilt/pins.bzl\n"
            ),
            "{err}"
        );
            assert!(
                err.contains(
                    "dx: cannot fetch the released dx 1.2.3; building //cli/cli:dx instead\n"
                ),
                "{err}"
            );
            assert_eq!(repo.builds(), 1);
            let dir = repo.base.join("home/.cache/dx/prebuilt");
            assert_eq!(
                fs::read_dir(dir.join("0".repeat(64)))
                    .expect("prebuilt dir")
                    .count(),
                0
            );
        }

        #[test]
        fn a_release_checkout_builds_dx_when_the_download_is_blocked() {
            let repo = released("dx-launcher-prebuilt-blocked-", true);
            repo.fake("curl", "exit 22");
            let (code, out, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!((code, out.as_str()), (Some(0i32), "ran status\n"), "{err}");
            assert!(
                err.contains("dx: cannot fetch the released dx 1.2.3"),
                "{err}"
            );
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn a_git_checkout_runs_the_pinned_dx_only_at_its_clean_release_tag() {
            let repo = released("dx-launcher-prebuilt-git-", true);
            fs::create_dir_all(repo.root().join(".git")).expect("git dir");
            let tag = repo.base.join("tag");
            let dirty = repo.base.join("dirty");
            repo.fake(
            "git",
            &format!(
                "case $* in\n*' rev-parse -q --verify HEAD') echo aaaa ;;\n*' rev-parse -q --verify refs/tags/v1.2.3^{{commit}}') cat '{}' ;;\n*' diff --quiet HEAD --') [ ! -e '{}' ] ;;\n*) exit 9 ;;\nesac",
                tag.display(),
                dirty.display()
            ),
        );
            fs::write(&tag, "bbbb\n").expect("tag");
            repo.run_ok();
            assert_eq!(repo.builds(), 1, "HEAD is not the release tag");
            fs::write(&tag, "aaaa\n").expect("tag");
            fs::write(&dirty, "").expect("dirty");
            repo.run_ok();
            assert!(
                !repo.base.join("fetches").exists(),
                "a tracked edit builds dx"
            );
            fs::remove_file(&dirty).expect("clean");
            repo.run_ok();
            assert_eq!(
                fs::read_to_string(repo.base.join("fetches")).expect("fetch log"),
                "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-linux-x86_64\n"
            );
        }

        #[test]
        fn a_checkout_with_unfilled_pins_builds_dx() {
            let repo = source_repo("dx-launcher-prebuilt-main-");
            fs::create_dir_all(repo.root().join("cli/prebuilt")).expect("prebuilt dir");
            fs::write(
            repo.root().join("cli/prebuilt/pins.bzl"),
            "SCHEMA = 1\n\nDX_VERSION = \"0.0.0\"\n\nURL_TEMPLATE = \"https://example.invalid/{asset}\"\n\nPINS = {}\n",
        )
        .expect("pins");
            repo.fake("curl", "exit 22");
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn a_fork_pin_probes_the_fork_release() {
            let repo = bazelisk_host("dx-launcher-fork-bazel-", true);
            fs::write(repo.root().join(".bazelversion"), "devhusdk/9.4.0-dx6\n")
                .expect("bazelversion");
            let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
            fs::create_dir_all(&dir).expect("bazelisk dir");
            repo.break_build_at(&dir.join("bazel"));
            let probes = repo.base.join("probes");
            repo.fake(
                "curl",
                &format!(
                    "for a in \"$@\"; do u=$a; done\necho \"$u\" >> '{}'\nexit 22",
                    probes.display()
                ),
            );
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert_eq!(
                fs::read_to_string(&probes).expect("probe log"),
                "https://github.com/devhusdk/bazel/releases/download/9.4.0-dx6/bazel-9.4.0-dx6-linux-x86_64.sha256\n"
            );
        }

        #[test]
        fn a_failed_first_build_names_a_blocked_bazel_download_host() {
            let repo = bazelisk_host("dx-launcher-blocked-bazel-", true);
            fs::write(repo.root().join(".bazelversion"), "9.4.0\n").expect("bazelversion");
            let dir = repo.base.join("home/.cache/dx/bazelisk/9.9.9");
            fs::create_dir_all(&dir).expect("bazelisk dir");
            repo.break_build_at(&dir.join("bazel"));
            let probes = repo.base.join("probes");
            repo.fake(
                "curl",
                &format!(
                    "for a in \"$@\"; do u=$a; done\necho \"$u\" >> '{}'\nexit 22",
                    probes.display()
                ),
            );
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(
                err.contains("cannot download Bazel from github.com"),
                "{err}"
            );
            assert_eq!(
                fs::read_to_string(&probes).expect("probe log"),
                "https://github.com/bazelbuild/bazel/releases/download/9.4.0/bazel-9.4.0-linux-x86_64.sha256\n"
            );
            let out = spawn(
                repo.command_in(&repo.root(), &["status"])
                    .env("BAZELISK_BASE_URL", "https://mirror.example/bazel"),
            )
            .wait_with_output()
            .expect("launcher runs");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(1i32), "{stderr}");
            assert!(
                stderr.contains("cannot download Bazel from mirror.example for Bazelisk"),
                "{stderr}"
            );
            repo.fake("curl", "exit 0");
            let (retry_code, _, retry_err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(retry_code, Some(1i32), "{retry_err}");
            assert!(
                retry_err.contains("bazel build //cli/cli:dx failed"),
                "{retry_err}"
            );
            assert!(!retry_err.contains("cannot download"), "{retry_err}");
        }

        #[test]
        fn a_failed_first_build_names_an_unreachable_module_registry() {
            let repo = source_repo("dx-launcher-bcr-");
            repo.break_build();
            let probes = repo.base.join("probes");
            repo.fake(
                "curl",
                &format!(
                    "for a in \"$@\"; do u=$a; done\necho \"$u\" >> '{}'\nexit 22",
                    probes.display()
                ),
            );
            let (code, _, err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(code, Some(1i32), "{err}");
            assert!(err.contains("cannot reach bcr.bazel.build"), "{err}");
            assert_eq!(
                fs::read_to_string(&probes).expect("probe log"),
                "https://bcr.bazel.build/bazel_registry.json\n"
            );
            repo.fake("curl", "exit 0");
            let (retry_code, _, retry_err) = repo.run_in(&repo.root(), &["status"]);
            assert_eq!(retry_code, Some(1i32), "{retry_err}");
            assert!(
                retry_err.contains("bazel build //cli/cli:dx failed"),
                "{retry_err}"
            );
            assert!(!retry_err.contains("cannot reach"), "{retry_err}");
        }

        #[test]
        fn source_launcher_runs_dx_exe_natively_under_msys() {
            let repo = source_repo("dx-launcher-msys-");
            let log = repo.base.join("calls.log");
            fs::write(repo.root().join(".bazelrc"), "common --disk_cache=/x\n").expect("rc");
            repo.fake("uname", "echo MINGW64_NT-10.0");
            repo.fake(
                "cygpath",
                &format!("echo cygpath >> '{}'\necho \"$2\"", log.display()),
            );
            repo.fake("cmd.exe", &format!("echo cmd.exe >> '{}'", log.display()));
            fs::write(
                repo.base.join("payload"),
                "#!/bin/sh\nprintf '%s\\n' \"$MSYS2_ARG_CONV_EXCL\" \"$@\"\n",
            )
            .expect("payload");
            let (code, out, err) = repo.run_in(&repo.root(), &["a&b", "c|d", "^e", "%PATH%"]);
            assert_eq!(code, Some(0i32), "{out}{err}");
            assert_eq!(out, "*\na&b\nc|d\n^e\n%PATH%\n");
            assert!(repo.root().join("bazel-bin/cli/cli/dx.exe").exists());
            assert!(
                !log.exists(),
                "{}",
                fs::read_to_string(&log).unwrap_or_default()
            );
        }

        #[test]
        fn source_launcher_runs_from_a_path_with_a_space() {
            let repo = source_repo_in("dx-launcher-space-", "rules dx");
            repo.run_ok();
            repo.run_ok();
            assert_eq!(repo.builds(), 1);
            repo.touch_build_file();
            repo.run_ok();
            assert_eq!(repo.builds(), 2);
        }
    }

    #[cfg(windows)]
    mod cmd {
        use super::*;
        use dx_test_scratch::{TempDir, scratch};
        use std::path::Path;
        use std::process::Command;

        struct SourceRepo {
            _guard: TempDir,
            base: std::path::PathBuf,
        }

        fn checkout(root: &Path) {
            std::fs::create_dir_all(root.join("cli/cli")).expect("cli dir");
            std::fs::create_dir_all(root.join(".dx")).expect("dx dir");
            std::fs::create_dir_all(root.join("tools")).expect("tools dir");
            std::fs::write(
                root.join("MODULE.bazel"),
                "module(\r\n    name = \"rules_dx\",\r\n)\r\n",
            )
            .expect("module");
            std::fs::write(root.join("cli/cli/BUILD.bazel"), "").expect("build file");
            std::fs::write(root.join(".dx/bazelrc"), "").expect("preset");
            let text = std::fs::read_to_string(env_file("DX_LAUNCHER_CMD")).expect("launcher");
            std::fs::write(
                root.join("tools/dx.cmd"),
                text.replace("\r\n", "\n").replace('\n', "\r\n"),
            )
            .expect("launcher");
        }

        fn source_repo(name: &str) -> SourceRepo {
            let guard = scratch(name).unwrap();
            let base = guard.path().to_path_buf();
            checkout(&base.join("repo"));
            std::fs::create_dir_all(base.join("stub")).expect("stub dir");
            std::fs::write(
            base.join("stub/bazel.cmd"),
            "@echo off\r\nif defined STUB_ARGS echo %*>>\"%STUB_ARGS%\"\r\nset \"OP=%3\"\r\nif \"%1\"==\"build\" set \"OP=build\"\r\nif \"%1\"==\"query\" set \"OP=query\"\r\necho %OP%>>\"%STUB_LOG%\"\r\nset \"SRC=%SystemRoot%\\System32\\hostname.exe\"\r\nif defined STUB_EXE set \"SRC=%STUB_EXE%\"\r\nif \"%OP%\"==\"build\" (\r\n  if not exist bazel-bin\\cli\\cli mkdir bazel-bin\\cli\\cli\r\n  copy /y \"%SRC%\" bazel-bin\\cli\\cli\\dx.exe >nul\r\n)\r\nif \"%OP%\"==\"query\" if exist \"%STUB_QUERY_FAIL%\" exit /b 1\r\nif \"%OP%\"==\"query\" (\r\n  echo //cli/cli:BUILD.bazel\r\n  ping -n 2 127.0.0.1 >nul\r\n  echo @rules_rust//rust:defs.bzl\r\n)\r\nexit /b 0\r\n",
        )
        .expect("bazel stub");
            SourceRepo {
                _guard: guard,
                base,
            }
        }

        impl SourceRepo {
            fn assert_inputs_filtered(&self) {
                let inputs = self.inputs();
                assert!(
                    inputs
                        .lines()
                        .any(|line| line.trim_end() == "//cli/cli:BUILD.bazel"),
                    "{inputs}"
                );
                assert!(
                    inputs.lines().all(|line| line.starts_with("//")),
                    "{inputs}"
                );
            }

            fn assert_state(&self, present: &[&str], absent: &[&str]) {
                let files = self.state_files();
                for name in present {
                    assert!(
                        files.iter().any(|file| file == name),
                        "{name} missing: {files:?}"
                    );
                }
                for name in absent {
                    assert!(
                        !files.iter().any(|file| file == name),
                        "{name} kept: {files:?}"
                    );
                }
            }

            fn builds(&self) -> usize {
                std::fs::read_to_string(self.base.join("calls")).map_or(0, |text| {
                    text.lines().filter(|line| line.trim() == "build").count()
                })
            }

            fn command(&self, args: &[&str], log: &Path) -> Command {
                self.command_in(&self.root(), args, log)
            }

            fn command_in(&self, cwd: &Path, args: &[&str], log: &Path) -> Command {
                let system = system32();
                let mut cmd = Command::new("cmd");
                cmd.arg("/c")
                    .arg(self.root().join("tools/dx.cmd"))
                    .args(args)
                    .current_dir(cwd)
                    .env(
                        "PATH",
                        format!(
                            "{};{};{}",
                            self.base.join("stub").display(),
                            system.display(),
                            system.join("WindowsPowerShell\\v1.0").display()
                        ),
                    )
                    .env_remove("CI")
                    .env_remove("BAZEL_TEST")
                    .env("USERPROFILE", self.base.join("userprofile"))
                    .env("ProgramData", self.base.join("programdata"))
                    .env_remove("DX_LAUNCHER_BAZEL_FLAGS")
                    .env_remove("BAZELISK_BASE_URL")
                    .env_remove("USE_BAZEL_VERSION")
                    .env("STUB_LOG", log)
                    .env("STUB_QUERY_FAIL", self.base.join("query-fails"));
                cmd
            }

            fn inputs(&self) -> String {
                std::fs::read_to_string(state(&self.root()).join("inputs")).expect("inputs")
            }

            fn repin_gated(&self) {
                std::fs::write(
                self.base.join("stub/bazel.cmd"),
                "@echo off\r\nset \"OP=%3\"\r\nif \"%1\"==\"build\" set \"OP=build\"\r\nif \"%1\"==\"query\" set \"OP=query\"\r\nif \"%OP%\"==\"query\" echo //cli/cli:BUILD.bazel\r\nif not \"%OP%\"==\"build\" exit /b 0\r\necho build>>\"%STUB_LOG%\"\r\nif not \"%CARGO_BAZEL_REPIN%\"==\"1\" exit /b 1\r\necho repin>>\"%STUB_LOG%\"\r\nif not exist bazel-bin\\cli\\cli mkdir bazel-bin\\cli\\cli\r\ncopy /y \"%SystemRoot%\\System32\\hostname.exe\" bazel-bin\\cli\\cli\\dx.exe >nul\r\nexit /b 0\r\n",
            )
            .expect("gated bazel stub");
            }

            fn repins(&self) -> usize {
                std::fs::read_to_string(self.base.join("calls")).map_or(0, |text| {
                    text.lines().filter(|line| line.trim() == "repin").count()
                })
            }

            fn root(&self) -> std::path::PathBuf {
                self.base.join("repo")
            }

            fn run(&self, args: &[&str]) -> (Option<i32>, String) {
                self.run_in(&self.root(), args)
            }

            fn run_in(&self, cwd: &Path, args: &[&str]) -> (Option<i32>, String) {
                let out = self
                    .command_in(cwd, args, &self.base.join("calls"))
                    .output()
                    .expect("launcher runs");
                (
                    out.status.code(),
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    ),
                )
            }

            fn state_files(&self) -> Vec<String> {
                let mut names: Vec<String> = std::fs::read_dir(state(&self.root()))
                    .expect("state dir")
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                names
            }
        }

        #[test]
        fn cmd_launcher_reads_the_remote_cache_only_with_a_key_outside_ci() {
            for entry in REMOTE_CACHE_CASES {
                let (env, want) = (&entry.0, &entry.1);
                for before in [None, Some(REMOTE_CACHE_ON)] {
                    let repo = source_repo("dx-launcher-cmd-remote-cache-");
                    let rc = remote_cache_rc(&repo.root());
                    if let Some(text) = before {
                        std::fs::create_dir_all(rc.parent().expect("rc dir")).expect("mkdir");
                        std::fs::write(&rc, text).expect("earlier rc");
                    }
                    let mut cmd = repo.command(&[], &repo.base.join("calls"));
                    cmd.env_remove("BUILDBUDDY_API_KEY")
                        .env_remove("REMOTE_CACHE_HEADER")
                        .envs(env.iter().copied());
                    let out = cmd.output().expect("launcher runs");
                    assert_eq!(
                        out.status.code(),
                        Some(0),
                        "{env:?}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                    assert_eq!(
                        remote_cache_text(&repo.root()).as_deref(),
                        *want,
                        "{env:?} {before:?}"
                    );
                }
            }
        }

        #[test]
        fn cmd_update_apply_dx_crates_repins_when_dx_does_not_build() {
            for args in [
                &["update", "--apply", "dx_crates"][..],
                &["update", "--apply"][..],
            ] {
                let repo = source_repo("dx-launcher-cmd-repin-");
                repo.repin_gated();
                repo.run(args);
                assert_eq!((repo.builds(), repo.repins()), (2, 1), "{args:?}");
            }
        }

        #[test]
        fn cmd_update_apply_cargo_does_not_repin() {
            let repo = source_repo("dx-launcher-cmd-norepin-");
            repo.repin_gated();
            repo.run(&["update", "--apply", "cargo"]);
            assert_eq!((repo.builds(), repo.repins()), (1, 0));
        }

        #[test]
        fn cmd_launcher_rebuilds_only_when_an_input_is_newer() {
            let repo = source_repo("dx-launcher-cmd-source-");
            let root = repo.root();
            let run = |args: &[&str]| repo.run(args);
            let run_ok = |args: &[&str]| {
                let (code, out) = run(args);
                assert_eq!(code, Some(0), "{out}");
            };
            let builds = || repo.builds();
            run_ok(&[]);
            assert_eq!(builds(), 1, "a missing dx is built");
            assert!(state(&root).join("inputs").exists());
            run_ok(&[]);
            assert_eq!(builds(), 1, "an unchanged tree runs dx without Bazel");
            let preset = std::fs::File::options()
                .write(true)
                .open(root.join(".dx/bazelrc"))
                .expect("open preset");
            preset
                .set_modified(std::time::SystemTime::now() + core::time::Duration::from_secs(3600))
                .expect("touch preset");
            drop(preset);
            run(&["worktree", "hook", "guard"]);
            assert_eq!(builds(), 1, "a hook runs the built dx without Bazel");
            run_ok(&[]);
            assert_eq!(builds(), 2, "a newer preset layer rebuilds dx");
        }

        #[test]
        fn cmd_launcher_sweeps_guid_temps_older_than_a_day() {
            let repo = source_repo("dx-launcher-cmd-sweep-");
            let state = state(&repo.root());
            std::fs::create_dir_all(&state).expect("state dir");
            let guid = "0f8fad5b-d9cb-469f-a165-70867728950e";
            let recent = "1f8fad5b-d9cb-469f-a165-70867728950e";
            let age = |name: &str, hours: u64| {
                let path = state.join(name);
                std::fs::write(&path, "").expect("temp");
                let file = std::fs::File::options()
                    .write(true)
                    .open(&path)
                    .expect("open temp");
                file.set_modified(
                    std::time::SystemTime::now() - core::time::Duration::from_secs(hours * 3600),
                )
                .expect("backdate");
            };
            let stale = ["dx.exe", "built", "inputs", "query", "deps", "dc"]
                .map(|part| format!("{part}.{guid}"));
            for name in &stale {
                age(name, 25);
            }
            age(&format!("built.{recent}"), 1);
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            for name in &stale {
                assert!(!state.join(name).exists(), "{name} is older than a day");
            }
            assert!(
                state.join(format!("built.{recent}")).exists(),
                "a recent temp is kept"
            );
        }

        #[test]
        fn cmd_a_launcher_run_from_bazel_bin_runs_its_checkout_dx() {
            let repo = source_repo("dx-launcher-cmd-execroot-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            let ob = repo.base.join("ob");
            let main = ob.join("execroot/_main");
            let bin = main.join("bazel-out/x64_windows-fastbuild/bin/cli");
            std::fs::create_dir_all(&bin).expect("bin");
            std::fs::create_dir_all(main.join("tools")).expect("tools");
            std::fs::create_dir_all(main.join("cli/cli")).expect("cli");
            std::fs::copy(slot.join("MODULE.bazel"), main.join("MODULE.bazel")).expect("module");
            std::fs::copy(
                slot.join("cli/cli/BUILD.bazel"),
                main.join("cli/cli/BUILD.bazel"),
            )
            .expect("build");
            std::fs::copy(slot.join("tools/dx.cmd"), main.join("tools/dx.cmd")).expect("launcher");
            let marker = slot.display().to_string().replace('\\', "/");
            std::fs::write(ob.join("execroot/DO_NOT_BUILD_HERE"), marker).expect("marker");
            let (code, out) = repo.run_in(&bin, &[]);
            assert_eq!(code, Some(0), "{out}");
            assert!(state(&slot).join("built").exists());
            assert!(!main.join(".dx").exists(), "no dx state in the execroot");
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
        }

        #[test]
        fn cmd_a_launcher_run_from_another_checkout_runs_that_checkout_dx() {
            let repo = source_repo("dx-launcher-cmd-slot-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            let (slot_code, slot_out) = repo.run_in(&slot.join("cli"), &[]);
            assert_eq!(slot_code, Some(0), "{slot_out}");
            assert!(state(&slot).join("built").exists());
            assert!(slot.join("bazel-bin/cli/cli/dx.exe").exists());
            assert!(!state(&repo.root()).exists());
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
            let (repo_code, repo_out) = repo.run(&[]);
            assert_eq!(repo_code, Some(0), "{repo_out}");
            assert!(state(&repo.root()).join("built").exists());
            assert_eq!(repo.builds(), 2, "the repo builds its own dx");
            std::fs::remove_file(slot.join("bazel-bin/cli/cli/dx.exe")).expect("drop slot dx");
            repo.run_in(&slot, &["worktree", "hook", "guard"]);
            assert_eq!(repo.builds(), 2, "a hook never builds the slot dx");
            assert!(!slot.join("bazel-bin/cli/cli/dx.exe").exists());
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            assert_eq!(repo.builds(), 2, "the repo runs its dx in place");
        }

        #[test]
        fn cmd_concurrent_stale_runs_all_succeed_and_keep_the_inputs() {
            let repo = source_repo("dx-launcher-cmd-concurrent-");
            let children: Vec<_> = (0_i32..4_i32)
                .map(|_| {
                    repo.command(&[], Path::new("NUL"))
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped())
                        .spawn()
                        .expect("launcher starts")
                })
                .collect();
            for child in children {
                let out = child.wait_with_output().expect("launcher runs");
                assert_eq!(
                    out.status.code(),
                    Some(0),
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            repo.assert_state(&["built", "dx.exe", "inputs"], &[]);
            repo.assert_inputs_filtered();
        }

        fn system32() -> std::path::PathBuf {
            Path::new(&std::env::var("SystemRoot").expect("system root")).join("System32")
        }

        fn system_exe(name: &str) -> std::path::PathBuf {
            system32().join(name)
        }

        fn touch_preset(root: &Path) {
            let preset = std::fs::File::options()
                .write(true)
                .open(root.join(".dx/bazelrc"))
                .expect("open preset");
            preset
                .set_modified(std::time::SystemTime::now() + core::time::Duration::from_secs(3600))
                .expect("touch preset");
        }

        struct Running {
            child: std::process::Child,
            out: std::io::BufReader<std::process::ChildStdout>,
            stopped: bool,
        }

        impl Running {
            fn stop(&mut self) {
                if core::mem::replace(&mut self.stopped, true) {
                    return;
                }
                let _: std::io::Result<std::process::Output> =
                    Command::new(system_exe("taskkill.exe"))
                        .args(["/T", "/F", "/PID", &self.child.id().to_string()])
                        .output();
                let _: std::io::Result<()> = self.child.kill();
                let _: std::io::Result<usize> =
                    std::io::Read::read_to_end(&mut self.out, &mut Vec::new());
                let _: std::io::Result<std::process::ExitStatus> = self.child.wait();
            }
        }

        impl Drop for Running {
            fn drop(&mut self) {
                self.stop();
            }
        }

        #[test]
        fn cmd_a_running_dx_does_not_lock_its_rebuild() {
            let repo = source_repo("dx-launcher-cmd-running-");
            let root = repo.root();
            let calls = repo.base.join("calls");
            let out = repo
                .command(&["--exit-code=0"], &calls)
                .env(
                    "STUB_EXE",
                    dx_testing::process_probe()
                        .to_string_lossy()
                        .replace('/', "\\"),
                )
                .output()
                .expect("launcher runs");
            assert_eq!(out.status.code(), Some(0), "{out:?}");
            assert_eq!(repo.builds(), 1, "{out:?}");
            let mut child = repo
                .command(&["--print-exe", "--sleep-ms=30000"], &calls)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("launcher starts");
            let stdout = child.stdout.take().expect("stdout");
            let mut running = Running {
                child,
                out: std::io::BufReader::new(stdout),
                stopped: false,
            };
            let mut line = String::new();
            std::io::BufRead::read_line(&mut running.out, &mut line).expect("read the running dx");
            assert!(!line.is_empty(), "the launcher exited before dx ran");
            assert_eq!(
                std::fs::canonicalize(line.trim()).expect("the running dx exists"),
                std::fs::canonicalize(state(&root).join("dx.exe")).expect("the launcher copy"),
                "the running dx is the launcher copy"
            );
            std::fs::remove_file(root.join("bazel-bin/cli/cli/dx.exe"))
                .expect("a running dx leaves bazel-bin dx.exe free");
            touch_preset(&root);
            let (rebuilt_code, rebuilt) = repo.run(&[]);
            assert_eq!(rebuilt_code, Some(0), "{rebuilt}");
            assert_eq!(repo.builds(), 2, "{rebuilt}");
            let host = Command::new(system_exe("hostname.exe"))
                .output()
                .expect("hostname runs");
            let name = String::from_utf8_lossy(&host.stdout).trim().to_owned();
            assert!(!name.is_empty());
            assert!(rebuilt.contains(&name), "{name}: {rebuilt}");
            running.stop();
            let (stopped_code, stopped) = repo.run(&[]);
            assert_eq!(stopped_code, Some(0), "{stopped}");
            repo.assert_state(&["built", "dx.exe", "inputs"], &[]);
        }

        fn run_with_path(repo: &SourceRepo, path: String, ps_exit: &str) -> (Option<i32>, String) {
            let out = repo
                .command(&[], &repo.base.join("calls"))
                .env("PATH", path)
                .env("STUB_PS_EXIT", ps_exit)
                .output()
                .expect("launcher runs");
            (
                out.status.code(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ),
            )
        }

        fn hostname() -> String {
            let name = Command::new(system_exe("hostname.exe"))
                .output()
                .expect("hostname runs");
            String::from_utf8_lossy(&name.stdout).trim().to_owned()
        }

        #[test]
        fn cmd_without_powershell_asks_for_it() {
            let repo = source_repo("cmd-no-powershell");
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            let path = format!("{}\\stub;{}", repo.base.display(), system32().display());
            let (code, out) = run_with_path(&repo, path, "0");
            assert_eq!(code, Some(1), "{out}");
            assert!(out.contains("powershell is needed to rebuild dx"), "{out}");
            assert!(!out.contains(&hostname()), "{out}");
            assert_eq!(repo.builds(), 1, "{out}");
        }

        #[test]
        fn cmd_only_sync_exit_0_or_2_runs_dx_without_a_build() {
            let repo = source_repo("cmd-sync-exit");
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            std::fs::create_dir_all(repo.base.join("nops")).expect("nops dir");
            std::fs::write(
                repo.base.join("nops/powershell.cmd"),
                "@exit /b %STUB_PS_EXIT%\r\n",
            )
            .expect("powershell stub");
            let path = format!(
                "{0}\\nops;{0}\\stub;{1}",
                repo.base.display(),
                system32().display()
            );
            let name = hostname();
            for (ps, runs) in [
                ("0", true),
                ("2", true),
                ("1", false),
                ("3", false),
                ("9009", false),
                ("-1", false),
            ] {
                let (code, out) = run_with_path(&repo, path.clone(), ps);
                assert_eq!(repo.builds(), 1, "{ps}: {out}");
                if runs {
                    assert_eq!(code, Some(0), "{ps}: {out}");
                    assert!(out.contains(&name), "{ps}: {out}");
                } else {
                    assert_eq!(code, Some(1), "{ps}: {out}");
                    assert!(
                        out.contains("powershell is needed to rebuild dx"),
                        "{ps}: {out}"
                    );
                    assert!(!out.contains(&name), "{ps}: {out}");
                }
            }
        }

        #[test]
        fn cmd_a_slot_release_runs_the_slot_dx_when_the_inputs_query_fails() {
            let repo = source_repo("dx-launcher-cmd-slot-release-");
            let slot = repo.base.join("slot");
            checkout(&slot);
            std::fs::write(repo.base.join("query-fails"), "").expect("flag");
            let args = ["worktree", "release", "--force"];
            let direct = Command::new(system_exe("hostname.exe"))
                .args(args)
                .output()
                .expect("hostname runs");
            assert_ne!(direct.status.code(), Some(0), "hostname rejects arguments");
            let (code, out) = repo.run_in(&slot, &args);
            assert_eq!(code, direct.status.code(), "{out}");
            assert!(out.contains("running the fresh dx anyway"), "{out}");
            assert_eq!(repo.builds(), 1, "only the slot dx is built");
            assert!(!state(&repo.root()).exists());
        }

        #[test]
        fn cmd_a_main_checkout_builds_dx_whatever_its_git_holds() {
            for (entry, text) in super::MAIN_CHECKOUT_LAYOUTS {
                let repo = source_repo("dx-launcher-cmd-main-");
                super::lay_out_git(&repo.root(), entry, text);
                let out = repo
                    .command(&[], &repo.base.join("calls"))
                    .output()
                    .expect("launcher runs");
                let err = String::from_utf8_lossy(&out.stderr);
                let case = format!("{entry} {text:?}: {err}");
                assert_eq!(out.status.code(), Some(0), "{case}");
                assert_eq!(repo.builds(), 1, "{case}");
            }
        }

        #[test]
        fn cmd_a_hook_runs_the_copy() {
            let repo = source_repo("dx-launcher-cmd-hook-copy-");
            let root = repo.root();
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            std::fs::remove_file(root.join("bazel-bin/cli/cli/dx.exe")).expect("drop dx");
            let args = ["worktree", "hook", "guard"];
            let direct = Command::new(system_exe("hostname.exe"))
                .args(args)
                .output()
                .expect("hostname runs");
            let (code, out) = repo.run(&args);
            assert_eq!(code, direct.status.code(), "{out}");
            assert!(!out.contains("dx: building"), "{out}");
            assert_eq!(repo.builds(), 1, "a hook runs the copy without Bazel");
            assert!(!root.join("bazel-bin/cli/cli/dx.exe").exists());
        }

        #[test]
        fn cmd_the_git_hook_never_runs_a_built_dx() {
            let repo = source_repo("dx-launcher-cmd-git-hook-");
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            let (code, out) = repo.run(&["worktree", "hook", "git", "committed"]);
            assert_eq!(
                code,
                Some(0),
                "the stub dx exits non-zero on any argument: {out}"
            );
            assert_eq!(repo.builds(), 1, "{out}");
        }

        #[test]
        fn cmd_worktree_add_and_release_skip_the_rebuild() {
            let repo = source_repo("dx-launcher-cmd-fast-");
            let root = repo.root();
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            touch_preset(&root);
            let rejects = |args: &[&str]| {
                Command::new(system_exe("hostname.exe"))
                    .args(args)
                    .output()
                    .expect("hostname runs")
                    .status
                    .code()
            };
            for sub in ["add", "release"] {
                let args = ["worktree", sub, "x"];
                let (code, out) = repo.run(&args);
                assert_eq!(code, rejects(&args), "{out}");
                assert!(!out.contains("dx: building"), "{out}");
                assert_eq!(
                    repo.builds(),
                    1,
                    "worktree {sub} runs the copy without Bazel"
                );
            }
            let (code, out) = repo.run(&["status"]);
            assert_eq!(code, rejects(&["status"]), "{out}");
            assert_eq!(repo.builds(), 2, "a plain run still rebuilds");
        }

        #[test]
        fn cmd_the_copy_follows_a_dx_rebuilt_outside_the_launcher() {
            let repo = source_repo("dx-launcher-cmd-follow-");
            let root = repo.root();
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            let bin = root.join("bazel-bin/cli/cli/dx.exe");
            let copy = state(&root).join("dx.exe");
            std::fs::copy(system_exe("whoami.exe"), &bin).expect("rebuild dx");
            let len = |path: &Path| std::fs::metadata(path).expect("metadata").len();
            assert_ne!(len(&copy), len(&bin));
            let direct = Command::new(system_exe("whoami.exe"))
                .output()
                .expect("whoami runs");
            assert!(!direct.stdout.is_empty());
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            assert!(
                out.contains(String::from_utf8_lossy(&direct.stdout).trim()),
                "{out}"
            );
            assert_eq!(len(&copy), len(&bin));
            assert_eq!(
                repo.builds(),
                1,
                "a newer bazel-bin dx is copied without Bazel"
            );
            repo.assert_state(&["built", "dx.exe", "inputs"], &[]);
        }

        #[test]
        fn cmd_launcher_uses_the_disk_cache_dx_picks() {
            let repo = source_repo("dx-launcher-cmd-disk-cache-");
            let profile = repo.base.join("home");
            std::fs::create_dir_all(&profile).expect("profile");
            let local = repo.base.join("local");
            let data = repo.base.join("programdata");
            std::fs::create_dir_all(&data).expect("programdata");
            let xdg = repo.base.join("xdg cache");
            let args = repo.base.join("args");
            let xdg_value = xdg.to_string_lossy().into_owned();
            let in_local = local.join("dx").join("disk-cache");
            let in_xdg = xdg.join("dx").join("disk-cache");
            for rc in RC_CASES {
                let expected = match rc.expect {
                    Expect::Default => Some(&in_local),
                    Expect::Xdg => Some(&in_xdg),
                    Expect::Unset => None,
                };
                let policy = run_cmd_disk_cache_case(&repo, rc, &xdg_value, &args);
                assert_eq!(
                    policy.disk_cache,
                    expected.map(|path| path.to_string_lossy().into_owned()),
                    "{}",
                    rc.name
                );
                assert_cmd_disk_cache_argv(&args, rc, &policy, expected.is_some());
            }
        }

        fn run_cmd_disk_cache_case(
            repo: &SourceRepo,
            rc: &RcCase,
            xdg_value: &str,
            args: &Path,
        ) -> BazelRcPolicy {
            let root = repo.root();
            let profile = repo.base.join("home");
            let local = repo.base.join("local");
            let data = repo.base.join("programdata");
            let mut paths = vec![
                profile.join(".bazelrc"),
                root.join(".bazelrc"),
                data.join("bazel.bazelrc"),
            ];
            paths.extend(rc_names().iter().map(|extra| root.join(extra)));
            for path in &paths {
                let _: std::io::Result<()> = std::fs::remove_file(path);
            }
            for &(slot, text) in rc.files {
                let path = match slot {
                    Rc::Workspace => root.join(".bazelrc"),
                    Rc::Home => profile.join(".bazelrc"),
                    Rc::Extra(extra) => root.join(extra),
                    Rc::System => data.join("bazel.bazelrc"),
                };
                std::fs::write(path, text.replace('\n', "\r\n")).expect("rc file");
            }
            let _: std::io::Result<()> = std::fs::remove_dir_all(state(&root));
            let _: std::io::Result<()> = std::fs::remove_file(args);
            let mut vars: Vec<(String, String)> = vec![
                (
                    "USERPROFILE".to_owned(),
                    profile.to_string_lossy().into_owned(),
                ),
                (
                    "LOCALAPPDATA".to_owned(),
                    local.to_string_lossy().into_owned(),
                ),
                (
                    "ProgramData".to_owned(),
                    data.to_string_lossy().into_owned(),
                ),
            ];
            vars.extend(
                rc.env
                    .iter()
                    .map(|entry| (entry.0.to_owned(), entry.1.replace("{xdg}", xdg_value))),
            );
            let mut cmd = repo.command(&[], &repo.base.join("calls"));
            cmd.env_remove("CI")
                .env_remove("BAZEL_TEST")
                .env_remove("HOME")
                .env_remove("XDG_CACHE_HOME")
                .env("STUB_ARGS", args);
            for entry in &vars {
                cmd.env(&entry.0, &entry.1);
            }
            let out = cmd.output().expect("launcher runs");
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(out.status.code(), Some(0), "{}: {text}", rc.name);
            let lookup: std::collections::HashMap<String, String> = vars.into_iter().collect();
            BazelRcPolicy::from_env(&|key| lookup.get(key).cloned(), &root, &|path| {
                std::fs::read_to_string(path).ok()
            })
        }

        fn assert_cmd_disk_cache_argv(
            args: &Path,
            rc: &RcCase,
            policy: &BazelRcPolicy,
            cache_on: bool,
        ) {
            let name = rc.name;
            let flags: Vec<String> = policy_flags(policy)
                .into_iter()
                .map(|flag| match flag.strip_prefix("--disk_cache=") {
                    Some(path) => format!("\"--disk_cache={}\"", path.replace('/', "\\")),
                    None => flag,
                })
                .collect();
            let logged = std::fs::read_to_string(args).expect("bazel argv");
            let build = logged
                .lines()
                .find(|line| line.starts_with("build ") || line.contains(" build "))
                .expect("build argv")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let query = logged
                .lines()
                .find(|line| line.starts_with("query ") || line.contains(" query "))
                .expect("query argv");
            let cquery = logged
                .lines()
                .find(|line| line.starts_with("cquery ") || line.contains(" cquery "))
                .expect("cquery argv");
            let build_at = build.find("build ").expect("build verb");
            for flag in &flags {
                let at = build.find(flag.as_str());
                assert!(
                    at.is_some_and(|at| at > build_at),
                    "{name}: {flag}: {logged}"
                );
            }
            let bounded = build.contains("--experimental_disk_cache_gc_max_size=");
            assert_eq!(bounded, cache_on && !rc.rc_gc, "{name}: {logged}");
            for call in [cquery, query] {
                assert!(!call.contains("disk_cache"), "{name}: {logged}");
            }
        }

        fn calls_of<'a>(logged: &'a str, verb: &str) -> Vec<Vec<&'a str>> {
            logged
                .lines()
                .map(|line| line.split_whitespace().collect())
                .filter(|call: &Vec<&str>| call.contains(&verb))
                .collect()
        }

        fn position(call: &[&str], flag: &str) -> usize {
            call.iter()
                .position(|arg| *arg == flag)
                .unwrap_or_else(|| panic!("{flag} missing: {call:?}"))
        }

        fn assert_user_flags_between(
            call: &[&str],
            user: &[&str],
            defaults: &[&str],
            forced: &[&str],
        ) {
            let at: Vec<usize> = user.iter().map(|file| position(call, file)).collect();
            let (first, last) = (at.iter().min().unwrap(), at.iter().max().unwrap());
            for flag in defaults {
                assert!(position(call, flag) < *first, "{flag}: {call:?}");
            }
            for flag in forced {
                assert!(*last < position(call, flag), "{flag}: {call:?}");
            }
        }

        fn build_defaults<'a>(call: &[&'a str]) -> Vec<&'a str> {
            let mut defaults = vec!["--curses=no", "--ui_event_filters=-info"];
            defaults.extend(call.iter().filter(|arg| arg.starts_with("\"--disk_cache=")));
            defaults
        }

        #[test]
        fn cmd_launcher_appends_dx_launcher_bazel_flags() {
            let repo = source_repo("dx-launcher-cmd-flags-");
            let args = repo.base.join("args");
            let flags = ["--config=bb-ro", "--ui_event_filters=+info"];
            let mut cmd = repo.command(&[], &repo.base.join("calls"));
            cmd.env("STUB_ARGS", &args)
                .env("DX_LAUNCHER_BAZEL_FLAGS", flags.join(" "));
            let out = cmd.output().expect("launcher runs");
            assert_eq!(
                out.status.code(),
                Some(0),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let logged = std::fs::read_to_string(&args).expect("bazel argv");
            let builds = calls_of(&logged, "build");
            assert!(!builds.is_empty(), "{logged}");
            for call in &builds {
                assert_user_flags_between(call, &flags, &build_defaults(call), &["//cli/cli:dx"]);
            }
            let cqueries = calls_of(&logged, "cquery");
            assert!(!cqueries.is_empty(), "{logged}");
            for call in &cqueries {
                assert_user_flags_between(
                    call,
                    &flags,
                    &["--ui_event_filters=-info"],
                    &["--track_incremental_state", "--keep_state_after_build"],
                );
            }
            let queries = calls_of(&logged, "query");
            assert!(!queries.is_empty(), "{logged}");
            for call in &queries {
                assert!(
                    !call.iter().any(|arg| flags.contains(arg)),
                    "build-only flags reach the inputs query: {call:?}"
                );
            }
        }

        #[test]
        fn cmd_launcher_inputs_query_gets_only_repository_flags_with_their_values() {
            let cases: [(&str, &str, &[&str]); 3] = [
                ("split value", "--repo_env A=1 --jobs=4", &[]),
                (
                    "joined value",
                    "--repo_env=A=1 --jobs=4",
                    &["--repo_env=A=1"],
                ),
                (
                    "boolean forms",
                    "--norepository_disable_download --ignore_dev_dependency --lockfile_mode=error",
                    &[
                        "--norepository_disable_download",
                        "--ignore_dev_dependency",
                        "--lockfile_mode=error",
                    ],
                ),
            ];
            for (name, flags, want) in cases {
                let repo = source_repo("dx-launcher-cmd-repo-flags-");
                let args = repo.base.join("args");
                let mut cmd = repo.command(&[], &repo.base.join("calls"));
                cmd.env_remove("BAZEL_TEST")
                    .env("STUB_ARGS", &args)
                    .env("DX_LAUNCHER_BAZEL_FLAGS", flags);
                let out = cmd.output().expect("launcher runs");
                assert_eq!(
                    out.status.code(),
                    Some(0),
                    "{name}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let logged = std::fs::read_to_string(&args).expect("bazel argv");
                let query: Vec<&str> = logged
                    .lines()
                    .find(|line| line.contains("--query_file="))
                    .unwrap_or_else(|| panic!("{name}: no inputs query: {logged}"))
                    .split_whitespace()
                    .filter(|arg| {
                        arg.starts_with("--")
                            && !arg.starts_with("--query_file=")
                            && !arg.starts_with("--noshow_progress")
                            && !arg.starts_with("--ui_event_filters")
                    })
                    .collect();
                for flag in want {
                    assert!(query.contains(flag), "{name}: {flag} missing: {logged}");
                }
                for flag in ["--jobs=4", "--repo_env"] {
                    assert!(
                        want.iter().any(|w| w.starts_with(flag)) || !query.contains(&flag),
                        "{name}: {flag} reached the query: {logged}"
                    );
                }
            }
        }

        #[test]
        fn cmd_launcher_reads_rc_and_cache_from_home_not_userprofile() {
            let repo = source_repo("dx-launcher-cmd-home-profile-");
            let root = repo.root();
            let home = repo.base.join("home");
            let profile = repo.base.join("profile");
            let local = repo.base.join("local");
            let data = repo.base.join("programdata");
            for dir in [&home, &profile, &local, &data] {
                std::fs::create_dir_all(dir).expect("dir");
            }
            let args = repo.base.join("args");
            let in_home = home.join(".cache").join("dx").join("disk-cache");
            let cases: [(&str, Option<&str>, Option<&str>, Option<&std::path::Path>); 2] = [
                (
                    "rc under USERPROFILE is ignored",
                    None,
                    Some("build --disk_cache=/from-userprofile\n"),
                    Some(&in_home),
                ),
                (
                    "rc under HOME is read",
                    Some("build --disk_cache=/from-home\n"),
                    None,
                    None,
                ),
            ];
            for (name, home_rc, profile_rc, expected) in cases {
                for path in [
                    home.join(".bazelrc"),
                    profile.join(".bazelrc"),
                    root.join(".bazelrc"),
                    data.join("bazel.bazelrc"),
                ] {
                    let _: std::io::Result<()> = std::fs::remove_file(path);
                }
                let _: std::io::Result<()> = std::fs::remove_dir_all(state(&root));
                let _: std::io::Result<()> = std::fs::remove_file(&args);
                if let Some(text) = home_rc {
                    std::fs::write(home.join(".bazelrc"), text.replace('\n', "\r\n"))
                        .expect("home rc");
                }
                if let Some(text) = profile_rc {
                    std::fs::write(profile.join(".bazelrc"), text.replace('\n', "\r\n"))
                        .expect("profile rc");
                }
                let vars = [
                    ("HOME", home.to_string_lossy().into_owned()),
                    ("USERPROFILE", profile.to_string_lossy().into_owned()),
                    ("LOCALAPPDATA", local.to_string_lossy().into_owned()),
                    ("ProgramData", data.to_string_lossy().into_owned()),
                ];
                let mut cmd = repo.command(&[], &repo.base.join("calls"));
                cmd.env_remove("CI")
                    .env_remove("BAZEL_TEST")
                    .env_remove("XDG_CACHE_HOME")
                    .env("STUB_ARGS", &args);
                for entry in &vars {
                    cmd.env(entry.0, &entry.1);
                }
                let out = cmd.output().expect("launcher runs");
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                assert_eq!(out.status.code(), Some(0), "{name}: {text}");
                let lookup: std::collections::HashMap<String, String> = vars
                    .iter()
                    .map(|entry| (entry.0.to_owned(), entry.1.clone()))
                    .collect();
                let policy =
                    BazelRcPolicy::from_env(&|key| lookup.get(key).cloned(), &root, &|path| {
                        std::fs::read_to_string(path).ok()
                    });
                let disk_cache = expected.map(|path| path.to_string_lossy().into_owned());
                assert_eq!(policy.disk_cache, disk_cache, "{name}");
                assert_home_rc_argv(&args, name, &policy, disk_cache.is_some());
            }
        }

        fn assert_home_rc_argv(args: &Path, name: &str, policy: &BazelRcPolicy, cache_on: bool) {
            let flags: Vec<String> = policy_flags(policy)
                .into_iter()
                .map(|flag| match flag.strip_prefix("--disk_cache=") {
                    Some(path) => format!("\"--disk_cache={}\"", path.replace('/', "\\")),
                    None => flag,
                })
                .collect();
            let logged = std::fs::read_to_string(args).expect("bazel argv");
            let build = logged
                .lines()
                .find(|line| line.starts_with("build ") || line.contains(" build "))
                .expect("build argv")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let build_at = build.find("build ").expect("build verb");
            for flag in &flags {
                let at = build.find(flag.as_str());
                assert!(
                    at.is_some_and(|at| at > build_at),
                    "{name}: {flag}: {logged}"
                );
            }
            let bounded = build.contains("--experimental_disk_cache_gc_max_size=");
            assert_eq!(bounded, cache_on, "{name}: {logged}");
        }

        #[test]
        fn cmd_launcher_runs_the_previous_dx_when_dx_does_not_build() {
            let repo = source_repo("dx-launcher-cmd-fallback-");
            let root = repo.root();
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            assert!(
                first_out.contains("dx: building //cli/cli:dx"),
                "{first_out}"
            );
            assert!(state(&root).join("dx.exe").exists());
            std::fs::write(
            repo.base.join("stub/bazel.cmd"),
            "@echo off\r\nset \"OP=%3\"\r\nif \"%1\"==\"build\" set \"OP=build\"\r\necho %OP%>>\"%STUB_LOG%\"\r\nif \"%OP%\"==\"build\" (\r\n  del /q bazel-bin\\cli\\cli\\dx.exe\r\n  exit /b 1\r\n)\r\nexit /b 0\r\n",
        )
        .expect("failing bazel stub");
            let preset = std::fs::File::options()
                .write(true)
                .open(root.join(".dx/bazelrc"))
                .expect("open preset");
            preset
                .set_modified(std::time::SystemTime::now() + core::time::Duration::from_secs(3600))
                .expect("touch preset");
            drop(preset);
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            assert!(out.contains("dx: building //cli/cli:dx"), "{out}");
            assert!(
                out.contains("dx: //cli/cli:dx does not build; running the previous dx"),
                "{out}"
            );
            assert!(!out.contains("bazel run @rules_dx"), "{out}");
            assert!(!root.join("bazel-bin/cli/cli/dx.exe").exists());
            assert_eq!(repo.builds(), 2);
            repo.assert_state(&["built", "dx.exe", "inputs"], &[]);
            let (third_code, third_out) = repo.run(&[]);
            assert_eq!(third_code, Some(0), "{third_out}");
            assert_eq!(repo.builds(), 3, "a failed build is tried again");
        }

        #[test]
        fn cmd_launcher_tags_its_state_as_a_cache() {
            let repo = source_repo("dx-launcher-cmd-tag-");
            let root = repo.root();
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            let tag = state(&root).join("CACHEDIR.TAG");
            let text = std::fs::read_to_string(&tag).expect("tag");
            assert!(
                text.starts_with("Signature: 8a477f597d28d172789f06886806bc55"),
                "{text}"
            );
        }

        #[test]
        fn cmd_launcher_seeds_the_previous_dx_when_dx_is_up_to_date() {
            let repo = source_repo("dx-launcher-cmd-seed-");
            let root = repo.root();
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            std::fs::remove_file(state(&root).join("dx.exe")).expect("remove the copy");
            let (second_code, second_out) = repo.run(&[]);
            assert_eq!(second_code, Some(0), "{second_out}");
            assert_eq!(repo.builds(), 1, "seeding the copy does not rebuild");
            repo.assert_state(&["built", "dx.exe", "inputs"], &[]);
            std::fs::write(
            repo.base.join("stub/bazel.cmd"),
            "@echo off\r\nset \"OP=%3\"\r\nif \"%1\"==\"build\" set \"OP=build\"\r\necho %OP%>>\"%STUB_LOG%\"\r\nif \"%OP%\"==\"build\" (\r\n  del /q bazel-bin\\cli\\cli\\dx.exe\r\n  exit /b 1\r\n)\r\nexit /b 0\r\n",
        )
        .expect("failing bazel stub");
            let preset = std::fs::File::options()
                .write(true)
                .open(root.join(".dx/bazelrc"))
                .expect("open preset");
            preset
                .set_modified(std::time::SystemTime::now() + core::time::Duration::from_secs(3600))
                .expect("touch preset");
            drop(preset);
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            assert!(
                out.contains("dx: //cli/cli:dx does not build; running the previous dx"),
                "{out}"
            );
            assert_eq!(repo.builds(), 2);
        }

        #[test]
        fn cmd_an_empty_input_list_rebuilds() {
            let repo = source_repo("dx-launcher-cmd-empty-inputs-");
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            assert_eq!(repo.builds(), 1);
            std::fs::write(state(&repo.root()).join("inputs"), "").expect("truncate");
            let (code, out) = repo.run(&[]);
            assert_eq!(code, Some(0), "{out}");
            assert_eq!(repo.builds(), 2, "an empty input list rebuilds dx");
            repo.assert_inputs_filtered();
        }

        #[test]
        fn cmd_launcher_runs_the_fresh_dx_when_the_inputs_query_fails() {
            let repo = source_repo("dx-launcher-cmd-query-fails-");
            let flag = repo.base.join("query-fails");
            std::fs::write(&flag, "").expect("flag");
            let (first_code, first_out) = repo.run(&[]);
            assert_eq!(first_code, Some(0), "{first_out}");
            assert!(
                first_out.contains(
                    "dx: bazel query for the inputs of //cli/cli:dx failed; running the fresh dx anyway"
                ),
                "{first_out}"
            );
            assert_eq!(repo.builds(), 1);
            repo.assert_state(&["dx.exe"], &["built", "inputs"]);
            let (second_code, second_out) = repo.run(&[]);
            assert_eq!(second_code, Some(0), "{second_out}");
            assert_eq!(repo.builds(), 2, "still stale, so it rebuilds");
            repo.assert_state(&["dx.exe"], &["built", "inputs"]);
            std::fs::remove_file(&flag).expect("clear flag");
            let (third_code, third_out) = repo.run(&[]);
            assert_eq!(third_code, Some(0), "{third_out}");
            assert_eq!(repo.builds(), 3);
            repo.assert_inputs_filtered();
            let (fourth_code, fourth_out) = repo.run(&[]);
            assert_eq!(fourth_code, Some(0), "{fourth_out}");
            assert_eq!(repo.builds(), 3, "a recorded stamp skips Bazel");
        }

        fn sha256(file: &Path) -> String {
            let applets = dx_testing::env_files("DX_COREUTILS");
            let tool = applets
                .iter()
                .find(|candidate| {
                    candidate
                        .file_stem()
                        .is_some_and(|stem| stem == "sha256sum")
                })
                .expect("sha256sum applet");
            let out = Command::new(tool).arg(file).output().expect("sha256sum");
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.trim_start_matches('\\')
                .split(' ')
                .next()
                .expect("sum")
                .to_owned()
        }

        fn host_cpu() -> (&'static str, &'static str) {
            if cfg!(target_arch = "aarch64") {
                ("ARM64", "arm64")
            } else {
                ("AMD64", "x86_64")
            }
        }

        fn released_url() -> String {
            let (_, cpu) = host_cpu();
            format!(
                "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-windows-{cpu}\n"
            )
        }

        fn released(name: &str, pinned: bool) -> SourceRepo {
            let repo = source_repo(name);
            let served = repo.base.join("payload.exe");
            std::fs::copy(system_exe("hostname.exe"), &served).expect("payload");
            let sum = if pinned {
                sha256(&served)
            } else {
                "0".repeat(64)
            };
            std::fs::create_dir_all(repo.root().join("cli/prebuilt")).expect("prebuilt dir");
            std::fs::write(
            repo.root().join("cli/prebuilt/pins.bzl"),
            format!(
                "SCHEMA = 1\r\n\r\nDX_VERSION = \"1.2.3\"\r\n\r\nURL_TEMPLATE = \"https://github.com/devhusdk/rules_dx/releases/download/v{{version}}/{{asset}}\"\r\n\r\nPINS = {{\r\n    \"dx\": {{\r\n        \"windows_arm64\": \"{sum}\",\r\n        \"windows_x86_64\": \"{sum}\",\r\n    }},\r\n    \"launcher\": {{\r\n        \"windows_x86_64\": \"{zero}\",\r\n    }},\r\n}}\r\n",
                zero = "1".repeat(64)
            ),
        )
        .expect("pins");
            repo.fake_curl(&format!(
            "set \"OUT=\"\r\n:loop\r\nif \"%~1\"==\"\" goto done\r\nif \"%~1\"==\"-o\" set \"OUT=%~2\"\r\nset \"LAST=%~1\"\r\nshift\r\ngoto loop\r\n:done\r\necho %LAST%>>\"{}\"\r\ncopy /y \"{}\" \"%OUT%\" >nul\r\n",
            repo.base.join("fetches").display(),
            served.display()
        ));
            repo
        }

        impl SourceRepo {
            fn fake_curl(&self, body: &str) {
                std::fs::write(
                    self.base.join("stub/curl.cmd"),
                    format!("@echo off\r\n{body}"),
                )
                .expect("curl stub");
            }

            fn fetches(&self) -> String {
                std::fs::read_to_string(self.base.join("fetches"))
                    .unwrap_or_default()
                    .replace("\r\n", "\n")
            }

            fn run_released(&self) -> (Option<i32>, String) {
                let out = self
                    .command(&[], &self.base.join("calls"))
                    .env("HOME", self.base.join("home"))
                    .env("PROCESSOR_ARCHITECTURE", host_cpu().0)
                    .env_remove("XDG_CACHE_HOME")
                    .output()
                    .expect("launcher runs");
                (
                    out.status.code(),
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&out.stdout),
                        String::from_utf8_lossy(&out.stderr)
                    ),
                )
            }
        }

        #[test]
        fn cmd_a_release_checkout_runs_the_pinned_dx_without_building() {
            let repo = released("dx-launcher-cmd-prebuilt-", true);
            for _ in 0_i32..2_i32 {
                let (code, out) = repo.run_released();
                assert_eq!(code, Some(0), "{out}");
            }
            assert_eq!(repo.builds(), 0);
            assert_eq!(
                repo.fetches(),
                released_url(),
                "the second run reuses the fetched dx"
            );
            assert!(
                repo.base
                    .join("home/.cache/dx/prebuilt")
                    .join(sha256(&repo.base.join("payload.exe")))
                    .join("dx.exe")
                    .exists()
            );
        }

        #[test]
        fn cmd_a_release_checkout_builds_dx_when_the_download_does_not_match_its_pin() {
            let repo = released("dx-launcher-cmd-prebuilt-bad-", false);
            let (code, out) = repo.run_released();
            assert_eq!(code, Some(0), "{out}");
            assert!(
            out.contains(
                "dx: the released dx download does not match its sha256 in cli/prebuilt/pins.bzl"
            ),
            "{out}"
        );
            assert!(
                out.contains(
                    "dx: cannot fetch the released dx 1.2.3; building //cli/cli:dx instead"
                ),
                "{out}"
            );
            assert_eq!(repo.builds(), 1);
            let dir = repo
                .base
                .join("home/.cache/dx/prebuilt")
                .join("0".repeat(64));
            assert_eq!(std::fs::read_dir(dir).expect("prebuilt dir").count(), 0);
        }

        #[test]
        fn cmd_a_release_checkout_builds_dx_when_the_download_is_blocked() {
            let repo = released("dx-launcher-cmd-prebuilt-blocked-", true);
            repo.fake_curl("exit /b 22\r\n");
            let (code, out) = repo.run_released();
            assert_eq!(code, Some(0), "{out}");
            assert!(
                out.contains("dx: cannot fetch the released dx 1.2.3"),
                "{out}"
            );
            assert_eq!(repo.builds(), 1);
        }

        #[test]
        fn cmd_a_git_checkout_runs_the_pinned_dx_only_at_its_clean_release_tag() {
            let repo = released("dx-launcher-cmd-prebuilt-git-", true);
            std::fs::create_dir_all(repo.root().join(".git")).expect("git dir");
            let tag = repo.base.join("tag");
            let dirty = repo.base.join("dirty");
            std::fs::write(
            repo.base.join("stub/git.cmd"),
            format!(
                "@echo off\r\nif \"%5\"==\"config\" exit /b 1\r\nif \"%3\"==\"diff\" goto diff\r\nif \"%6\"==\"HEAD\" echo aaaa\r\nif \"%6\"==\"HEAD\" exit /b 0\r\ntype \"{}\"\r\nexit /b 0\r\n:diff\r\nif exist \"{}\" exit /b 1\r\nexit /b 0\r\n",
                tag.display(),
                dirty.display()
            ),
        )
        .expect("git stub");
            let run_ok = || {
                let (code, out) = repo.run_released();
                assert_eq!(code, Some(0), "{out}");
            };
            std::fs::write(&tag, "bbbb\r\n").expect("tag");
            run_ok();
            assert_eq!(repo.builds(), 1, "HEAD is not the release tag");
            std::fs::write(&tag, "aaaa\r\n").expect("tag");
            std::fs::write(&dirty, "").expect("dirty");
            run_ok();
            assert_eq!(repo.fetches(), "", "a tracked edit builds dx");
            std::fs::remove_file(&dirty).expect("clean");
            run_ok();
            assert_eq!(repo.fetches(), released_url());
        }

        #[test]
        fn cmd_a_checkout_with_unfilled_pins_builds_dx() {
            let repo = source_repo("dx-launcher-cmd-prebuilt-main-");
            std::fs::create_dir_all(repo.root().join("cli/prebuilt")).expect("prebuilt dir");
            std::fs::write(
            repo.root().join("cli/prebuilt/pins.bzl"),
            "SCHEMA = 1\r\n\r\nDX_VERSION = \"0.0.0\"\r\n\r\nURL_TEMPLATE = \"https://example.invalid/{asset}\"\r\n\r\nPINS = {}\r\n",
        )
        .expect("pins");
            repo.fake_curl("exit /b 22\r\n");
            let (code, out) = repo.run_released();
            assert_eq!(code, Some(0), "{out}");
            assert_eq!(repo.builds(), 1);
        }
    }
    use dx_path::state;
    use dx_testing::env_file;
    use std::fs;
    use std::path::{Path, PathBuf};

    use dx_process::rc::BazelRcPolicy;

    const REMOTE_CACHE_ON: &str = "common --config=bb-ro\n";

    const REMOTE_CACHE_CASES: &[(&[(&str, &str)], Option<&str>)] = &[
        (&[], None),
        (&[("BUILDBUDDY_API_KEY", "")], None),
        (&[("BUILDBUDDY_API_KEY", "k")], Some(REMOTE_CACHE_ON)),
        (
            &[("REMOTE_CACHE_HEADER", "x-buildbuddy-api-key=k")],
            Some(REMOTE_CACHE_ON),
        ),
        (&[("BUILDBUDDY_API_KEY", "k"), ("CI", "true")], None),
        (&[("BUILDBUDDY_API_KEY", "k"), ("CI", "1")], None),
    ];

    const MAIN_CHECKOUT_LAYOUTS: [(&str, Option<&str>); 4] = [
        ("objects", None),
        (
            "config",
            Some("[core]\n\tbare = false\n[dx]\n\tprimary = protected\n"),
        ),
        ("worktrees/1", None),
        ("config", None),
    ];

    const WS_USER: &str = "try-import %workspace%/user.bazelrc\n";

    const RC_CASES: &[RcCase] = &[
        case("no rc files", &[], &[], Expect::Default),
        case(
            "XDG_CACHE_HOME",
            &[("XDG_CACHE_HOME", "{xdg}")],
            &[],
            Expect::Xdg,
        ),
        case(
            "empty XDG_CACHE_HOME",
            &[("XDG_CACHE_HOME", "")],
            &[],
            Expect::Default,
        ),
        case(
            "relative XDG_CACHE_HOME",
            &[("XDG_CACHE_HOME", "rel")],
            &[],
            Expect::Default,
        ),
        case(
            "home rc",
            &[],
            &[(Rc::Home, "build --disk_cache=/x\n")],
            Expect::Unset,
        ),
        case(
            "try-import",
            &[],
            &[
                (Rc::Workspace, WS_USER),
                (Rc::Extra("user.bazelrc"), "common --nodisk_cache\n"),
            ],
            Expect::Unset,
        ),
        case(
            "comment",
            &[],
            &[(Rc::Home, "# build --disk_cache=/x\n")],
            Expect::Default,
        ),
        case(
            "quoted",
            &[],
            &[(Rc::Home, "build \"--disk_cache=/x\"\n")],
            Expect::Unset,
        ),
        case(
            "single-quoted",
            &[],
            &[(Rc::Home, "build '--disk_cache=/x'\n")],
            Expect::Unset,
        ),
        case(
            "split form",
            &[],
            &[(Rc::Home, "build --disk_cache /x\n")],
            Expect::Unset,
        ),
        case(
            "config line",
            &[],
            &[(Rc::Home, "build:cfg --disk_cache=/x\n")],
            Expect::Unset,
        ),
        case(
            "rc contents cache age",
            &[],
            &[(Rc::Home, "common --repo_contents_cache_gc_max_age=60d\n")],
            Expect::Default,
        ),
        case(
            "imported contents cache age with a disk cache",
            &[],
            &[
                (Rc::Workspace, WS_USER),
                (
                    Rc::Extra("user.bazelrc"),
                    "build --disk_cache=/x\ncommon --repo_contents_cache_gc_max_age=9d\n",
                ),
            ],
            Expect::Unset,
        ),
        RcCase {
            rc_gc: true,
            ..case(
                "rc gc bound",
                &[],
                &[(
                    Rc::Home,
                    "common --experimental_disk_cache_gc_max_size=40G\n",
                )],
                Expect::Default,
            )
        },
        RcCase {
            rc_gc: true,
            ..case(
                "imported gc bound",
                &[],
                &[
                    (Rc::Workspace, WS_USER),
                    (
                        Rc::Extra("user.bazelrc"),
                        "build:x \"--experimental_disk_cache_gc_max_age=3d\"\n",
                    ),
                ],
                Expect::Default,
            )
        },
        case(
            "longer gc flag",
            &[],
            &[(
                Rc::Home,
                "common --experimental_disk_cache_gc_max_size_x=1\n",
            )],
            Expect::Default,
        ),
        case(
            "import",
            &[],
            &[
                (Rc::Workspace, "import %workspace%/user.bazelrc\n"),
                (Rc::Extra("user.bazelrc"), "build --disk_cache=/x\n"),
            ],
            Expect::Unset,
        ),
        case(
            "relative import",
            &[],
            &[
                (Rc::Workspace, "import user.bazelrc\n"),
                (Rc::Extra("user.bazelrc"), "build --disk_cache=/x\n"),
            ],
            Expect::Unset,
        ),
        case(
            "quoted import",
            &[],
            &[
                (Rc::Workspace, "try-import \"%workspace%/user.bazelrc\"\n"),
                (Rc::Extra("user.bazelrc"), "build --disk_cache=/x\n"),
            ],
            Expect::Unset,
        ),
        case(
            "missing try-import",
            &[],
            &[(Rc::Workspace, "try-import %workspace%/missing.bazelrc\n")],
            Expect::Default,
        ),
        case(
            "nested import",
            &[],
            &[
                (Rc::Workspace, "import %workspace%/a.bazelrc\n"),
                (Rc::Extra("a.bazelrc"), "import %workspace%/b.bazelrc\n"),
                (Rc::Extra("b.bazelrc"), "build --disk_cache=/x\n"),
            ],
            Expect::Unset,
        ),
        case(
            "import cycle",
            &[],
            &[
                (Rc::Workspace, "import %workspace%/a.bazelrc\n"),
                (Rc::Extra("a.bazelrc"), "import %workspace%/b.bazelrc\n"),
                (Rc::Extra("b.bazelrc"), "import %workspace%/a.bazelrc\n"),
            ],
            Expect::Default,
        ),
        case("CI", &[("CI", "true")], &[], Expect::Unset),
        case("BAZEL_TEST", &[("BAZEL_TEST", "1")], &[], Expect::Unset),
        RcCase {
            ..case(
                "ProgramData rc",
                &[],
                &[(Rc::System, "build --disk_cache=C:\\x\n")],
                Expect::Unset,
            )
        },
        RcCase {
            rc_gc: true,
            ..case(
                "ProgramData gc bound",
                &[],
                &[(
                    Rc::System,
                    "common --experimental_disk_cache_gc_max_age=3d\n",
                )],
                Expect::Default,
            )
        },
    ];

    #[derive(Clone, Copy)]
    enum Rc {
        Extra(&'static str),
        Home,
        System,
        Workspace,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Expect {
        Default,
        Unset,
        Xdg,
    }

    struct RcCase {
        env: &'static [(&'static str, &'static str)],
        expect: Expect,
        files: &'static [(Rc, &'static str)],
        name: &'static str,
        rc_gc: bool,
    }

    fn state(root: &Path) -> PathBuf {
        state::launcher_dir(root)
    }

    fn remote_cache_rc(root: &Path) -> PathBuf {
        root.join(".dx/local/remote_cache.bazelrc")
    }

    fn remote_cache_text(root: &Path) -> Option<String> {
        fs::read_to_string(remote_cache_rc(root))
            .ok()
            .map(|text| text.replace("\r\n", "\n"))
    }

    fn bazelisk_accepts_patched_version(version: &str) -> bool {
        let Some((base, suffix)) = version.split_once('-') else {
            return false;
        };
        let parts: Vec<&str> = base.split('.').collect();
        parts.len() == 3
            && parts
                .iter()
                .all(|path| !path.is_empty() && path.bytes().all(|item| item.is_ascii_digit()))
            && !suffix.is_empty()
            && suffix
                .bytes()
                .all(|item| item.is_ascii_alphanumeric() || item == b'_')
    }

    #[test]
    fn the_bazel_pin_matches_the_pattern_bazelisk_accepts() {
        assert!(bazelisk_accepts_patched_version("9.4.0-dx6"));
        assert!(!bazelisk_accepts_patched_version("9.4.0-dx.1"));
        assert!(!bazelisk_accepts_patched_version("9.3-dx1"));
        let text = fs::read_to_string(env_file("DX_BAZELVERSION")).expect(".bazelversion");
        let pin = text.trim();
        let version = pin.rsplit_once('/').map_or(pin, |(_, version)| version);
        assert!(
            !version.contains('-') || bazelisk_accepts_patched_version(version),
            ".bazelversion pin {pin:?} would be rejected by Bazelisk: the version must match ^(\\d+\\.\\d+\\.\\d+)-([\\w\\d]+)$"
        );
    }

    fn lay_out_git(root: &Path, entry: &str, text: Option<&str>) {
        let path = root.join(".git").join(entry);
        match text {
            Some(contents) => {
                fs::create_dir_all(root.join(".git")).expect("git dir");
                fs::write(&path, contents)
            }
            None => fs::create_dir_all(&path),
        }
        .expect("git layout");
    }

    const fn case(
        name: &'static str,
        env: &'static [(&'static str, &'static str)],
        files: &'static [(Rc, &'static str)],
        expect: Expect,
    ) -> RcCase {
        RcCase {
            env,
            expect,
            files,
            name,
            rc_gc: false,
        }
    }

    fn rc_names() -> Vec<&'static str> {
        let mut names: Vec<&str> = RC_CASES
            .iter()
            .flat_map(|rc| rc.files.iter())
            .filter_map(|entry| match entry.0 {
                Rc::Extra(name) => Some(name),
                Rc::System | Rc::Workspace | Rc::Home => None,
            })
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn policy_flags(policy: &BazelRcPolicy) -> Vec<String> {
        policy
            .verb_options("build", None, &[])
            .into_iter()
            .filter(|flag| !flag.starts_with("--experimental_disk_cache_gc_idle_delay"))
            .collect()
    }
}
