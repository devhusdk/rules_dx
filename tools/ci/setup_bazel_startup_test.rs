#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use serde_json::Value;

    const HOSTS: [Host; 5] = [
        Host {
            os: "Linux",
            disk_root: "",
            d_drive: false,
            own_profile: false,
            user_root: None,
        },
        Host {
            os: "Linux",
            disk_root: "/mnt/dx",
            d_drive: false,
            own_profile: false,
            user_root: Some("startup --output_user_root=/mnt/dx/bazel"),
        },
        Host {
            os: "macOS",
            disk_root: "",
            d_drive: false,
            own_profile: false,
            user_root: None,
        },
        Host {
            os: "Windows",
            disk_root: "",
            d_drive: true,
            own_profile: true,
            user_root: Some("startup:windows --output_user_root=D:/bz"),
        },
        Host {
            os: "Windows",
            disk_root: "",
            d_drive: false,
            own_profile: false,
            user_root: Some("startup:windows --output_user_root=C:/bz"),
        },
    ];

    const ROOT_RC_STEP: &str = "Point Bazel at a repository cache and the shared nested cache root";
    const SETUP_BAZEL_RC: &str = "startup --output_base=/home/runner/.bazel\ncommon --color=yes";

    struct Host {
        d_drive: bool,
        disk_root: &'static str,
        os: &'static str,
        own_profile: bool,
        user_root: Option<&'static str>,
    }

    fn fake_cygpath(bin: &Path) {
        fs::create_dir_all(bin).expect("bin dir");
        dx_testing::executable_script(
            &bin.join("cygpath"),
            "#!/bin/sh\nshift\nprintf '%s\\n' \"$1\"\n",
        );
    }

    fn bash(work: &Path, script: &str, envs: &[(&str, &Path)], vars: &[(&str, &str)]) {
        let bin = work.join("bin");
        fake_cygpath(&bin);
        let mut command = Command::new("bash");
        let _: &mut Command = command
            .args(["-euo", "pipefail", "-c", script])
            .current_dir(work)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .envs(envs.iter().copied())
            .envs(vars.iter().copied());
        let done = command.run_output().expect("run bash");
        dx_testing::assert_success(&done);
    }

    fn expected_rc(user_root: Option<&str>) -> Vec<String> {
        let mut lines = vec!["common --color=yes".to_owned()];
        lines.extend(user_root.map(str::to_owned));
        lines.push("startup --experimental_remote_repo_contents_cache".to_owned());
        lines.push("startup --host_jvm_args=-Xmx4096m".to_owned());
        lines
    }

    #[test]
    fn the_home_rc_drops_the_shared_output_base_on_every_host() {
        let script = dx_testing::env_file("DX_SETUP_STARTUP_SH");
        for host in HOSTS {
            let scratch = dx_test_scratch::tempdir("setup_startup");
            let work = scratch.path();
            let home = work.join("home");
            let profile = if host.own_profile {
                work.join("profile")
            } else {
                home.clone()
            };
            let mounts = work.join("mounts");
            for dir in [&home, &profile, &mounts.join("c")] {
                fs::create_dir_all(dir).expect("dir");
            }
            if host.d_drive {
                fs::create_dir_all(mounts.join("d")).expect("drive");
            }
            for rc in [&home, &profile] {
                fs::write(rc.join(".bazelrc"), SETUP_BAZEL_RC).expect("home rc");
            }
            bash(
                work,
                &format!("bash '{}'", script.display()),
                &[
                    ("HOME", &home),
                    ("USERPROFILE", &profile),
                    ("DX_WINDOWS_MOUNTS", &mounts),
                ],
                &[
                    ("RUNNER_OS", host.os),
                    ("DISK_ROOT", host.disk_root),
                    ("REMOTE_REPO_CONTENTS_CACHE", "true"),
                    ("DX_BAZEL_HEAP", "4096m"),
                ],
            );
            for rc in [&home, &profile] {
                let text = fs::read_to_string(rc.join(".bazelrc")).expect("home rc");
                let lines: Vec<String> = text.lines().map(str::to_owned).collect();
                assert_eq!(
                    lines,
                    expected_rc(host.user_root),
                    "{} {}",
                    host.os,
                    rc.display()
                );
            }
        }
    }

    fn text(step: &Value, pointer: &str) -> String {
        step.pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("no string at {pointer}"))
            .to_owned()
    }

    fn assert_pinned(uses: &str) {
        let (_, pin) = uses.split_once('@').expect("pinned action");
        assert!(
            pin.len() == 40 && pin.chars().all(|ch| ch.is_ascii_hexdigit()),
            "{uses} is not pinned by SHA"
        );
    }

    #[test]
    fn every_run_restores_the_nested_repository_cache_and_never_saves_it_on_exit() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        let steps = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .expect("steps");
        let cache_steps: Vec<&Value> = steps
            .iter()
            .filter(|step| {
                step.pointer("/with/key")
                    .and_then(Value::as_str)
                    .is_some_and(|key| key.starts_with("dx-nested-repository-cache-"))
            })
            .collect();
        let [restore] = cache_steps.as_slice() else {
            panic!("one restore step, got {}", cache_steps.len());
        };
        let uses = text(restore, "/uses");
        assert!(uses.starts_with("actions/cache/restore@"), "{uses}");
        assert_pinned(&uses);
        let key = text(restore, "/with/key");
        for part in [
            "runner.os",
            "runner.arch",
            "hashFiles('**/MODULE.bazel.lock')",
        ] {
            assert!(key.contains(part), "{key} misses {part}");
        }
        let path = text(restore, "/with/path");
        for root in [
            "'/var/tmp/dx-nested/repository-cache'",
            "'D:/dx-nested/repository-cache'",
        ] {
            assert!(path.contains(root), "{path} misses {root}");
        }
        assert!(
            text(restore, "/with/restore-keys")
                .starts_with("dx-nested-repository-cache-${{ runner.os }}-${{ runner.arch }}-"),
            "restore-keys fallback per host"
        );
        let id = text(restore, "/id");
        for (output, field) in [
            ("nested-repository-cache-key", "cache-primary-key"),
            ("nested-repository-cache-hit", "cache-hit"),
        ] {
            assert_eq!(
                text(&action, &format!("/outputs/{output}/value")),
                format!("${{{{ steps.{id}.outputs.{field} }}}}"),
                "{output}"
            );
        }
    }

    #[test]
    fn a_failed_nightly_still_saves_a_new_nested_repository_cache_key() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        let restore_path = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .and_then(|steps| {
                steps.iter().find(|step| {
                    step.pointer("/with/key")
                        .and_then(Value::as_str)
                        .is_some_and(|key| key.starts_with("dx-nested-repository-cache-"))
                })
            })
            .map(|step| text(step, "/with/path"))
            .expect("the restore step");
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let position = |found: &dyn Fn(&Value) -> bool| {
            steps
                .iter()
                .position(found)
                .expect("the check job has the step")
        };
        let check = position(&|step| step.get("name").and_then(Value::as_str) == Some("dx check"));
        let save = position(&|step| {
            step.pointer("/with/key").and_then(Value::as_str)
                == Some("${{ steps.setup.outputs.nested-repository-cache-key }}")
        });
        assert!(save > check, "the save runs after dx check");
        let step = steps.get(save).expect("the save step");
        let uses = text(step, "/uses");
        assert!(uses.starts_with("actions/cache/save@"), "{uses}");
        assert_pinned(&uses);
        assert_eq!(text(step, "/with/path"), restore_path);
        let condition = text(step, "/if");
        assert!(
            condition.starts_with("${{ !cancelled() && "),
            "a failed dx check still saves: {condition}"
        );
        for part in [
            "github.event_name == 'schedule'",
            "steps.setup.outputs.nested-repository-cache-key != ''",
            "steps.setup.outputs.nested-repository-cache-hit != 'true'",
        ] {
            assert!(condition.contains(part), "{condition} misses {part}");
        }
    }

    #[test]
    fn the_check_job_persists_the_nested_repository_cache() {
        let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").expect("check steps");
        let setup = steps
            .iter()
            .find(|step| {
                step.get("uses").and_then(Value::as_str) == Some("./.github/actions/setup-bazel")
            })
            .expect("setup-bazel step");
        assert_eq!(
            setup
                .pointer("/with/persist-nested-repository-cache")
                .and_then(Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn the_bazelisk_cache_stays_off() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        let setup = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .and_then(|steps| {
                steps.iter().find(|step| {
                    step.get("uses")
                        .and_then(Value::as_str)
                        .is_some_and(|uses| uses.starts_with("bazel-contrib/setup-bazel@"))
                })
            })
            .expect("the bazel-contrib/setup-bazel step");
        assert_eq!(
            setup.pointer("/with/bazelisk-cache"),
            Some(&Value::Bool(false)),
            "the restored bazelisk cache is every Bazel version ever fetched, slower than downloading the pinned one"
        );
    }

    #[test]
    fn only_the_jobs_that_run_dx_build_it() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        assert_eq!(
            action
                .pointer("/inputs/build-dx/default")
                .and_then(Value::as_str),
            Some("false"),
            "a dx build costs minutes, so a job opts in"
        );
        let build = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .and_then(|steps| {
                steps.iter().find(|step| {
                    step.get("run")
                        .and_then(Value::as_str)
                        .is_some_and(|run| run.contains("build_dx.sh"))
                })
            })
            .expect("the dx build step");
        assert_eq!(
            build.get("if").and_then(Value::as_str),
            Some("${{ inputs.build-dx == 'true' }}")
        );
        let mut building = Vec::new();
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, value) in ci_workflow::jobs_of(&document) {
                let opts_in = ci_workflow::steps_of(value).iter().any(|step| {
                    step.get("uses").and_then(Value::as_str)
                        == Some("./.github/actions/setup-bazel")
                        && step.pointer("/with/build-dx").and_then(Value::as_bool) == Some(true)
                });
                if opts_in {
                    building.push(format!("{path} {job}"));
                }
            }
        }
        building.sort();
        assert_eq!(
            building,
            [
                ".github/workflows/ci.yml check",
                ".github/workflows/dx-update.yml update",
                ".github/workflows/lock-refresh.yml refresh",
            ],
            "only these jobs run dx from PATH; the rest run their tools through bazel"
        );
    }

    #[test]
    fn the_root_only_rc_sets_no_startup_option() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        let step = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .and_then(|steps| {
                steps
                    .iter()
                    .find(|step| step.get("name").and_then(Value::as_str) == Some(ROOT_RC_STEP))
            })
            .and_then(|step| step.get("run"))
            .and_then(Value::as_str)
            .expect("the root rc step");
        let windows = dx_testing::env_file("DX_SETUP_WINDOWS_SH");
        for (os, extra) in [("Linux", None), ("Windows", Some(&windows))] {
            let scratch = dx_test_scratch::tempdir("setup_root_rc");
            let work = scratch.path();
            let temp = work.join("temp");
            fs::create_dir_all(&temp).expect("temp");
            let script = extra.map_or_else(
                || step.replace("/var/tmp/dx-nested", "./dx-nested"),
                |path| format!("bash '{}'\n{step}", path.display()),
            );
            let github_env = work.join("github_env");
            bash(
                work,
                &script,
                &[
                    ("RUNNER_TEMP", &temp),
                    ("DX_WINDOWS_MOUNTS", &work.join("mounts")),
                    ("GITHUB_ENV", &github_env),
                    ("HOME", work),
                ],
                &[
                    ("RUNNER_OS", os),
                    ("DISK_ROOT", ""),
                    ("LOCAL_CACHE", "false"),
                ],
            );
            let watched = fs::read_to_string(&github_env).unwrap_or_default();
            if os == "Linux" {
                assert_eq!(
                    watched,
                    format!(
                        "DX_DISK_WATCH_PATHS={}/.cache/bazel {}/dx-repo-contents ./dx-nested\n",
                        work.display(),
                        temp.display()
                    )
                );
            } else {
                assert_eq!(watched, "", "{os}");
            }
            let rc = fs::read_to_string(work.join("user.bazelrc")).expect("user.bazelrc");
            let capped = rc
                .lines()
                .filter(|line| {
                    line.starts_with("common --repo_contents_cache_gc_max_size=")
                        || line.starts_with("common --experimental_disk_cache_gc_max_size=")
                })
                .count();
            assert_eq!(capped, if os == "Linux" { 2 } else { 0 }, "{os}: {rc}");
            let startup: Vec<&str> = rc
                .lines()
                .filter(|line| line.starts_with("startup"))
                .collect();
            assert!(
                startup.is_empty(),
                "{os}: user.bazelrc is read only by the repository root, so {startup:?} differs from every other workspace"
            );
        }
    }

    #[test]
    fn every_windows_bazel_call_uses_the_preinstalled_git_bash() {
        let script = dx_testing::env_file("DX_SETUP_WINDOWS_SH");
        let scratch = dx_test_scratch::tempdir("setup_windows_bash");
        let work = scratch.path();
        let mounts = work.join("mounts");
        let git = mounts
            .join("c")
            .join("Program Files")
            .join("Git")
            .join("cmd");
        fs::create_dir_all(&git).expect("git dir");
        fs::write(git.join("git.exe"), "").expect("git.exe");
        let github_env = work.join("github_env");
        bash(
            work,
            &format!("bash '{}'", script.display()),
            &[("DX_WINDOWS_MOUNTS", &mounts), ("GITHUB_ENV", &github_env)],
            &[],
        );
        assert_eq!(
            fs::read_to_string(&github_env).expect("github env"),
            "BAZEL_SH=C:/Program Files/Git/usr/bin/bash.exe\n"
        );
    }
}
