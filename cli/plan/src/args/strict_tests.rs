use super::super::{ArgsError, assert_usage};
use super::parse;
use dx_testing::cli::strings;

#[test]
fn an_unknown_word_or_flag_is_named() {
    for (words, needles) in [
        (&["lint", "--parallel=4"][..], &["--parallel"][..]),
        (&["lint", "-z"], &["-z"]),
        (&["clean", "--bogus", "--apply"], &["--bogus"]),
        (&["check", "--apply", "--bogus"], &["--bogus"]),
        (&["lint", "--quiet=x"], &["'x'", "--quiet"]),
        (&["clean", "--bazel=yes"], &["'yes'", "--bazel"]),
        (&["-"], &["-"]),
        (&["--quiet"], &["--quiet"]),
        (&["--output=json", "lint"], &["--output"]),
        (&["bazel", "build"], &["unrecognized subcommand 'bazel'"]),
        (&["lintt"], &["lintt", "similar", "lint"]),
        (&["lint", "--outpt=json"], &["--outpt", "--output"]),
    ] {
        assert_usage(words, parse(&strings(words)).unwrap_err(), needles);
    }
}

#[test]
fn a_missing_value_is_never_taken_from_the_next_flag() {
    for (words, flag) in [
        (&["lint", "--output"][..], "--output"),
        (&["lint", "-o"], "--output"),
        (&["lint", "--color"], "--color"),
        (&["docs", "--port"], "--port"),
        (&["docs", "--host"], "--host"),
        (
            &["build", "--bazel-startup-option"],
            "--bazel-startup-option",
        ),
        (&["lint", "--output", "--quiet"], "--output"),
        (&["lint", "--workspace", "--quiet"], "--workspace"),
        (&["upgrade", "--to", "--apply"], "--to"),
    ] {
        assert_usage(words, parse(&strings(words)).unwrap_err(), &[flag]);
    }
    for words in [&["lint", "--workspace="][..], &["lint", "--workspace", ""]] {
        assert_eq!(
            parse(&strings(words)),
            Err(ArgsError::MissingValue {
                option: "--workspace".to_owned(),
            }),
            "{words:?}"
        );
    }
}

#[test]
fn a_bad_value_names_its_flag() {
    for (words, error) in [
        (
            ["lint", "--output=yaml"],
            ArgsError::BadOutput {
                value: "yaml".to_owned(),
            },
        ),
        (
            ["lint", "-o=nope"],
            ArgsError::BadOutput {
                value: "nope".to_owned(),
            },
        ),
        (
            ["lint", "--color=bright"],
            ArgsError::BadColor {
                value: "bright".to_owned(),
            },
        ),
    ] {
        assert_eq!(parse(&strings(&words)), Err(error), "{words:?}");
    }
    for (words, flag) in [
        (&["lint", "--report=sarif"][..], "--report"),
        (&["lint", "--report==out.sarif"], "--report"),
        (&["lint", "--report=sarif="], "--report"),
        (&["docs", "--serve", "--port=0"], "--port"),
        (&["docs", "--serve", "--port=65536"], "--port"),
        (&["docs", "--serve", "--port=notanumber"], "--port"),
        (&["docs", "--serve", "--port="], "--port"),
        (&["docs", "--serve", "--host="], "--host"),
        (&["upgrade", "--to="], "--to"),
        (&["fetch", "--vendor="], "--vendor"),
        (&["init", "--accept-license="], "--accept-license"),
        (&["bench", "--max-regression=x"], "--max-regression"),
        (&["bench", "--max-regression=-1"], "--max-regression"),
        (
            &["worktree", "prune", "--download-age=36501"],
            "--download-age",
        ),
        (&["lint", "--platforms=plan9_x86_64"], "--platforms"),
    ] {
        assert_usage(words, parse(&strings(words)).unwrap_err(), &[flag]);
    }
}

#[test]
fn a_repeated_flag_keeps_its_last_value() {
    let got = parse(&strings(&[
        "lint",
        "--here",
        "--here",
        "--apply",
        "--apply",
        "--quiet",
        "--quiet",
        "--output=json",
        "--output=text",
        "--fail-on=error",
        "--fail-on=info",
    ]))
    .expect("repeats parse");
    assert!(got.here);
    assert!(got.apply);
    assert_eq!(got.output, dx_output::OutputMode::Text { quiet: true });
    assert_eq!(got.fail_on, dx_output::Threshold::Info);
    let clean = parse(&strings(&["clean", "--bazel", "--bazel"])).expect("clean repeats");
    assert!(clean.clean_bazel);
}

#[test]
fn every_switch_may_be_repeated() {
    let grammar = super::super::grammar::cli_command();
    for sub in grammar.get_subcommands() {
        let name = sub.get_name();
        for long in sub
            .get_arguments()
            .filter(|arg| matches!(arg.get_action(), clap::ArgAction::SetTrue))
            .filter_map(clap::Arg::get_long)
        {
            let flag = format!("--{long}");
            let repeated = grammar
                .clone()
                .try_get_matches_from(["dx", name, &flag, &flag]);
            assert!(
                !repeated
                    .is_err_and(|error| error.kind() == clap::error::ErrorKind::ArgumentConflict),
                "dx {name} {flag} {flag}"
            );
        }
    }
}

#[test]
fn the_grammar_and_the_registry_agree_on_output() {
    use super::super::Command;
    use clap::ValueEnum as _;
    let grammar = super::super::grammar::cli_command();
    for command in Command::value_variants() {
        let name = command.name();
        let sub = grammar
            .find_subcommand(name)
            .unwrap_or_else(|| panic!("dx {name} must be a subcommand"));
        let takes = |long| sub.get_arguments().any(|arg| arg.get_long() == Some(long));
        for long in ["workspace", "quiet", "verbose", "color"] {
            assert!(takes(long), "dx {name} takes no --{long}");
        }
        assert_eq!(takes("output"), command.supports_json(), "dx {name}");
    }
}

#[test]
fn non_utf8_argv_fails_as_invalid_scope() {
    use std::ffi::OsString;
    let raw = dx_test_scratch::non_utf8_name("", "");
    let lossy = raw.to_string_lossy().into_owned();
    assert!(raw.to_str().is_none(), "fixture must be non-UTF8");
    let argv = vec![OsString::from("lint"), raw.clone()];
    assert_eq!(
        parse(&argv),
        Err(ArgsError::InvalidScope {
            scope: lossy.clone(),
        })
    );
    let argv_second = vec![OsString::from("lint"), OsString::from("--workspace"), raw];
    assert_eq!(
        parse(&argv_second),
        Err(ArgsError::InvalidScope { scope: lossy })
    );
}
