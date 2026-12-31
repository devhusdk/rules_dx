#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    use serde_json::Value;

    const HOSTS: [Host; 5] = [
        Host {
            os: "Linux",
            chosen_root: "",
            own_profile: false,
            symlinks: "off",
            symlinks_rc: &[],
            user_root: None,
        },
        Host {
            os: "Linux",
            chosen_root: "/mnt/dx/bazel",
            own_profile: false,
            symlinks: "on",
            symlinks_rc: &[],
            user_root: Some("startup --output_user_root=/mnt/dx/bazel"),
        },
        Host {
            os: "macOS",
            chosen_root: "",
            own_profile: false,
            symlinks: "off",
            symlinks_rc: &[],
            user_root: None,
        },
        Host {
            os: "Windows",
            chosen_root: "D:/bz",
            own_profile: true,
            symlinks: "on",
            symlinks_rc: &["startup:windows --windows_enable_symlinks"],
            user_root: Some("startup:windows --output_user_root=D:/bz"),
        },
        Host {
            os: "Windows",
            chosen_root: "D:/bz",
            own_profile: true,
            symlinks: "off",
            symlinks_rc: SYMLINKS_OFF,
            user_root: Some("startup:windows --output_user_root=D:/bz"),
        },
    ];

    const SETUP_BAZEL_RC: &str = "startup --output_base=/home/runner/.bazel\ncommon --color=yes";

    const SYMLINKS_OFF: &[&str] = &[
        "startup:windows --nowindows_enable_symlinks",
        "build --test_env=DX_WINDOWS_SYMLINKS=off",
    ];

    struct Host {
        chosen_root: &'static str,
        os: &'static str,
        own_profile: bool,
        symlinks: &'static str,
        symlinks_rc: &'static [&'static str],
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
        dx_testing::assert_success(&bash_output(work, script, envs, vars));
    }

    fn bash_output(
        work: &Path,
        script: &str,
        envs: &[(&str, &Path)],
        vars: &[(&str, &str)],
    ) -> Output {
        let bin = work.join("bin");
        fake_cygpath(&bin);
        let mut command = dx_testing::script_command(&bin);
        let _: &mut Command = command
            .args(["-euo", "pipefail", "-c", script])
            .current_dir(work)
            .envs(envs.iter().copied())
            .envs(vars.iter().copied());
        command.run_output().expect("run bash")
    }

    fn expected_rc(host: &Host) -> Vec<String> {
        let mut lines = vec!["common --color=yes".to_owned()];
        lines.extend(host.user_root.map(str::to_owned));
        lines.extend(host.symlinks_rc.iter().map(|line| (*line).to_owned()));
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
            for dir in [&home, &profile] {
                fs::create_dir_all(dir).expect("dir");
            }
            for rc in [&home, &profile] {
                fs::write(rc.join(".bazelrc"), SETUP_BAZEL_RC).expect("home rc");
            }
            bash(
                work,
                &format!("bash '{}'", script.display()),
                &[("HOME", &home), ("USERPROFILE", &profile)],
                &[
                    ("RUNNER_OS", host.os),
                    ("USER_ROOT", host.chosen_root),
                    ("REMOTE_REPO_CONTENTS_CACHE", "true"),
                    ("DX_BAZEL_HEAP", "4096m"),
                    ("WINDOWS_SYMLINKS", host.symlinks),
                ],
            );
            for rc in [&home, &profile] {
                let text = fs::read_to_string(rc.join(".bazelrc")).expect("home rc");
                let lines: Vec<String> = text.lines().map(str::to_owned).collect();
                assert_eq!(lines, expected_rc(&host), "{} {}", host.os, rc.display());
            }
        }
    }

    #[test]
    fn an_unknown_symlink_mode_stops_the_setup() {
        let script = dx_testing::env_file("DX_SETUP_STARTUP_SH");
        let scratch = dx_test_scratch::tempdir("setup_symlinks");
        let work = scratch.path();
        let done = bash_output(
            work,
            &format!("bash '{}'", script.display()),
            &[("HOME", work), ("USERPROFILE", work)],
            &[
                ("RUNNER_OS", "Windows"),
                ("USER_ROOT", "D:/bz"),
                ("WINDOWS_SYMLINKS", "OFF"),
            ],
        );
        assert!(!done.status.success(), "{done:?}");
        assert!(!work.join(".bazelrc").exists());
    }

    fn builds_dx(step: &Value) -> bool {
        let uses = step.get("uses").and_then(Value::as_str).unwrap_or_default();
        if uses == "./.github/actions/setup-bazel" {
            return step.pointer("/with/build-dx").and_then(Value::as_bool) == Some(true);
        }
        uses.strip_prefix("./").is_some_and(|action| {
            action.starts_with(".github/actions/")
                && ci_workflow::document(&format!("{action}/action.yml"))
                    .expect("action parses")
                    .pointer("/runs")
                    .map(ci_workflow::steps_of)
                    .unwrap_or_default()
                    .iter()
                    .any(builds_dx)
        })
    }

    #[test]
    fn the_dx_build_reads_the_remote_cache_of_its_job() {
        for (path, document) in ci_workflow::all().expect("workflows parse") {
            for (job, value) in ci_workflow::jobs_of(&document) {
                if !ci_workflow::steps_of(value).iter().any(builds_dx) {
                    continue;
                }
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

    struct Roots {
        env: String,
        made: Vec<String>,
        output: BTreeMap<String, String>,
        rc: String,
    }

    fn choose_roots(work: &Path, os: &str, shared: bool, mnt_free: Option<u64>) -> Roots {
        choose_roots_on("", work, os, shared, mnt_free)
    }

    fn choose_roots_on(
        drive: &str,
        work: &Path,
        os: &str,
        shared: bool,
        mnt_free: Option<u64>,
    ) -> Roots {
        let bin = work.join("bin");
        fs::create_dir_all(&bin).expect("bin dir");
        let made = work.join("made");
        for (name, body) in [
            (
                "mkdir",
                format!("printf '%s\\n' \"$2\" >> '{}'", made.display()),
            ),
            (
                "mountpoint",
                format!("exit {}", u8::from(mnt_free.is_none())),
            ),
            (
                "df",
                format!(
                    "case \"$*\" in *' /mnt') echo {} ;; *) echo 20 ;; esac",
                    mnt_free.unwrap_or_default()
                ),
            ),
            (
                "sudo",
                "if [ \"$1\" = mkdir ]; then exec \"$@\"; fi".to_owned(),
            ),
        ] {
            dx_testing::executable_script(&bin.join(name), &format!("#!/bin/sh\n{body}\n"));
        }
        let [env, output] = ["github_env", "github_output"].map(|name| work.join(name));
        bash(
            work,
            &format!(
                "bash '{}'",
                dx_testing::env_file("DX_SETUP_ROOTS_SH").display()
            ),
            &[
                ("GITHUB_ENV", &env),
                ("GITHUB_OUTPUT", &output),
                ("HOME", Path::new("/home/runner")),
                ("RUNNER_TEMP", Path::new("/temp")),
            ],
            &[
                ("RUNNER_OS", os),
                ("DX_BAZEL_DRIVE", drive),
                (
                    "FREE_DISK",
                    if mnt_free.is_some() { "true" } else { "false" },
                ),
                ("LOCAL_CACHE", "false"),
                (
                    "LOCAL_REPO_CONTENTS_CACHE",
                    if shared { "true" } else { "false" },
                ),
            ],
        );
        Roots {
            env: fs::read_to_string(&env).unwrap_or_default(),
            made: fs::read_to_string(&made)
                .expect("made dirs")
                .lines()
                .map(str::to_owned)
                .collect(),
            output: fs::read_to_string(&output)
                .expect("step output")
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            rc: fs::read_to_string(work.join("user.bazelrc")).expect("user.bazelrc"),
        }
    }

    fn contents_cache(roots: &Roots) -> &str {
        roots
            .rc
            .lines()
            .find_map(|line| line.strip_prefix("common --repo_contents_cache="))
            .expect("the contents cache line")
    }

    #[test]
    fn the_windows_folders_share_one_drive() {
        for (named, used) in [("", "D:/"), ("V:", "V:/")] {
            let scratch = dx_test_scratch::tempdir("setup_one_drive");
            let roots = choose_roots_on(named, scratch.path(), "Windows", true, None);
            let tests = roots
                .rc
                .lines()
                .find_map(|line| line.strip_prefix("build:windows --test_env=DX_NESTED_SHARED="))
                .expect("the folder of nested tests");
            for path in [&roots.output["user-root"], contents_cache(&roots), tests] {
                assert!(path.starts_with(used), "{path}");
            }
            let drive = used.trim_end_matches('/');
            assert_eq!(
                roots.env,
                format!(
                    "DX_DISK_WATCH_PATHS={drive}/bz {} {tests}\nTEMP={drive}\\dx-temp\nTMP={drive}\\dx-temp\n",
                    contents_cache(&roots)
                )
            );
        }
    }

    #[test]
    fn linux_uses_the_second_disk_only_when_it_has_more_space() {
        for (mnt_free, used) in [(Some(70), true), (Some(10), false), (None, false)] {
            let scratch = dx_test_scratch::tempdir("setup_linux_disk");
            let roots = choose_roots(scratch.path(), "Linux", true, mnt_free);
            for path in [
                roots.output["user-root"].as_str(),
                roots.output["output-base"].as_str(),
                contents_cache(&roots),
            ] {
                assert_eq!(path.starts_with("/mnt/"), used, "{mnt_free:?}: {path:?}");
            }
        }
    }

    #[test]
    fn the_root_only_rc_sets_no_startup_option() {
        for (os, shared) in [
            ("Linux", true),
            ("Linux", false),
            ("macOS", true),
            ("Windows", true),
            ("Windows", false),
        ] {
            let scratch = dx_test_scratch::tempdir("setup_root_rc");
            let roots = choose_roots(scratch.path(), os, shared, None);
            let contents = contents_cache(&roots);
            assert_eq!(!contents.is_empty(), shared, "{os}");
            let nested = roots
                .rc
                .lines()
                .find_map(|line| line.strip_prefix("test --sandbox_writable_path="))
                .expect("the folder of nested tests");
            let used: Vec<&str> = [contents, nested]
                .into_iter()
                .filter(|path| !path.is_empty())
                .collect();
            let made: Vec<&str> = used
                .iter()
                .copied()
                .chain((os == "Windows").then_some("D:/dx-temp"))
                .collect();
            assert_eq!(roots.made, made, "{os}");
            assert!(
                roots
                    .rc
                    .lines()
                    .any(|line| line == format!("test --sandbox_writable_path={nested}")),
                "{os}: {}",
                roots.rc
            );
            assert_eq!(
                roots
                    .rc
                    .lines()
                    .any(|line| line == "test --sandbox_base=/dev/shm"),
                os == "Linux",
                "{os}: {}",
                roots.rc
            );
            let env = match os {
                "Linux" => format!(
                    "DX_DISK_WATCH_PATHS=/home/runner/.cache/bazel {}\n",
                    used.join(" ")
                ),
                "Windows" => format!(
                    "DX_DISK_WATCH_PATHS=D:/bz {}\nTEMP=D:\\dx-temp\nTMP=D:\\dx-temp\n",
                    used.join(" ")
                ),
                _ => String::new(),
            };
            assert_eq!(roots.env, env, "{os}");
            let startup: Vec<&str> = roots
                .rc
                .lines()
                .filter(|line| line.starts_with("startup"))
                .collect();
            assert!(
                startup.is_empty(),
                "{os}: user.bazelrc is read only by the repository root, so {startup:?} differs from every other workspace"
            );
        }
    }
}
