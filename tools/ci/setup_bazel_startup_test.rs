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

    #[test]
    fn no_github_cache_holds_the_nested_repository_cache() {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        assert!(
            action
                .pointer("/inputs/persist-nested-repository-cache")
                .is_none(),
            "setup-bazel keeps a persist-nested-repository-cache input"
        );
        let steps = action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .expect("steps");
        for step in steps {
            let path = step
                .pointer("/with/path")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                !path.contains("dx-nested"),
                "a setup-bazel step caches {path}"
            );
        }
        let setup = ci_workflow::steps(".github/workflows/ci.yml", "check")
            .expect("check steps")
            .into_iter()
            .find(|step| {
                step.get("uses").and_then(Value::as_str) == Some("./.github/actions/setup-bazel")
            })
            .expect("setup-bazel step");
        assert!(
            setup
                .pointer("/with/persist-nested-repository-cache")
                .is_none()
        );
    }

    fn contrib_setup_input(input: &str) -> Option<Value> {
        let action =
            ci_workflow::document(".github/actions/setup-bazel/action.yml").expect("action parses");
        action
            .pointer("/runs/steps")
            .and_then(Value::as_array)
            .and_then(|steps| {
                steps.iter().find(|step| {
                    step.get("uses")
                        .and_then(Value::as_str)
                        .is_some_and(|uses| uses.starts_with("bazel-contrib/setup-bazel@"))
                })
            })
            .expect("the bazel-contrib/setup-bazel step")
            .pointer(&format!("/with/{input}"))
            .cloned()
    }

    #[test]
    fn no_github_cache_holds_the_repository_or_external_caches() {
        for input in ["repository-cache", "external-cache"] {
            assert_eq!(
                contrib_setup_input(input),
                Some(Value::Bool(false)),
                "{input}: downloads come from the remote repository contents cache, not the GitHub cache"
            );
        }
    }

    #[test]
    fn the_bazelisk_cache_stays_off() {
        assert_eq!(
            contrib_setup_input("bazelisk-cache"),
            Some(Value::Bool(false)),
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
    fn the_dx_build_reads_the_remote_cache_of_its_job() {
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, value) in ci_workflow::jobs_of(&document) {
                let builds_dx = ci_workflow::steps_of(value).iter().any(|step| {
                    step.pointer("/with/build-dx").and_then(Value::as_bool) == Some(true)
                });
                if !builds_dx {
                    continue;
                }
                // build_dx.sh runs inside setup-bazel, before any step of the
                // job can add the cache to user.bazelrc: without BAZEL_CONFIG
                // in its env it compiles dx cold, and the job's later
                // --config=ci commands discard that analysis.
                let config = value
                    .pointer("/env/BAZEL_CONFIG")
                    .or_else(|| document.pointer("/env/BAZEL_CONFIG"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert!(
                    config.contains("'--config=ci"),
                    "{path} {job} builds dx without BAZEL_CONFIG naming --config=ci: {config:?}"
                );
            }
        }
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
