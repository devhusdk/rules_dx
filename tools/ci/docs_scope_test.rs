#[cfg(test)]
mod tests {
    use docs_scope::lint_argv;
    use dx_process_core::capture::run_captured;
    use std::env;
    use std::fs;
    use std::iter;
    use std::process::Command;
    use std::time::Duration;

    const PROBE: &str = "DX_SCOPE_EXECUTED";
    const TIMEOUT: Duration = Duration::from_secs(60);

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn valid_scopes_reach_bazel_as_separate_arguments() {
        let argv = lint_argv("//... //docs:all @dep//pkg:tgt", &args(&["--config=ci"]))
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
            let _unused = lint_argv(scope, &[]).unwrap_or_else(|error| panic!("{scope}: {error}"));
        }
    }

    #[test]
    fn tilde_repo_names_are_rejected() {
        let error = lint_argv("@@repo~1//x:y", &[]).unwrap_err();
        assert!(!error.is_empty(), "the rejection explains itself");
    }

    #[test]
    fn substitution_is_rejected() {
        let error = lint_argv(&format!("//...$(printf {PROBE} >&2)"), &[]).unwrap_err();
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
            let error = lint_argv(scope, &[]).unwrap_err();
            assert!(!error.is_empty(), "{scope:?}");
        }
    }

    #[test]
    fn the_binary_runs_bazel_without_a_shell() {
        let scratch = dx_test_scratch::scratch("docs-scope").unwrap();
        let bin = scratch.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        dx_testing::copy_executable(
            &dx_testing::env_file("DX_STUB_TOOL"),
            &bin.join(format!("bazel{}", env::consts::EXE_SUFFIX)),
        );
        let log = scratch.path().join("argv.log");
        let path = env::join_paths(
            iter::once(bin).chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
        )
        .unwrap();
        let exe = dx_testing::runfiles_root().join(env::var("DX_DOCS_SCOPE_BIN").unwrap());
        let done = run_captured(
            Command::new(exe)
                .current_dir(scratch.path())
                .env("DX_DOCS_SCOPE", "//... //docs:all")
                .env("DX_STUB_ARGV", &log)
                .env("BAZEL_CONFIG", "--config=ci")
                .env("BB_ARGS", "")
                .env("PATH", path),
            TIMEOUT,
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
        let bad = run_captured(
            Command::new(dx_testing::runfiles_root().join(env::var("DX_DOCS_SCOPE_BIN").unwrap()))
                .current_dir(scratch.path())
                .env("DX_DOCS_SCOPE", "//...;id"),
            TIMEOUT,
        )
        .unwrap();
        assert_eq!(bad.code, Some(1i32));
        assert!(String::from_utf8_lossy(&bad.stderr).starts_with("dx-ci: "));
    }
}
