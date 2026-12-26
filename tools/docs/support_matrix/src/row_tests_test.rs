#[cfg(test)]
mod tests {
    use std::path::{self, Path, PathBuf};
    use std::process::{Command, Output};

    use dx_testing::CommandExt as _;

    const FILES: &str = "tools/docs/support_matrix";
    const TAGGED: &str = concat!(
        r#"{"type":"RULE","rule":{"name":"//a:one_test","attribute":[{"name":"generator_name","stringValue":""},{"name":"tags","stringListValue":["block-network","consumer-row:go","row:cc"]}]}}"#,
        "\n\n",
        r#"{"type":"RULE","rule":{"name":"//b:two_test_upstream","attribute":[{"name":"generator_name","stringValue":"two_test"},{"name":"tags","stringListValue":["row:cc","manual"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//b:two_test","attribute":[{"name":"generator_name","stringValue":"two_test"},{"name":"tags","stringListValue":["row:cc"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//b:two_test_sources","attribute":[{"name":"generator_name","stringValue":"two_test"},{"name":"tags","stringListValue":["dx-public-two_test","row:cc"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//b:_two_test_c","attribute":[{"name":"generator_name","stringValue":"two_test"},{"name":"tags","stringListValue":["dx-public-two_test","row:cc"]}]}}"#,
        "\n",
    );
    const COMPATIBLE: &str = concat!(
        r#"{"type":"RULE","rule":{"name":"//a:one_test","attribute":[{"name":"tags","stringListValue":["block-network","consumer-row:go","row:cc"]}]}}"#,
        "\n",
    );

    const SUITE: &str = concat!(
        r#"{"type":"RULE","rule":{"name":"//c:go_consumer_test","attribute":[{"name":"generator_name","stringValue":"fixture_tests"},{"name":"tags","stringListValue":["consumer-row:go"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//c:zig_consumer_test","attribute":[{"name":"generator_name","stringValue":"fixture_tests"},{"name":"tags","stringListValue":["consumer-row:zig"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//c:zig_consumer_test_upstream","attribute":[{"name":"generator_name","stringValue":"zig_consumer_test_upstream"},{"name":"tags","stringListValue":["consumer-row:zig","manual"]}]}}"#,
        "\n",
        r#"{"type":"RULE","rule":{"name":"//c:manual_consumer_test","attribute":[{"name":"generator_name","stringValue":"manual_consumer_test"},{"name":"tags","stringListValue":["consumer-row:zig","manual"]}]}}"#,
        "\n",
    );

    fn run(workspace: Option<&Path>, args: &[&str]) -> Output {
        let binary =
            path::absolute(dx_testing::env_file("DX_ROW_TESTS")).expect("the binary path resolves");
        Command::new(binary)
            .env_remove("BUILD_WORKSPACE_DIRECTORY")
            .envs(workspace.map(|dir| ("BUILD_WORKSPACE_DIRECTORY", dir)))
            .args(args)
            .run_output()
            .expect("row_tests runs")
    }

    fn stub_bazel(dir: &Path, tagged: &str, compatible: &str) -> PathBuf {
        let bazel = dx_testing::sidecar_named(&dir.join("bin"), "row_bazel", "", "", 0);
        dx_testing::sidecar_reply(&bazel, "query.0", tagged, "", 0);
        dx_testing::sidecar_reply(&bazel, "cquery", compatible, "", 0);
        dx_testing::sidecar_reply(&bazel, "query.1", COMPATIBLE, "", 0);
        bazel
    }

    fn calls(bazel: &Path) -> String {
        dx_testing::read(&bazel.with_extension("calls"))
    }

    #[test]
    fn the_labels_and_the_tests_of_the_platform_are_written() {
        let scratch = dx_test_scratch::tempdir("row_tests_written");
        let bazel = stub_bazel(scratch.path(), TAGGED, "//a:one_test\n\n");
        let done = run(
            Some(scratch.path()),
            &[
                &dx_testing::path_text(&bazel),
                "linux_arm64",
                "--config=probe",
            ],
        );
        dx_testing::assert_success(&done);
        for (file, expected) in [
            (
                "row_labels.json",
                "{\n  \"cc\": [\n    \"//a:one_test\",\n    \"//b:two_test\"\n  ]\n}\n",
            ),
            (
                "consumer_labels.json",
                "{\n  \"go\": [\n    \"//a:one_test\"\n  ]\n}\n",
            ),
            (
                "row_tests/linux_arm64.json",
                "{\n  \"//a:one_test\": [\n    \"block-network\"\n  ]\n}\n",
            ),
        ] {
            assert_eq!(
                dx_testing::read(&scratch.path().join(FILES).join(file)),
                expected,
                "{file}"
            );
        }
        assert_eq!(calls(&bazel), "query\ncquery\nquery\n");
        let args = dx_testing::read(&bazel.with_extension("args"));
        assert_eq!(args.matches("--config=probe\n").count(), 3, "{args}");
        for arg in [
            "--platforms=//tools/platforms:linux_arm64",
            "set(//a:one_test //b:two_test)",
            "set(//a:one_test)",
        ] {
            assert!(args.lines().any(|line| line == arg), "{arg}: {args}");
        }
    }

    #[test]
    fn every_consumer_test_a_suite_declares_is_listed_without_its_private_upstream() {
        let scratch = dx_test_scratch::tempdir("row_tests_suite");
        let bazel = stub_bazel(scratch.path(), SUITE, "\n");
        let done = run(
            Some(scratch.path()),
            &[&dx_testing::path_text(&bazel), "linux_x86_64"],
        );
        dx_testing::assert_success(&done);
        assert_eq!(
            dx_testing::read(&scratch.path().join(FILES).join("consumer_labels.json")),
            "{\n  \"go\": [\n    \"//c:go_consumer_test\"\n  ],\n  \"zig\": [\n    \"//c:manual_consumer_test\",\n    \"//c:zig_consumer_test\"\n  ]\n}\n"
        );
    }

    #[test]
    fn a_platform_without_compatible_tests_gets_an_empty_table() {
        let scratch = dx_test_scratch::tempdir("row_tests_empty");
        let bazel = stub_bazel(scratch.path(), TAGGED, "\n\n");
        let done = run(
            Some(scratch.path()),
            &[&dx_testing::path_text(&bazel), "windows_arm64"],
        );
        dx_testing::assert_success(&done);
        assert_eq!(
            dx_testing::read(
                &scratch
                    .path()
                    .join(FILES)
                    .join("row_tests/windows_arm64.json")
            ),
            "{}\n"
        );
        assert_eq!(calls(&bazel), "query\ncquery\n");
    }

    #[test]
    fn a_failure_is_named_and_writes_no_table() {
        let scratch = dx_test_scratch::tempdir("row_tests_failures");
        let tool = |name: &str, tagged: &str, exit: i32| {
            dx_testing::path_text(&dx_testing::sidecar_named(
                &scratch.path().join(name),
                "row_bazel",
                tagged,
                "no such target",
                exit,
            ))
        };
        let refused = tool("refused", "", 7);
        let garbled = tool("garbled", "not json\n", 0);
        let other = tool("other", "{\"type\":\"SOURCE_FILE\"}\n", 0);
        let missing = dx_testing::path_text(&scratch.path().join("missing"));
        let workspace = scratch.path().join("workspace");
        for (workspace_dir, args, message) in [
            (
                Some(&workspace),
                &[][..],
                "usage: row_tests <bazel> <platform>",
            ),
            (
                Some(&workspace),
                &[refused.as_str()],
                "usage: row_tests <bazel> <platform>",
            ),
            (
                None,
                &[&refused, "linux_x86_64"],
                "BUILD_WORKSPACE_DIRECTORY",
            ),
            (
                Some(&workspace),
                &[&refused, "linux_x86_64"],
                "bazel query failed: no such target",
            ),
            (
                Some(&workspace),
                &[&garbled, "linux_x86_64"],
                "bad query line not json: ",
            ),
            (
                Some(&workspace),
                &[&other, "linux_x86_64"],
                "no rule in {\"type\":\"SOURCE_FILE\"}",
            ),
            (Some(&workspace), &[&missing, "linux_x86_64"], &missing),
        ] {
            std::fs::create_dir_all(&workspace).expect("a workspace");
            let done = run(workspace_dir.map(PathBuf::as_path), args);
            dx_testing::assert_exit_code(&done, 1);
            let stderr = String::from_utf8_lossy(&done.stderr);
            assert!(stderr.contains(message), "{message}: {stderr}");
            assert!(!workspace.join(FILES).exists(), "{message}");
        }
    }
}
