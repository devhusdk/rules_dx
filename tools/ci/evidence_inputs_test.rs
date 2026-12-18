#[cfg(test)]
#[path = "evidence_rules/status.rs"]
mod status;

#[cfg(test)]
mod tests {
    use evidence_inputs::validate;

    const OK: &str = r#"["linux_x86_64"]"#;

    fn lookup<'val>(inputs: &[(&str, &'val str)], name: &str) -> &'val str {
        inputs
            .iter()
            .find(|&&(key, _)| key == name)
            .map_or("", |&(_, value)| value)
    }

    fn check(inputs: &[(&str, &str)]) -> Result<Vec<(String, String)>, String> {
        validate(|name| lookup(inputs, name).to_owned()).map(|done| done.outputs)
    }

    fn run(scope: &str, platforms: &str, timeout: &str) -> Result<Vec<(String, String)>, String> {
        check(&[
            ("DX_SCOPE", scope),
            ("DX_TASK", "test"),
            ("DX_PLATFORMS", platforms),
            ("DX_TEST_TIMEOUT", timeout),
        ])
    }

    #[test]
    fn accepts_whitespace_separated_patterns() {
        let cases = [
            ("//cli/cli/...", "//cli/cli/..."),
            (
                "//cli/process/... //tools/testing/process_probe/...",
                "//cli/process/... //tools/testing/process_probe/...",
            ),
            ("//a/...\t//b:t\n//c:*", "//a/... //b:t //c:*"),
            (
                "//apple/private/ios/... //a:t",
                "//apple/private/ios/... //a:t",
            ),
        ];
        for (scope, expected) in cases {
            let outputs =
                run(scope, OK, "600").unwrap_or_else(|error| panic!("{scope:?}: {error}"));
            let scope_out = outputs.iter().find(|item| item.0 == "scope").unwrap();
            assert_eq!(scope_out.1, expected);
        }
    }

    #[test]
    fn rejects_bad_inputs_naming_the_value() {
        let mut cases: Vec<(&str, &str, &str, &str)> = vec![
            ("", OK, "600", "at least one target pattern"),
            (" \t\n", OK, "600", "at least one target pattern"),
            ("//a/... b/...", OK, "600", "'b/...'"),
            ("cli/...", OK, "600", "'cli/...'"),
            ("//$(id)", OK, "600", "'//$(id)'"),
            ("//a`id`", OK, "600", "'//a`id`'"),
            ("//a;id", OK, "600", "'//a;id'"),
            ("@other//a", OK, "600", "'@other//a'"),
            ("//a|b", OK, "600", "'//a|b'"),
            ("//\"a\"", OK, "600", "'//\"a\"'"),
            ("-//a", OK, "600", "'-//a'"),
            ("//a/... //$(id)", OK, "600", "'//$(id)'"),
            ("//a:", OK, "600", "'//a:'"),
            ("//a:b:c", OK, "600", "'//a:b:c'"),
        ];
        for (platforms, says) in [
            (r#"["linux_x86_64","linux_x86_64"]"#, "twice"),
            ("[1]", "JSON number"),
            (r#"[["linux_x86_64"]]"#, "JSON array"),
            ("{}", "JSON object"),
            (r#""x""#, "JSON string"),
            ("[]", "non-empty"),
            (r#"["plan9_x86_64"]"#, "unknown platforms ['plan9_x86_64']"),
            ("[linux", "must be a JSON array"),
            ("", "must be a JSON array"),
        ] {
            cases.push(("//a/...", platforms, "600", says));
        }
        for timeout in ["", "1.5", "10s", "$(id)"] {
            cases.push(("//a/...", OK, timeout, "whole seconds"));
        }
        for (scope, platforms, timeout, says) in cases {
            let error = run(scope, platforms, timeout).expect_err(scope);
            assert!(
                error.contains(says),
                "{scope:?} {platforms} {timeout:?}: {error}"
            );
        }
    }

    #[test]
    fn rejects_unknown_task_and_displays() {
        let task = check(&[
            ("DX_SCOPE", "//a/..."),
            ("DX_TASK", "deploy"),
            ("DX_PLATFORMS", OK),
            ("DX_TEST_TIMEOUT", "600"),
        ]);
        assert!(
            task.err()
                .is_some_and(|error| error.contains("task must be one of"))
        );
        let displays = check(&[
            ("DX_SCOPE", "//a/..."),
            ("DX_TASK", "test"),
            ("DX_PLATFORMS", OK),
            ("DX_DISPLAYS", "mir"),
            ("DX_TEST_TIMEOUT", "600"),
        ]);
        assert!(
            displays
                .err()
                .is_some_and(|error| error.contains("displays must be one of"))
        );
    }

    #[test]
    fn accepts_the_tasks_beyond_test_and_build() {
        for task in ["coverage", "build_scripts", "check"] {
            let done = check(&[
                ("DX_SCOPE", "//..."),
                ("DX_TASK", task),
                ("DX_PLATFORMS", OK),
                ("DX_TEST_TIMEOUT", "600"),
            ]);
            let _unused = done.unwrap_or_else(|err| panic!("{task} is rejected: {err}"));
        }
    }

    fn with_flags(flags: &str) -> Result<Vec<(String, String)>, String> {
        check(&[
            ("DX_SCOPE", "//a:t"),
            ("DX_TASK", "test"),
            ("DX_PLATFORMS", OK),
            ("DX_TEST_TIMEOUT", "600"),
            ("DX_FLAGS", flags),
        ])
    }

    #[test]
    fn accepts_label_and_config_flags() {
        let outputs = with_flags("--//cc:compiler=msvc  --config=ci").unwrap();
        let flags = outputs.iter().find(|item| item.0 == "flags").unwrap();
        assert_eq!(flags.1, "--//cc:compiler=msvc --config=ci");
    }

    #[test]
    fn rejects_other_flags() {
        for flag in [
            "--output_base=x",
            "--//a:b",
            "--//a:b=",
            "--config=",
            "--//a:b=$(id)",
            "-c",
        ] {
            let error = with_flags(flag).unwrap_err();
            assert!(error.contains("flags holds"), "{flag}: {error}");
        }
    }

    fn relocate_result(task: &str, relocate: &str) -> Result<Vec<(String, String)>, String> {
        check(&[
            ("DX_SCOPE", "//a:t"),
            ("DX_TASK", task),
            ("DX_PLATFORMS", OK),
            ("DX_TEST_TIMEOUT", "600"),
            ("DX_RELOCATE", relocate),
        ])
    }

    #[test]
    fn accepts_relocate_for_test_and_build() {
        for (task, value, expected) in [
            ("test", "true", "true"),
            ("build", "true", "true"),
            ("test", "false", "false"),
            ("test", "", "false"),
        ] {
            let outputs = relocate_result(task, value).unwrap();
            let last = outputs.last().unwrap();
            assert_eq!((last.0.as_str(), last.1.as_str()), ("relocate", expected));
        }
    }

    #[test]
    fn rejects_bad_relocate() {
        let bad = relocate_result("test", "yes").unwrap_err();
        assert!(bad.contains("'yes'"), "{bad}");
        let coverage = relocate_result("coverage", "true").unwrap_err();
        assert!(
            coverage.contains("relocate supports test and build"),
            "{coverage}"
        );
        let build_scripts = relocate_result("build_scripts", "true").unwrap_err();
        assert!(
            build_scripts.contains("relocate supports test and build"),
            "{build_scripts}"
        );
    }

    #[test]
    fn windows_symlinks_is_on_or_off() {
        let with = |symlinks: &str| {
            check(&[
                ("DX_SCOPE", "//a:t"),
                ("DX_TASK", "test"),
                ("DX_PLATFORMS", OK),
                ("DX_TEST_TIMEOUT", "600"),
                ("DX_WINDOWS_SYMLINKS", symlinks),
            ])
        };
        for symlinks in ["", "on", "off"] {
            let _unused = with(symlinks).unwrap_or_else(|err| panic!("{symlinks:?}: {err}"));
        }
        assert_eq!(
            with("OFF").unwrap_err(),
            "windows_symlinks must be on or off, got 'OFF'"
        );
    }

    #[test]
    fn accepts_spaced_platform_lists() {
        for platforms in [
            r#"["linux_x86_64", "windows_arm64"]"#,
            r#"[ "windows_x86_64" ]"#,
            r#"["windows_x86_64","windows_arm64","linux_x86_64"]"#,
        ] {
            let _unused = run("//cli/process/...", platforms, "600").unwrap();
        }
    }
}
