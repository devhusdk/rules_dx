#[cfg(test)]
mod tests {
    use dx_module_bazel::ModuleFile;
    use dx_testing::{CommandExt as _, shell_script, write};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const BAZEL: &str = r#"if [ -f MODULE.bazel ]; then
  cp MODULE.bazel "$(mktemp "$SEEN_MODULES/XXXXXX")"
else
  mkdir -p bazel-bin/cli/cli
  cp "$BUILT_DX" bazel-bin/cli/cli/dx
fi
"#;
    const ADB: &str = "echo 'greeting=Hello from Rust on Android!'\n";
    const FIXTURES: [&str; 5] = [
        "consumer_android/activity.c",
        "consumer_android/res/values/strings.xml",
        "consumer_android/src/lib.rs",
        "rust_starter/BUILD.bazel.fixture",
        "rust_starter/MODULE.bazel.fixture",
    ];

    fn rules_dx_path(module: &Path) -> Option<PathBuf> {
        let file = ModuleFile::parse(&dx_testing::read(module)).expect("MODULE.bazel parses");
        file.calls_named("local_path_override")
            .find(|call| call.str("module_name") == Some("rules_dx"))
            .and_then(|call| call.str("path"))
            .map(PathBuf::from)
    }

    #[test]
    fn bazel_starts_in_the_new_repo_only_when_it_uses_the_checkout() {
        let (_scratch, work) = dx_testing::canonical_tempdir("android-starter");
        let checkout = work.join("checkout");
        let temp = work.join("temp");
        let tools = work.join("bin");
        let seen = work.join("seen");
        for fixture in FIXTURES {
            write(&checkout.join("android/tests/fixtures").join(fixture), "");
        }
        for dir in [&temp.join("evidence"), &seen] {
            fs::create_dir_all(dir).expect("create the output directories");
        }
        shell_script(&tools.join("bazel"), BAZEL);
        shell_script(&tools.join("adb"), ADB);
        let mut command = Command::new("bash");
        let _configured = command
            .arg(dx_testing::env_file("DX_STARTER_SH"))
            .current_dir(&checkout);
        let done = dx_testing::hermetic_env(&mut command, &work.join("home"))
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .env("BUILT_DX", dx_testing::dx_binary())
            .env("RUNNER_TEMP", &temp)
            .env("SEEN_MODULES", &seen)
            .run_output()
            .expect("the starter script runs");
        dx_testing::assert_success(&done);
        let starts: Vec<Option<PathBuf>> = fs::read_dir(&seen)
            .expect("the seen modules are listed")
            .map(|entry| rules_dx_path(&entry.expect("a seen module").path()))
            .collect();
        assert!(!starts.is_empty(), "the script builds the new repo");
        assert!(
            starts.iter().all(|path| path.as_ref() == Some(&checkout)),
            "{starts:?}"
        );
    }
}
