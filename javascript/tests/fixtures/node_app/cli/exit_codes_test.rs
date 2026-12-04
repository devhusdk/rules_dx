//! Node app registry CLI exit code tests.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{Cli, stderr, stdout};
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::{env, fs};

    fn registry_at(bin: &Path, args: &[&str], working_dir: Option<&Path>) -> Output {
        let mut command = registry_cli().command(bin, args, working_dir);
        if !cfg!(windows) {
            for var in [
                "TEST_SRCDIR",
                "RUNFILES_DIR",
                "RUNFILES_MANIFEST_FILE",
                "RUNFILES_MANIFEST_ONLY",
                "RUNFILES_REPO_MAPPING",
                "JS_BINARY__RUNFILES",
            ] {
                let _command = command.env_remove(var);
            }
        }
        command.output().expect("registry runs")
    }

    fn registry_cli() -> Cli {
        Cli::new("registry", "REGISTRY")
    }

    fn registry_bin() -> PathBuf {
        let rel = env::var("REGISTRY_BIN").expect("path env is set");
        env::current_dir()
            .map(|cwd| cwd.join(&rel))
            .ok()
            .filter(|candidate| candidate.exists())
            .unwrap_or_else(|| dx_testing::env_file("REGISTRY_BIN"))
    }

    fn registry(args: &[&str], working_dir: Option<&Path>) -> Output {
        registry_at(&registry_bin(), args, working_dir)
    }

    #[test]
    fn unknown_command_exits_2() {
        let run = registry(&["sell"], None);
        assert_eq!(run.status.code(), Some(2_i32));
        assert!(stderr(&run).starts_with("usage: registry"));
        assert_eq!(stdout(&run), "");
    }

    #[test]
    fn bad_bump_and_bad_range_exit_2() {
        assert_eq!(
            registry(&["next", "core", "huge"], None).status.code(),
            Some(2_i32)
        );
        let run = registry(&["satisfy", "core", "not a range"], None);
        assert_eq!(run.status.code(), Some(2_i32));
        assert_eq!(stderr(&run), "registry: not a range is not a valid range\n");
    }

    #[test]
    fn unknown_package_and_no_match_exit_4() {
        let run = registry(&["latest", "absent"], None);
        assert_eq!(run.status.code(), Some(4_i32));
        assert_eq!(stderr(&run), "registry: no package absent\n");
        let satisfy_run = registry(&["satisfy", "core", ">=9.0.0"], None);
        assert_eq!(satisfy_run.status.code(), Some(4_i32));
        assert_eq!(
            stderr(&satisfy_run),
            "registry: no version of core satisfies >=9.0.0\n"
        );
        let next_run = registry(&["next", "edge", "patch"], None);
        assert_eq!(next_run.status.code(), Some(4_i32));
        assert_eq!(
            stderr(&next_run),
            "registry: package edge has no stable release\n"
        );
    }

    #[test]
    fn missing_file_exits_3() {
        let run = registry(&["--file", "absent.json", "list"], None);
        assert_eq!(run.status.code(), Some(3_i32));
        assert_eq!(stderr(&run), "registry: cannot read registry file\n");
    }

    #[test]
    fn malformed_files_exit_3_with_their_reason() {
        let cases = [
            (
                "REGISTRY_BAD_ENTRY",
                "each package needs a name and a versions array",
            ),
            (
                "REGISTRY_BAD_VERSION",
                "package core has an invalid version 1.0",
            ),
            ("REGISTRY_DUPLICATE", "duplicate package core"),
            ("REGISTRY_NOT_ARRAY", "registry file must hold an array"),
            ("REGISTRY_NOT_JSON", "registry file is not valid JSON"),
        ];
        for (var, reason) in cases {
            let file = dx_testing::env_file(var);
            let run = registry(
                &["--file", file.to_str().expect("utf-8 path"), "list"],
                None,
            );
            assert_eq!(run.status.code(), Some(3_i32), "{var}");
            assert_eq!(stderr(&run), format!("registry: {reason}\n"), "{var}");
        }
    }

    #[test]
    fn packaged_registry_is_found_from_any_directory() {
        let scratch = dx_test_scratch::scratch("node-app-elsewhere").unwrap();
        let dir = scratch.path().to_path_buf();
        let run = registry(&["list"], Some(dir.as_path()));
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "core 1.1.3\nnet 2.1.1\nedge none\n");
        let next_run = registry(&["next", "net", "major"], Some(dir.as_path()));
        assert_eq!(stdout(&next_run), "3.0.0\n");
        let satisfy_run = registry(&["satisfy", "net", "^2.0.0"], Some(dir.as_path()));
        assert_eq!(stdout(&satisfy_run), "2.1.1\n");
        let schema_run = registry(&["schema"], Some(dir.as_path()));
        assert_eq!(stdout(&schema_run), "schema 1\n");
    }

    #[test]
    fn relative_file_resolves_against_the_invoking_directory() {
        let json = dx_testing::env_file("REGISTRY_JSON");
        let dir = json.parent().expect("parent").to_path_buf();
        let run = registry(
            &["--file", "packages.json", "latest", "core"],
            Some(dir.as_path()),
        );
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        assert_eq!(stdout(&run), "1.1.3\n");
    }

    #[test]
    fn environment_file_is_used_when_no_flag_is_given() {
        let scratch = dx_test_scratch::scratch("node-app-env").unwrap();
        let dir = scratch.path().to_path_buf();
        let file = dir.join("mine.json");
        fs::write(&file, r#"[{"name":"solo","versions":["4.5.6"]}]"#).expect("write file");
        let run = Command::new(registry_bin())
            .arg("list")
            .env("REGISTRY_FILE", &file)
            .output()
            .expect("registry runs");
        assert_eq!(stdout(&run), "solo 4.5.6\n");
    }

    #[test]
    fn where_reports_the_staged_entry_and_the_pinned_dependency() {
        let scratch = dx_test_scratch::scratch("node-app-where").unwrap();
        let dir = scratch.path().to_path_buf();
        let run = registry(&["where", "--flag", "two words"], Some(dir.as_path()));
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        let text = stdout(&run).replace('\\', "/");
        let lines: Vec<&str> = text.lines().collect();
        let entry = lines[0].strip_prefix("entry ").expect("entry line");
        assert!(
            entry.ends_with("/javascript/tests/fixtures/node_app/cli/main.js"),
            "{entry}"
        );
        assert!(Path::new(entry).is_file(), "{entry}");
        let data = lines[1].strip_prefix("data ").expect("data line");
        assert!(
            data.ends_with("/javascript/tests/fixtures/node_app/registry/packages.json"),
            "{data}"
        );
        assert!(Path::new(data).is_file(), "{data}");
        let semver = lines[2].strip_prefix("semver ").expect("semver line");
        assert!(semver.ends_with(" 7.8.6"), "{semver}");
        assert!(
            semver.contains("/semver@7.8.6/node_modules/semver "),
            "{semver}"
        );
        assert_eq!(lines[3], "same true");
        assert_eq!(lines[4], r#"argv ["where","--flag","two words"]"#);
    }

    #[cfg(unix)]
    #[test]
    fn staged_symlink_runs_the_same_entry() {
        let scratch = dx_test_scratch::scratch("node-app-staged").unwrap();
        let dir = scratch.path().to_path_buf();
        let link = dir.join("registry-link");
        drop(fs::remove_file(&link));
        symlink(registry_bin(), &link).expect("symlink");
        let run = registry_at(&link, &["where"], Some(dir.as_path()));
        assert_eq!(run.status.code(), Some(0_i32), "{}", stderr(&run));
        assert!(
            stdout(&run).contains("/javascript/tests/fixtures/node_app/cli/main.js\n"),
            "{}",
            stdout(&run)
        );
    }
}
