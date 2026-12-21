use dx_plan::args::help::{help_command_in, usage_banner};
use dx_plan::args::{Command, parse_with};
use std::fs;

fn banner() -> String {
    usage_banner()
}

#[test]
fn help_process_exits_zero_with_brand() {
    let binary = dx_testing::dx_binary();
    drop(
        assert_cmd::Command::new(binary)
            .arg("--help")
            .assert()
            .success()
            .stdout(predicates::str::contains("Run Bazel workflows")),
    );
}

#[test]
fn usage_errors_print_the_command_usage() {
    let binary = dx_testing::dx_binary();
    let scratch = dx_test_scratch::tempdir("usage-banner-");
    fs::write(scratch.path().join("MODULE.bazel"), "").expect("scratch workspace");
    let rendered = |argv: &[&str]| -> String {
        let output = assert_cmd::Command::new(&binary)
            .current_dir(scratch.path())
            .env("BAZEL_SH", "bash")
            .args(argv)
            .assert()
            .code(2i32)
            .get_output()
            .stderr
            .clone();
        String::from_utf8(output).expect("stderr is utf-8")
    };
    let parse_error = rendered(&["--nope", "build"]);
    let usage = Command::Build.usage();
    let message = parse_error
        .trim_end()
        .strip_suffix(usage.trim_end())
        .and_then(|rest| rest.strip_prefix("dx: "));
    assert!(
        message.is_some_and(|text| !text.to_lowercase().contains("usage:")),
        "the parse usage error is not one message then the build usage:\n{parse_error}"
    );
    let pre_exec = ["status", "--apply"];
    assert!(
        parse_with(&pre_exec, &|_: &str| None).is_err(),
        "dx {pre_exec:?} must be rejected by the parser"
    );
    assert_eq!(
        help_command_in(&pre_exec),
        Some(Command::Status),
        "dx {pre_exec:?} must print the status usage"
    );
    let no_command = rendered(&["--nope"]);
    assert!(
        no_command.contains(&banner()),
        "a parse error with no command prints the global banner:\n{no_command}"
    );
}

#[test]
fn clap_renders_the_error_and_supplies_the_suggestion() {
    let rendered = |argv: &[&str]| -> (String, String) {
        let error = parse_with(argv, &|_: &str| None)
            .expect_err(&format!("dx {argv:?} must be a usage error"));
        let usage =
            help_command_in(argv).map_or_else(usage_banner, |command| command.usage().to_owned());
        (error.to_string(), usage)
    };
    for (argv, needle, want_usage) in [
        (vec!["lintt"], "'lint'", banner()),
        (
            vec!["lint", "--outpt=json"],
            "a similar argument exists: '--output'",
            Command::Lint.usage().to_owned(),
        ),
    ] {
        let (error, usage) = rendered(&argv);
        assert!(
            error.contains(needle),
            "dx {argv:?} lost clap's suggestion:\n{error}"
        );
        assert!(
            !error.contains("did you mean"),
            "dx {argv:?} still renders its own suggestion:\n{error}"
        );
        assert!(
            !error.to_lowercase().contains("usage:") && !error.contains("clap"),
            "dx {argv:?} lets clap print its own usage:\n{error}"
        );
        assert_eq!(usage, want_usage, "dx {argv:?} prints the wrong usage");
    }
    for (argv, name) in [
        (vec!["list-tests", "//..."], "list-tests"),
        (vec!["tests", "--configured", "//pkg/..."], "tests"),
    ] {
        let (text, _) = rendered(&argv);
        assert!(
            text.contains(&format!("unrecognized subcommand '{name}'")),
            "dx {argv:?} must reject the old command name:\n{text}"
        );
    }
}
