#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::process::{Command, Output};

    const BAZEL: &str = r#"base=$PWD/root/first
cached=yes
for argument; do
  case "$argument" in
    --output_base=*) base=${argument#*=} ;;
    --disk_cache=) cached=no ;;
  esac
done
echo "base=$base config=${BAZEL_CONFIG-} args=${BB_ARGS-} key=${BUILDBUDDY_API_KEY-} $*" >> calls
case " $* " in
  *" info install_base "*) echo "$PWD/root/install/hash" ;;
  *" clean --expunge "*) rm -rf "$base" ;;
  *" test "*) if [ -e failing ]; then exit 3; fi ;;
  *" run "*)
    mkdir -p "$argument" "$base" cache
    for recipe in recipes/*; do
      asset=${recipe##*/}
      if [ $cached = no ] || [ ! -e "cache/$asset" ]; then
        echo "$asset" >> built
        base=$base sh "$recipe" > "$argument/$asset"
        if [ $cached = yes ]; then cp "$argument/$asset" "cache/$asset"; fi
      else
        cp "cache/$asset" "$argument/$asset"
      fi
    done ;;
esac
"#;

    const SAME: (&str, &str) = ("recipes/dx-same", "echo same");

    fn build_twice(files: &[(&str, &str)]) -> (TempDir, Output) {
        let dir = tempdir("prebuilt-build-twice");
        for (path, text) in [("root/first/x", ""), ("built", "")].iter().chain(files) {
            write_file(dir.path(), path, text);
        }
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_BUILD_TWICE"))
            .arg(dir.path().join("out"))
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
            .env("BUILDBUDDY_API_KEY", "key")
            .run_output()
            .expect("run build_twice.sh");
        (dir, done)
    }

    #[test]
    fn each_recipe_is_built_twice_and_the_second_build_reads_no_cache() {
        let (dir, done) = build_twice(&[SAME, ("recipes/dx-tool", "echo tool")]);
        dx_testing::assert_success(&done);
        assert_eq!(
            dx_testing::read(&dir.path().join("built")),
            "dx-same\ndx-tool\n".repeat(2)
        );
        for (asset, text) in [("dx-same", "same\n"), ("dx-tool", "tool\n")] {
            assert_eq!(dx_testing::read(&dir.path().join("out").join(asset)), text);
        }
        let calls = dx_testing::read(&dir.path().join("calls"));
        let runs: Vec<&str> = calls
            .lines()
            .filter(|call| call.contains(" run "))
            .collect();
        let &[first, second] = runs.as_slice() else {
            panic!("two builds: {calls}");
        };
        assert!(first.contains(" --config=ci "), "{first}");
        assert!(second.contains(" config= args= key= "), "{second}");
        assert!(!second.contains("--config"), "{second}");
        for option in [
            "--nohome_rc",
            "--noexperimental_remote_repo_contents_cache",
            "--remote_cache=",
            "--remote_executor=",
            "--remote_downloader=",
            "--disk_cache=",
            "--repository_cache=",
            "--repo_contents_cache=",
        ] {
            assert!(second.split(' ').any(|word| word == option), "{second}");
        }
        assert!(!dir.path().join("root/first").exists());
    }

    #[test]
    fn a_recipe_whose_bytes_are_not_fixed_by_its_inputs_stages_nothing() {
        for recipe in [
            "od -An -N16 -tx1 /dev/urandom",
            "echo \"$base\"",
            "echo \"$HOME\"",
            "echo \"$USER\"",
            "echo \"$LANG\"",
            "echo \"$TZ\"",
        ] {
            let (dir, done) = build_twice(&[SAME, ("recipes/dx-other", recipe)]);
            assert_differs(&dir, &done, recipe);
        }
    }

    #[test]
    fn a_poisoned_cache_stages_nothing() {
        let (dir, done) = build_twice(&[
            SAME,
            ("recipes/dx-other", "echo tool"),
            ("cache/dx-other", "poison\n"),
        ]);
        assert_differs(&dir, &done, "poison");
    }

    fn assert_differs(dir: &TempDir, done: &Output, case: &str) {
        dx_testing::assert_exit_code(done, 1);
        let stdout = String::from_utf8_lossy(&done.stdout);
        assert!(stdout.contains("dx-other"), "{case}: {stdout}");
        assert!(!stdout.contains("dx-same"), "{case}: {stdout}");
        assert!(!dir.path().join("out").exists(), "{case}");
    }

    #[test]
    fn a_failing_recipe_test_builds_nothing() {
        let (dir, done) = build_twice(&[SAME, ("failing", "")]);
        dx_testing::assert_exit_code(&done, 3);
        assert_eq!(dx_testing::read(&dir.path().join("built")), "");
        assert!(!dir.path().join("out").exists());
    }
}
