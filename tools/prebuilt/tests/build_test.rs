#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    const BAZEL: &str = r#"base=$PWD/root/default
for argument; do
  case "$argument" in
    --output_base=*) base=${argument#*=} ;;
  esac
done
echo "$*" >> calls
case " $* " in
  *" info install_base "*) echo "$PWD/root/install/hash" ;;
  *" test "*) if [ -e failing ]; then exit 3; fi ;;
  *" run "*)
    mkdir -p "$argument"
    for recipe in recipes/*; do
      base=$base sh "$recipe" > "$argument/${recipe##*/}"
    done ;;
esac
"#;

    const UNCACHED: [&str; 7] = [
        "--noexperimental_remote_repo_contents_cache",
        "--remote_cache=",
        "--remote_executor=",
        "--remote_downloader=",
        "--disk_cache=",
        "--repository_cache=",
        "--repo_contents_cache=",
    ];

    fn build(dir: &TempDir, which: &str) -> Output {
        build_tools(dir, which, "")
    }

    fn build_tools(dir: &TempDir, which: &str, tools: &str) -> Output {
        Command::new("bash")
            .arg(dx_testing::env_file("DX_PREBUILT_BUILD"))
            .args([which, which])
            .current_dir(dir.path())
            .env(
                "PATH",
                dx_testing::path_prepended([dir.path().join("bin").as_path()]),
            )
            .env("HOME", dir.path())
            .env("USER", "someone")
            .env("LANG", "C.UTF-8")
            .env("TZ", "UTC")
            .env("BAZEL_CONFIG", "--config=ci")
            .env("BB_ARGS", "--disk_cache=shared")
            .env("TOOLS", tools)
            .run_output()
            .expect("run build.sh")
    }

    fn workspace(files: &[(&str, &str)]) -> TempDir {
        let dir = tempdir("prebuilt-build");
        std::fs::create_dir_all(dir.path().join("root")).expect("create");
        for (path, text) in files {
            write_file(dir.path(), path, text);
        }
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        dir
    }

    fn built_twice(recipe: &str) -> [String; 2] {
        let dir = workspace(&[("recipes/dx-tool", recipe)]);
        ["first", "second"].map(|which| {
            dx_testing::assert_success(&build(&dir, which));
            dx_testing::read(&dir.path().join(which).join("dx-tool"))
        })
    }

    #[test]
    fn a_recipe_whose_inputs_fix_its_bytes_builds_the_same_file_twice() {
        assert_eq!(built_twice("echo tool"), ["tool\n", "tool\n"]);
    }

    #[test]
    fn a_recipe_with_random_output_or_a_value_of_the_host_builds_two_files() {
        for recipe in [
            "od -An -N16 -tx1 /dev/urandom",
            "echo \"$base\"",
            "echo \"$HOME\"",
            "echo \"$USER\"",
            "echo \"$LANG\"",
            "echo \"$TZ\"",
        ] {
            let [first, second] = built_twice(recipe);
            assert_ne!(first, second, "{recipe}");
        }
    }

    #[test]
    fn no_build_reads_a_cache_and_only_the_first_runs_the_recipe_tests() {
        for (which, commands) in [
            ("first", vec![" test ", " run "]),
            ("second", vec![" run "]),
        ] {
            let dir = workspace(&[("recipes/dx-tool", "echo tool")]);
            dx_testing::assert_success(&build(&dir, which));
            let calls = dx_testing::read(&dir.path().join("calls"));
            let builds: Vec<&str> = calls
                .lines()
                .filter(|call| call.contains("//tools/prebuilt:"))
                .collect();
            assert_eq!(builds.len(), commands.len(), "{calls}");
            for (call, command) in builds.iter().zip(commands) {
                assert!(call.contains(command), "{call}");
                assert!(!call.contains("--config"), "{call}");
                assert!(!call.contains("shared"), "{call}");
                for option in UNCACHED {
                    assert!(call.split(' ').any(|word| word == option), "{call}");
                }
            }
        }
    }

    #[test]
    fn named_tools_narrow_the_staged_recipes_and_no_name_builds_all() {
        for (tools, expected) in [
            ("", None),
            (
                "pmd_patch, deadnix",
                Some("--//tools/prebuilt:tools=pmd_patch,deadnix"),
            ),
        ] {
            for which in ["first", "second"] {
                let dir = workspace(&[("recipes/dx-tool", "echo tool")]);
                dx_testing::assert_success(&build_tools(&dir, which, tools));
                let calls = dx_testing::read(&dir.path().join("calls"));
                let run = calls
                    .lines()
                    .find(|call| call.contains(" run "))
                    .expect("a run call");
                let flag = run
                    .split(' ')
                    .find(|word| word.starts_with("--//tools/prebuilt:tools="));
                assert_eq!(flag, expected, "{calls}");
            }
        }
    }

    #[test]
    fn a_failing_recipe_test_stages_nothing() {
        let dir = workspace(&[("recipes/dx-tool", "echo tool"), ("failing", "")]);
        dx_testing::assert_exit_code(&build(&dir, "first"), 3);
        assert!(!dir.path().join("first").exists());
    }

    fn compared(windows: &str) -> Output {
        let dir = tempdir("prebuilt-stdlib");
        for build in ["first", "second"] {
            for host in ["linux_x86_64", "windows_x86_64"] {
                let of_windows = if (build, host) == ("second", "windows_x86_64") {
                    windows
                } else {
                    "2"
                };
                for (target, digest) in [("linux_x86_64", "1"), ("windows_x86_64", of_windows)] {
                    write_file(
                        dir.path(),
                        &format!("stdlib-{build}-{host}/stdlib_bytecode_{target}.sha256"),
                        digest,
                    );
                }
            }
        }
        Command::new("bash")
            .arg(dx_testing::env_file("DX_PREBUILT_STDLIB"))
            .args(["compare", ".", r#"["linux_x86_64","windows_x86_64"]"#])
            .current_dir(dir.path())
            .run_output()
            .expect("run stdlib.sh")
    }

    #[test]
    fn standard_libraries_pass_only_when_every_host_compiled_the_same_bytes() {
        dx_testing::assert_success(&compared("2"));
        dx_testing::assert_exit_code(&compared("3"), 1);
    }

    #[test]
    fn staging_again_replaces_the_read_only_files_of_the_run_before() {
        let dir = tempdir("prebuilt-stage");
        let source = dir.path().join("runfiles/_main/dx-tool");
        let staged = dir.path().join("out/dx-tool");
        let kept = dir.path().join("kept");
        write_file(dir.path(), "runfiles/_main/dx-tool", "old");
        let stage = || {
            Command::new(dx_testing::env_file("DX_PREBUILT_STAGE"))
                .arg("out")
                .current_dir(dir.path())
                .env_remove("BUILD_WORKING_DIRECTORY")
                .env_remove("RUNFILES_MANIFEST_FILE")
                .env("RUNFILES_DIR", dir.path().join("runfiles"))
                .env("DX_PREBUILT_RECIPES", "_main/dx-tool")
                .run_output()
                .expect("run stage")
        };
        let read_only = |path: &Path| {
            let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(path, permissions).expect("make read-only");
        };
        read_only(&source);
        dx_testing::assert_success(&stage());
        std::fs::hard_link(&staged, &kept).expect("link");
        std::fs::remove_file(&source).expect("remove");
        write_file(dir.path(), "runfiles/_main/dx-tool", "new");
        read_only(&source);
        dx_testing::assert_success(&stage());
        assert_eq!(dx_testing::read(&staged), "new");
        assert_eq!(dx_testing::read(&kept), "old");
    }

    #[test]
    fn two_outputs_with_one_base_name_are_refused() {
        let dir = tempdir("prebuilt-stage-clash");
        let output = Command::new(dx_testing::env_file("DX_PREBUILT_STAGE"))
            .arg("out")
            .current_dir(dir.path())
            .env_remove("BUILD_WORKING_DIRECTORY")
            .env("RUNFILES_DIR", dir.path())
            .env("DX_PREBUILT_RECIPES", "_main/x/a _main/y/a")
            .run_output()
            .expect("run stage");
        dx_testing::assert_exit_code(&output, 1);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "stage: _main/y/a and _main/x/a both stage as a\n"
        );
        assert!(!dir.path().join("out/a").exists());
    }

    #[test]
    fn a_second_standard_library_build_replaces_the_digests() {
        let dir = workspace(&[]);
        dx_testing::shell_script(
            &dir.path().join("bin/bazel"),
            "case \"$*\" in\n*info*) echo \"$PWD/bin-dir\" ;;\nesac\n",
        );
        let digests = [
            "stdlib_bytecode_linux_x86_64.sha256",
            "stdlib_bytecode_windows_x86_64.sha256",
        ];
        let build = |text: &str| {
            for digest in digests {
                write_file(dir.path(), &format!("bin-dir/python/tests/{digest}"), text);
            }
            Command::new("bash")
                .arg(dx_testing::env_file("DX_PREBUILT_STDLIB"))
                .args(["build", "out"])
                .current_dir(dir.path())
                .env(
                    "PATH",
                    dx_testing::path_prepended([dir.path().join("bin").as_path()]),
                )
                .run_output()
                .expect("run stdlib.sh")
        };
        dx_testing::assert_success(&build("old"));
        for digest in digests {
            std::fs::hard_link(dir.path().join("out").join(digest), dir.path().join(digest))
                .expect("link");
        }
        dx_testing::assert_success(&build("new"));
        for digest in digests {
            assert_eq!(
                dx_testing::read(&dir.path().join("out").join(digest)),
                "new"
            );
            assert_eq!(dx_testing::read(&dir.path().join(digest)), "old");
        }
    }

    #[test]
    fn another_build_name_is_refused() {
        let dir = workspace(&[]);
        dx_testing::assert_exit_code(&build(&dir, "third"), 2);
        assert!(!dir.path().join("calls").exists());
    }
}
