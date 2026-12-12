use super::super::{ArgsError, Command, assert_usage};
use super::parse;
use dx_testing::cli::strings;

#[test]
fn strict_unknown_options_fail_with_whole_token() {
    for words in [
        vec!["lint", "--parallel=4"],
        vec!["lint", "-z"],
        vec!["lint", "--dry-run=yes"],
        vec!["lint", "--quiet=x"],
        vec!["clean", "--bazel=yes"],
        vec!["init", "--overwrite"],
        vec!["-"],
        vec!["lint", "--bogus"],
        vec!["lint", "--bogus=1"],
    ] {
        let token = words.last().expect("a token to reject");
        let flag = token.split('=').next().expect("a flag");
        assert_usage(&words, parse(&strings(&words)).unwrap_err(), &[flag]);
    }
}

#[test]
fn strict_missing_values_fail_with_bare_flag() {
    assert_usage(
        ["lint", "--output"],
        parse(&strings(&["lint", "--output"])).unwrap_err(),
        &["--output"],
    );
    assert_usage(
        ["lint", "--workspace", "--quiet", "format"],
        parse(&strings(&["lint", "--workspace", "--quiet", "format"])).unwrap_err(),
        &["--workspace"],
    );
    assert_eq!(
        parse(&strings(&["lint", "--workspace="])),
        Err(ArgsError::MissingValue {
            option: "--workspace".to_owned(),
        })
    );
    assert_usage(
        ["docs", "--port"],
        parse(&strings(&["docs", "--port"])).unwrap_err(),
        &["--port"],
    );
    assert_usage(
        ["docs", "--host"],
        parse(&strings(&["docs", "--host"])).unwrap_err(),
        &["--host"],
    );
    assert_usage(
        ["lint", "--color"],
        parse(&strings(&["lint", "--color"])).unwrap_err(),
        &["--color"],
    );
    assert_usage(
        ["upgrade", "--to", "--apply"],
        parse(&strings(&["upgrade", "--to", "--apply"])).unwrap_err(),
        &["--to"],
    );
}

#[test]
fn strict_hyphen_values_are_never_consumed_as_option_values() {
    assert_usage(
        ["lint", "--output", "--quiet"],
        parse(&strings(&["lint", "--output", "--quiet"])).unwrap_err(),
        &["--output"],
    );
    assert_usage(
        ["lint", "--workspace", "--quiet"],
        parse(&strings(&["lint", "--workspace", "--quiet"])).unwrap_err(),
        &["--workspace"],
    );
    assert_usage(
        ["build", "--output", "--quiet"],
        parse(&strings(&["build", "--output", "--quiet"])).unwrap_err(),
        &["--output"],
    );
}

#[test]
fn strict_bad_values_fail_with_contract_shapes() {
    assert_eq!(
        parse(&strings(&["lint", "--output=yaml"])),
        Err(ArgsError::BadOutput {
            value: "yaml".to_owned(),
        })
    );
    assert_eq!(
        parse(&strings(&["lint", "--fail-on=never"])),
        Err(ArgsError::BadFailOn {
            value: "never".to_owned(),
        })
    );
    for bad in ["sarif", "=out.sarif", "sarif="] {
        let words = ["lint", &format!("--report={bad}")];
        assert_usage(words, parse(&strings(&words)).unwrap_err(), &["report"]);
    }
    assert_eq!(
        parse(&strings(&["lint", "--color=bright"])),
        Err(ArgsError::BadColor {
            value: "bright".to_owned(),
        })
    );
    assert_usage(
        ["docs", "--serve", "--port=0"],
        parse(&strings(&["docs", "--serve", "--port=0"])).unwrap_err(),
        &["--port"],
    );
}

#[test]
fn strict_typo_suggestions_come_from_the_same_grammar() {
    for (words, needle) in [
        (vec!["lintt"], "subcommands exist"),
        (vec!["lint", "--outpt=json"], "--output"),
    ] {
        assert_usage(&words, parse(&strings(&words)).unwrap_err(), &[needle]);
    }
}

#[test]
fn strict_repeated_flags_are_last_wins() {
    for (words, command) in [
        (vec!["build", "--here", "--here"], Command::Build),
        (vec!["lint", "--quiet", "--quiet"], Command::Lint),
        (vec!["build", "-vv"], Command::Build),
        (vec!["update", "--offline", "--frozen"], Command::Update),
        (vec!["clean", "--bazel", "--bazel"], Command::Clean),
    ] {
        let got =
            parse(&strings(&words)).unwrap_or_else(|error| panic!("words: {words:?}: {error}"));
        assert_eq!(got.command, command, "words: {words:?}");
        if words == vec!["update", "--offline", "--frozen"] {
            assert!(
                got.offline && got.frozen,
                "independent policies both stay set: {words:?}"
            );
        }
    }
    assert!(
        parse(&strings(&["build", "--here", "--here"]))
            .expect("here")
            .here
    );
    assert!(parse(&strings(&["build", "-vv"])).expect("verbose").verbose);
    let err = parse(&strings(&["build", "--debug", "--release"]))
        .expect_err("repeatable flags must not weaken the build_mode conflict");
    assert_usage("build --debug --release", err, &["cannot be used with"]);
}

#[test]
fn bazel_is_not_a_command() {
    for words in [
        vec!["bazel", "status"],
        vec!["bazel", "build", "//...", "--", "--jobs=4"],
        vec!["bazel", "--help"],
    ] {
        let err = parse(&strings(&words)).expect_err("bazel is not a command");
        assert_usage(&words, err, &["unrecognized subcommand 'bazel'"]);
    }
}

#[test]
fn strict_typed_values_map_to_dx_errors_in_either_flag_order() {
    for words in [
        vec!["build", "--debug", "--release"],
        vec!["build", "--release", "--debug"],
    ] {
        assert_usage(&words, parse(&strings(&words)).unwrap_err(), &["--debug"]);
    }
    for (words, needle) in [
        (vec!["lint", "--report=sarif"], "report"),
        (vec!["lint", "--report=sarif="], "report"),
        (vec!["docs", "--serve", "--port=0"], "port"),
        (vec!["docs", "--serve", "--port=notanumber"], "port"),
        (vec!["docs", "--serve", "--port="], "port"),
        (vec!["docs", "--serve", "--host="], "host"),
        (vec!["upgrade", "--to="], "to"),
    ] {
        assert_usage(&words, parse(&strings(&words)).unwrap_err(), &[needle]);
    }
}

#[test]
fn strict_here_conflicts_stay_imperative_and_ordered() {
    for words in [
        vec!["lint", "--here", "//pkg:target"],
        vec!["build", "--here", "//pkg:target"],
        vec!["security", "--here", "//pkg:target"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::ConflictingHere),
            "words: {words:?}"
        );
    }
    assert!(
        matches!(
            parse(&strings(&["status", "--here", "//pkg:target"])),
            Err(ArgsError::UnsupportedOption {
                command: _command,
                option: _option
            })
        ),
        "the command gate must outrank the scope conflict"
    );
}

#[test]
fn strict_help_verb_redirects_to_generated_help() {
    for words in [vec!["Help"], vec!["HELP"]] {
        assert_usage(&words, parse(&strings(&words)).unwrap_err(), &[words[0]]);
    }
    for words in [vec!["help"], vec!["help", "lint"], vec!["help", "status"]] {
        match parse(&strings(&words)) {
            Err(ArgsError::Help { text }) => {
                if words.len() > 1 {
                    assert!(
                        text.contains(words[1]),
                        "words: {words:?}: help missing command"
                    );
                } else {
                    assert!(text.contains("Commands:"), "words: {words:?}");
                }
            }
            other => panic!("words: {words:?}: want Help, got {other:?}"),
        }
    }
    let verb = match parse(&strings(&["help", "lint"])) {
        Err(ArgsError::Help { text }) => text,
        other => panic!("help lint: want Help, got {other:?}"),
    };
    let flag = match parse(&strings(&["lint", "--help"])) {
        Err(ArgsError::Help { text }) => text,
        other => panic!("lint --help: want Help, got {other:?}"),
    };
    assert_eq!(verb, flag, "help verb must redirect to per-command help");
    for switch in ["--help", "-h"] {
        match parse(&strings(&[switch])) {
            Err(ArgsError::Help { text: _text }) => {}
            other => panic!("{switch}: want Help, got {other:?}"),
        }
    }
    for argv in [
        vec!["lint", "--help"],
        vec!["--help", "lint"],
        vec!["clean", "-h"],
    ] {
        match parse(&strings(&argv)) {
            Err(ArgsError::Help { text: _text }) => {}
            other => panic!("{argv:?}: want Help, got {other:?}"),
        }
    }
}

#[test]
fn strict_help_is_generated_from_the_same_grammar() {
    const GLOBAL_LONGS: [&str; 4] = ["workspace", "quiet", "verbose", "color"];
    use clap::ValueEnum as _;
    let text = match parse(&strings(&["--help"])) {
        Err(ArgsError::Help { text }) => text,
        other => panic!("want Help, got {other:?}"),
    };
    for needle in ["dx", "lint", "build", "--output", "Exit codes"] {
        assert!(text.contains(needle), "top help missing {needle:?}");
    }
    for command in Command::value_variants() {
        assert!(
            text.contains(command.name()),
            "top help missing command {:?}",
            command.name()
        );
    }
    let grammar = super::super::grammar::cli_command();
    for command in Command::value_variants() {
        let sub = grammar
            .find_subcommand(command.name())
            .unwrap_or_else(|| panic!("dx {} must be a subcommand", command.name()));
        for long in GLOBAL_LONGS {
            assert!(
                sub.get_arguments().any(|arg| arg.get_long() == Some(long)),
                "dx {} grammar missing --{long}",
                command.name()
            );
        }
        assert_eq!(
            sub.get_arguments()
                .any(|arg| arg.get_long() == Some("output")),
            command.supports_json(),
            "dx {} grammar and registry disagree on --output",
            command.name()
        );
    }
    for needle in ["NO_COLOR", "BUILD_WORKSPACE_DIRECTORY", "Environment:"] {
        assert!(text.contains(needle), "top help missing env {needle:?}");
    }
    for argv in [vec!["lint", "--help"], vec!["status", "--help"]] {
        let text_second = match parse(&strings(&argv)) {
            Err(ArgsError::Help { text: help }) => help,
            other => panic!("{argv:?}: want Help, got {other:?}"),
        };
        for needle in ["Usage:", "Scopes:", "Exit codes:", "Output:"] {
            assert!(text_second.contains(needle), "{argv:?}: missing {needle:?}");
        }
        for long in GLOBAL_LONGS {
            assert!(
                text_second.contains(&format!("--{long}")),
                "{argv:?}: missing --{long}"
            );
        }
    }
}

#[test]
fn strict_known_flags_on_wrong_commands_fail_as_unsupported() {
    for words in [
        vec!["build", "--serve"],
        vec!["lint", "--serve"],
        vec!["build", "--port=8080"],
        vec!["build", "--host=example.test"],
        vec!["build", "--open"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: _option
                })
            ),
            "words: {words:?} must fail as unsupported, got {:?}",
            parse(&strings(&words))
        );
    }
}

#[test]
fn strict_every_command_help_pins_usage_scopes_exits_output() {
    use clap::ValueEnum as _;
    for command in Command::value_variants() {
        let argv: Vec<String> = strings(&[command.name(), "--help"]);
        let text = match parse(&argv) {
            Err(ArgsError::Help { text }) => text,
            other => panic!("{:?}: want Help, got {other:?}", command.name()),
        };
        for needle in ["Usage:", "Scopes:", "Exit codes:", "Output:"] {
            assert!(
                text.contains(needle),
                "{:?}: missing {needle:?}",
                command.name()
            );
        }
        let usage = format!("Usage: dx {} ", command.name());
        assert!(
            text.contains(&usage),
            "{:?}: usage line must name the command itself",
            command.name()
        );
    }
}

#[cfg(unix)]
fn non_utf8_arg() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt as _;
    std::ffi::OsString::from_vec(vec![0xff])
}

#[cfg(windows)]
fn non_utf8_arg() -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt as _;
    std::ffi::OsString::from_wide(&[0xd800])
}

#[test]
fn strict_non_utf8_argv_fails_as_invalid_scope() {
    use std::ffi::OsString;
    let raw = non_utf8_arg();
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

#[test]
fn init_rejects_profile() {
    drop(parse(&strings(&["init", "--profile=strict"])).unwrap_err());
}
