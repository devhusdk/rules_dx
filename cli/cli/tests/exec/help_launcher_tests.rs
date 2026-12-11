use dx_plan::args::help::{help_command_in, usage_banner};
use dx_plan::args::{Command, parse_with};
use std::fs;

fn banner() -> String {
    usage_banner()
}

#[test]
fn help_process_exits_zero_with_brand() {
    let binary = dx_testing::runfiles_root().join("cli/cli/dx");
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
    let binary = dx_testing::runfiles_root().join("cli/cli/dx");
    let scratch = dx_test_scratch::scratch("usage-banner-").unwrap();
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
    assert!(
        parse_error.contains(usage),
        "the parse usage error does not print the command usage:\n{parse_error}"
    );
    assert!(
        !parse_error.contains("usage: dx <"),
        "the parse usage error prints the global banner:\n{parse_error}"
    );
    assert_eq!(
        parse_error.matches(usage).count(),
        1,
        "the parse usage error prints the usage more than once:\n{parse_error}"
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
    let rendered = |argv: &[&str]| -> String {
        let error = parse_with(argv, &|_: &str| None)
            .expect_err(&format!("dx {argv:?} must be a usage error"));
        let usage =
            help_command_in(argv).map_or_else(usage_banner, |command| command.usage().to_owned());
        format!("dx: {error}\n{usage}")
    };
    for (argv, needle) in [
        (vec!["lintt"], "'lint'"),
        (
            vec!["lint", "--outpt=json"],
            "a similar argument exists: '--output'",
        ),
    ] {
        let text = rendered(&argv);
        assert!(
            text.contains(needle),
            "dx {argv:?} lost clap's suggestion:\n{text}"
        );
        assert!(
            !text.contains("did you mean"),
            "dx {argv:?} still renders its own suggestion:\n{text}"
        );
        assert_eq!(
            text.matches("sage: dx").count(),
            1,
            "dx {argv:?} must print one usage line:\n{text}"
        );
        assert!(
            !text.contains("Usage: dx <") && !text.contains("clap"),
            "dx {argv:?} prints the wrong usage:\n{text}"
        );
    }
    for (argv, name) in [
        (vec!["list-tests", "//..."], "list-tests"),
        (vec!["tests", "--configured", "//pkg/..."], "tests"),
    ] {
        let text = rendered(&argv);
        assert!(
            text.contains(&format!("unrecognized subcommand '{name}'")),
            "dx {argv:?} must reject the old command name:\n{text}"
        );
    }
}
