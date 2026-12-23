#[cfg(test)]
mod tests {
    use dx_test_scratch::{TempDir, tempdir, write_file};
    use dx_testing::CommandExt as _;
    use std::process::{Command, Output};

    const BAZEL: &str = r#"base=shared
for argument in "$@"; do
  case "$argument" in
    --output_base=*) base=${argument#*=} ;;
  esac
  last=$argument
done
echo "base=$base config=${BAZEL_CONFIG-} args=${BB_ARGS-} key=${BUILDBUDDY_API_KEY-} $*" >> calls
case " $* " in
  *" info output_base "*) echo shared ;;
  *" clean --expunge "*) rm -rf cached ;;
  *" run "*)
    if [ -d "$base" ] || [ "$base" = shared ]; then from=cached; else from=built; fi
    cp -R "$from" "$last" ;;
esac
"#;

    fn build_twice(cached: &[(&str, &str)], built: &[(&str, &str)]) -> (TempDir, Output) {
        let dir = tempdir("prebuilt-build-twice");
        for (from, files) in [("cached", cached), ("built", built)] {
            for (name, text) in files {
                write_file(dir.path(), &format!("{from}/{name}"), text);
            }
        }
        dx_testing::shell_script(&dir.path().join("bin/bazel"), BAZEL);
        let done = Command::new("bash")
            .arg(dx_testing::env_file("DX_BUILD_TWICE"))
            .arg("out")
            .current_dir(dir.path())
            .env(
                "PATH",
                dx_testing::path_prepended([dir.path().join("bin").as_path()]),
            )
            .env("BAZEL_CONFIG", "--config=ci")
            .env("BB_ARGS", "--disk_cache=shared")
            .env("BUILDBUDDY_API_KEY", "key")
            .run_output()
            .expect("run build_twice.sh");
        (dir, done)
    }

    #[test]
    fn equal_files_are_staged_after_a_build_that_can_read_no_cache() {
        let files = [("dx-a", "a"), ("dx-a.SOURCE", "s")];
        let (dir, done) = build_twice(&files, &files);
        dx_testing::assert_success(&done);
        for (name, text) in files {
            assert_eq!(dx_testing::read(&dir.path().join("out").join(name)), text);
        }
        let calls = dx_testing::read(&dir.path().join("calls"));
        let runs: Vec<&str> = calls
            .lines()
            .filter(|call| call.contains(" run "))
            .collect();
        let &[first, second] = runs.as_slice() else {
            panic!("two builds: {calls}");
        };
        assert!(first.contains("--config=ci"), "{first}");
        assert!(
            second.starts_with("base=shared-second config= args= key= "),
            "{second}"
        );
        assert!(!second.contains("--config"), "{second}");
        for cache in [
            "--noexperimental_remote_repo_contents_cache",
            "--remote_cache=",
            "--remote_executor=",
            "--remote_downloader=",
            "--disk_cache=",
            "--repository_cache=",
            "--repo_contents_cache=",
        ] {
            assert!(second.split(' ').any(|word| word == cache), "{second}");
        }
        let expunged = calls
            .find("clean --expunge")
            .expect("the first build is removed");
        assert!(expunged < calls.find(second).expect("the second build"));
    }

    #[test]
    fn a_first_build_with_other_files_stages_nothing() {
        for (cached, named) in [
            (&[("dx-a", "poisoned"), ("dx-b", "b")][..], "dx-a"),
            (&[("dx-a", "a")], "dx-b"),
            (&[("dx-a", "a"), ("dx-b", "b"), ("dx-c", "c")], "dx-c"),
        ] {
            let (dir, done) = build_twice(cached, &[("dx-a", "a"), ("dx-b", "b")]);
            dx_testing::assert_exit_code(&done, 1);
            let stdout = String::from_utf8_lossy(&done.stdout);
            assert!(stdout.contains(named), "{stdout}");
            assert!(!dir.path().join("out").exists());
        }
    }
}
