#[cfg(test)]
mod tests {
    use dx_module_bazel::ModuleFile;
    use dx_testing::{CommandExt as _, shell_script, write};
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    const BAZEL: &str = r#"if [ -f MODULE.bazel ]; then
  cp MODULE.bazel "$(mktemp "$SEEN_MODULES/XXXXXX")"
else
  mkdir -p bazel-bin/cli/cli
  cp "$DX_WRAPPER" bazel-bin/cli/cli/dx
fi
"#;
    const DX: &str = r#"if [ "$1" = generate ]; then
  exec bazel "$@"
fi
exec "$BUILT_DX" "$@"
"#;
    const PATCHES: &str = "//third_party/rules_dx:rules_dx.MODULE.bazel";
    const ADB: &str = "echo 'greeting=Hello from Rust on Android!'\n";
    const FIXTURES: [&str; 5] = [
        "consumer_android/activity.c",
        "consumer_android/res/values/strings.xml",
        "consumer_android/src/lib.rs",
        "rust_starter/BUILD.bazel.fixture",
        "rust_starter/MODULE.bazel.fixture",
    ];

    fn rules_dx_path(file: &ModuleFile) -> Option<PathBuf> {
        file.calls_named("local_path_override")
            .find(|call| call.str("module_name") == Some("rules_dx"))
            .and_then(|call| call.str("path"))
            .map(PathBuf::from)
    }

    fn has_patches(file: &ModuleFile) -> bool {
        file.calls_named("include")
            .filter_map(|call| call.positional.first()?.as_str_literal())
            .any(|label| label.value == PATCHES)
    }

    #[test]
    fn bazel_starts_in_the_new_repo_only_with_the_checkout_and_its_patches() {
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
        let wrapper = work.join("dx");
        shell_script(&wrapper, DX);
        let mut command = Command::new("bash");
        let _configured = command
            .arg(dx_testing::env_file("DX_STARTER_SH"))
            .current_dir(&checkout);
        let done = dx_testing::hermetic_env(&mut command, &work.join("home"))
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .env("BUILT_DX", dx_testing::dx_binary())
            .env("DX_RELEASE_BASE_URL", dx_testing::http::release_base())
            .env("DX_WRAPPER", &wrapper)
            .env("RUNNER_TEMP", &temp)
            .env("SEEN_MODULES", &seen)
            .run_output()
            .expect("the starter script runs");
        dx_testing::assert_success(&done);
        let starts: Vec<(Option<PathBuf>, bool)> = fs::read_dir(&seen)
            .expect("the seen modules are listed")
            .map(|entry| {
                let text = dx_testing::read(&entry.expect("a seen module").path());
                let file = ModuleFile::parse(&text).expect("MODULE.bazel parses");
                (rules_dx_path(&file), has_patches(&file))
            })
            .collect();
        assert!(!starts.is_empty(), "the script builds the new repo");
        assert!(
            starts
                .iter()
                .all(|(path, patched)| path.as_ref() == Some(&checkout) && *patched),
            "{starts:?}"
        );
    }
}
