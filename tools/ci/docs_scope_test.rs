#[cfg(test)]
mod tests {
    use docs_scope::lint_argv;
    use dx_process_core::capture::run_captured;
    use std::fs;
    use std::process::Command;

    const REPO: &str = "dx";

    const PROBE: &str = "DX_SCOPE_EXECUTED";

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn valid_scopes_reach_bazel_as_separate_arguments() {
        let argv = lint_argv(
            REPO,
            "//... //docs:all @dep//pkg:tgt",
            &args(&["--config=ci"]),
        )
        .expect("valid scopes");
        let lint = argv.iter().position(|arg| arg == "lint").expect("lint");
        let scopes = argv.get(lint + 1..lint + 4).expect("scopes follow lint");
        assert_eq!(scopes, args(&["//...", "//docs:all", "@dep//pkg:tgt"]));
        assert_eq!(argv.last().map(String::as_str), Some("--config=ci"));
    }

    #[test]
    fn more_valid_patterns_are_accepted() {
        for scope in [
            "//",
            "//a/b-c_d.e:f+g",
            "@@repo+1//x:y",
            "@//:z",
            "  //...   //a  ",
        ] {
            let _unused =
                lint_argv(REPO, scope, &[]).unwrap_or_else(|error| panic!("{scope}: {error}"));
        }
    }

    #[test]
    fn tilde_repo_names_are_rejected() {
        let error = lint_argv(REPO, "@@repo~1//x:y", &[]).unwrap_err();
        assert!(!error.is_empty(), "the rejection explains itself");
    }

    #[test]
    fn substitution_is_rejected() {
        let error = lint_argv(REPO, &format!("//...$(printf {PROBE} >&2)"), &[]).unwrap_err();
        assert!(error.contains("not a target pattern"), "{error}");
    }

    #[test]
    fn separators_quotes_and_globs_are_rejected() {
        for scope in [
            "//...;id",
            "//...\n//other",
            "//...\t//other",
            "//... && id",
            "//a|b",
            "\"//...\"",
            "'//...'",
            "//*",
            "//...`id`",
            "--fix",
            "-//foo",
            "foo",
            "//a:",
            "",
            "   ",
        ] {
            let error = lint_argv(REPO, scope, &[]).unwrap_err();
            assert!(!error.is_empty(), "{scope:?}");
        }
    }

    #[test]
    fn the_binary_runs_bazel_without_a_shell() {
        let scratch = dx_test_scratch::tempdir("docs-scope");
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        drop(dx_testing::stub_tool(&bin, "bazel"));
        let log = scratch.path().join("argv.log");
        let path = dx_testing::path_prepended([bin]);
        let exe = dx_testing::env_file("DX_DOCS_SCOPE_BIN");
        let done = run_captured(
            Command::new(exe)
                .current_dir(scratch.path())
                .env("RULES_DX_REPO", REPO)
                .env("DX_DOCS_SCOPE", "//... //docs:all")
                .env("DX_STUB_ARGV", &log)
                .env("BAZEL_CONFIG", "--config=ci")
                .env("BB_ARGS", "")
                .env("PATH", path),
            dx_test_wait::time_left(),
        )
        .unwrap();
        assert_eq!(
            done.code,
            Some(0i32),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let recorded = fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = recorded.lines().collect();
        let lint = lines.iter().position(|arg| *arg == "lint").expect("lint");
        assert_eq!(
            lines.get(lint + 1..lint + 3),
            Some(&["//...", "//docs:all"][..])
        );
        assert_eq!(lines.last(), Some(&"--config=ci"));
        assert!(lines.contains(&"@dx//dx/launch:dx"), "{lines:?}");
    }

    #[test]
    fn the_binary_says_why_bazel_did_not_run() {
        let scratch = dx_test_scratch::tempdir("docs-scope-refused");
        let absent = scratch.path().join("absent");
        for (scope, dir, says) in [
            ("//...;id", scratch.path(), "not a target pattern"),
            ("//...", absent.as_path(), "cannot enter"),
            ("//...", scratch.path(), "bazel cannot start"),
        ] {
            let done = run_captured(
                Command::new(dx_testing::env_file("DX_DOCS_SCOPE_BIN"))
                    .env("BUILD_WORKING_DIRECTORY", dir)
                    .env("RULES_DX_REPO", REPO)
                    .env("DX_DOCS_SCOPE", scope)
                    .env("PATH", scratch.path()),
                dx_test_wait::time_left(),
            )
            .unwrap();
            let stderr = String::from_utf8_lossy(&done.stderr);
            assert_eq!(done.code, Some(1i32), "{says}: {stderr}");
            assert!(stderr.starts_with("dx-ci: "), "{stderr}");
            assert!(stderr.contains(says), "{says}: {stderr}");
        }
    }
}
