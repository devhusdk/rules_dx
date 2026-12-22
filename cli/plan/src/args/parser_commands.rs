use super::super::command::owners::BUILD_MODE_OWNERS;
use super::super::scope_error;
use super::super::{ArgsError, Command, OperationMode, assert_usage};
use super::parse;
use crate::plan::rules_dx_label;
use clap::ValueEnum as _;
use core::iter;
use dx_output::{OutputMode, Threshold};
use dx_testing::cli::strings;

fn assert_unsupported(words: &[&str], option: &str) {
    match parse(&strings(words)).expect_err("must be rejected") {
        ArgsError::UnsupportedOption {
            command,
            option: got,
        } => {
            assert_eq!(command, words[0], "{words:?}");
            assert_eq!(got, option, "{words:?}");
        }
        other => panic!("words: {words:?}: want UnsupportedOption, got {other:?}"),
    }
}

const OWNED_OPTIONS: [(&str, &[&str], &[&str]); 11] = [
    ("--all-platforms", &["--all-platforms"], &["build"]),
    ("--breaking-against", &["--breaking-against"], &["lint"]),
    (
        "--plan-only",
        &["//pkg/...", "--plan-only"],
        &["build", "test", "coverage"],
    ),
    ("--online", &["--online"], &["lint"]),
    (
        "--platform",
        &["--platform=linux_x86_64"],
        &["build", "test", "coverage", "run"],
    ),
    ("--platforms", &["--platforms=linux_x86_64"], &["lint"]),
    (
        "--include-edits",
        &["--include-edits", "--output=json"],
        &["lint", "typecheck", "format", "check"],
    ),
    ("--serve", &["--serve"], &["docs"]),
    ("--port", &["--serve", "--port=8080"], &["docs"]),
    ("--host", &["--serve", "--host=127.0.0.1"], &["docs"]),
    ("--open", &["--serve", "--open"], &["docs"]),
];

type RegistryGate = (&'static str, fn(Command) -> bool, &'static [&'static str]);

const REGISTRY_GATES: [RegistryGate; 5] = [
    ("--fail-on", Command::supports_fail_on, &["--fail-on=info"]),
    (
        "--fail-on",
        Command::supports_fail_on,
        &["--fail-on=warning"],
    ),
    ("--fail-on", Command::supports_fail_on, &["--fail-on=error"]),
    (
        "--debug",
        |cmd| BUILD_MODE_OWNERS.contains(&cmd),
        &["--debug"],
    ),
    (
        "--release",
        |cmd| BUILD_MODE_OWNERS.contains(&cmd),
        &["--release"],
    ),
];

type OutputSwitch = (&'static str, &'static str, fn(Command) -> bool);

const OUTPUT_MODES: [OutputSwitch; 2] = [
    ("--output=json", "json", Command::supports_json),
    ("--diff", "diff", Command::supports_diff),
];

#[test]
fn command_option_ownership_rejects_every_unsupported_surface() {
    for command in [
        "security", "license", "update", "upgrade", "docs", "status", "init",
    ] {
        let base = match command {
            "upgrade" => vec![command, "--to=2.0.0"],
            _ => vec![command],
        };
        for option in ["--fail-on=error", "--report=junit=report.xml", "--bazel"] {
            let supported = match option {
                "--fail-on=error" => matches!(command, "security" | "license" | "update"),
                "--report=junit=report.xml" => command == "security" || command == "license",
                _ => false,
            };
            if supported {
                continue;
            }
            let mut words = base.clone();
            words.push(option);
            let want = option
                .strip_prefix("--fail-on=")
                .map_or(option, |_| "--fail-on");
            assert_unsupported(&words, want);
        }
        if !matches!(command, "generate" | "docs" | "security") {
            let mut words = base.clone();
            words.extend(["--", "--keep_going"]);
            assert_unsupported(&words, "--");
        }
    }
    assert_usage(
        ["upgrade", "--to="],
        parse(&strings(&["upgrade", "--to="])).expect_err("empty --to"),
        &["invalid value '' for '--to <TO>'"],
    );
    for command in ["lint", "build", "clean", "coverage"] {
        let words = [command, "--pin=1.0.0"];
        assert_usage(
            words,
            parse(&strings(&words)).expect_err("--pin"),
            &["unexpected argument '--pin' found"],
        );
    }
    assert_unsupported(&["status", "extra"], "extra");
    assert_unsupported(&["init", "one", "two"], "two");
    assert_eq!(
        parse(&strings(&["watch"])).expect_err("bare watch"),
        ArgsError::MissingValue {
            option: "<build|test|run|lint|typecheck|format|check>".to_owned()
        }
    );
    for command in ["docs", "generate"] {
        assert_eq!(
            parse(&strings(&[command, ":relative"])).expect_err("relative label"),
            ArgsError::RelativeLabel {
                scope: ":relative".to_owned()
            }
        );
    }
    for command in ["docs", "security", "update"] {
        assert_eq!(
            parse(&strings(&[command, ""])).expect_err("empty scope"),
            ArgsError::EmptyScope
        );
    }
    assert_usage(
        ["--bazel", "bazel", "status"],
        parse(&strings(&["--bazel", "bazel", "status"])).expect_err("leading --bazel"),
        &["unexpected argument '--bazel' found"],
    );
}

fn required_words(name: &str) -> &'static [&'static str] {
    match name {
        "upgrade" => &["--to=2.0.0"],
        "run" | "deploy" => &["//:demo"],
        "watch" => &["run", "//:demo"],
        "completion" => &["bash"],
        _ => &[],
    }
}

fn owned_option_words(command: Command, argv: &[&str]) -> Vec<String> {
    let name = command.name();
    iter::once(name)
        .chain(required_words(name).iter().copied())
        .chain(argv.iter().copied())
        .map(ToOwned::to_owned)
        .collect()
}

#[test]
fn an_owned_option_is_accepted_only_by_its_owner() {
    for command in Command::value_variants() {
        let command_second = *command;
        for (option, argv, owners) in OWNED_OPTIONS {
            let words = owned_option_words(command_second, argv);
            match parse(&words) {
                Ok(_) => assert!(
                    owners.contains(&command_second.name()),
                    "dx {} accepts {option}, which {owners:?} own: {words:?}",
                    command_second.name()
                ),
                Err(
                    ArgsError::UnsupportedOption { option: named, .. }
                    | ArgsError::UnknownOption { option: named },
                ) => {
                    assert!(
                        !owners.contains(&command_second.name()),
                        "dx {} owns {option} but rejects it: {words:?}",
                        command_second.name()
                    );
                    if argv.len() == 1 {
                        assert_eq!(
                            named,
                            option,
                            "dx {} rejects {words:?} as {named}, which names another option",
                            command_second.name()
                        );
                    }
                }
                Err(error) => panic!("dx {words:?} failed with {error} instead of naming {option}"),
            }
        }
    }
}

#[test]
fn include_edits_needs_json_output() {
    for command in ["lint", "typecheck", "format", "check"] {
        for output in [None, Some("--output=text"), Some("--diff")] {
            let mut words = vec![command, "--include-edits"];
            words.extend(output);
            match parse(&strings(&words)) {
                Err(ArgsError::NeedsJson { option }) => assert_eq!(option, "--include-edits"),
                other => panic!("dx {words:?} gave {other:?} instead of NeedsJson"),
            }
        }
        let words = [command, "--include-edits", "--output=json"];
        let invocation = parse(&strings(&words)).expect("json accepts --include-edits");
        assert!(invocation.include_edits, "{words:?}");
        let invocation_second =
            parse(&strings(&[command, "--output=json"])).expect("json alone parses");
        assert!(!invocation_second.include_edits, "{command}");
    }
}

#[test]
fn unsafe_needs_apply_or_diff() {
    for command in ["lint", "typecheck", "format", "check"] {
        match parse(&strings(&[command, "--unsafe"])) {
            Err(ArgsError::UnsafeNeedsFixes) => {}
            other => panic!("dx {command} --unsafe gave {other:?} instead of UnsafeNeedsFixes"),
        }
        for fixes in ["--apply", "--diff"] {
            let invocation =
                parse(&strings(&[command, fixes, "--unsafe"])).expect("--unsafe with fixes");
            assert!(invocation.unsafe_fixes, "{command} {fixes}");
        }
        let invocation = parse(&strings(&[command, "--apply"])).expect("--apply alone parses");
        assert!(!invocation.unsafe_fixes, "{command}");
    }
    assert!(matches!(
        parse(&strings(&["watch", "lint", "--unsafe"])),
        Err(ArgsError::UnsafeNeedsFixes)
    ));
}

#[test]
fn a_global_gate_is_accepted_exactly_where_the_registry_declares() {
    for command in Command::value_variants() {
        let command_second = *command;
        for (flag, supported, argv) in REGISTRY_GATES {
            let words = owned_option_words(command_second, argv);
            match parse(&words) {
                Ok(_) => assert!(
                    supported(command_second),
                    "dx {} accepts {flag} but the registry says it does not: {words:?}",
                    command_second.name()
                ),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: named,
                }) => {
                    assert_eq!(
                        named,
                        flag,
                        "dx {} rejects {words:?} as {named}, which names another option",
                        command_second.name()
                    );
                    assert!(
                        !supported(command_second),
                        "dx {} rejects {flag} but the registry says it accepts it: {words:?}",
                        command_second.name()
                    );
                }
                Err(error) => panic!("dx {words:?} failed with {error} instead of naming {flag}"),
            }
        }
    }
}

#[test]
fn an_output_mode_is_gated_exactly_where_the_registry_declares_it() {
    for command in Command::value_variants() {
        let command_second = *command;
        for (flag, name, supported) in OUTPUT_MODES {
            let words = match command_second {
                Command::Watch => strings(&["watch", "lint", flag]),
                Command::Security
                | Command::License
                | Command::Lint
                | Command::Typecheck
                | Command::Format
                | Command::Generate
                | Command::Build
                | Command::Test
                | Command::Coverage
                | Command::Bench
                | Command::Run
                | Command::Deploy
                | Command::Check
                | Command::Clean
                | Command::Lock
                | Command::Update
                | Command::Sync
                | Command::Init
                | Command::Upgrade
                | Command::Status
                | Command::Completion
                | Command::Docs
                | Command::Worktree
                | Command::Fuzz
                | Command::Config
                | Command::Fetch
                | Command::Explain => owned_option_words(command_second, &[flag]),
            };
            match parse(&words) {
                Ok(got) => {
                    assert!(
                        supported(command_second),
                        "dx {} accepts {flag}, which the registry says it does not: {words:?}",
                        command_second.name()
                    );
                    let expected = if name == "diff" {
                        OutputMode::Diff
                    } else {
                        OutputMode::Json
                    };
                    assert_eq!(
                        got.output,
                        expected,
                        "dx {} {words:?}",
                        command_second.name()
                    );
                }
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option,
                }) => {
                    assert_eq!(
                        option,
                        flag,
                        "dx {} rejects {words:?} as {option}, which names another option",
                        command_second.name()
                    );
                    assert!(
                        !supported(command_second),
                        "dx {} rejects {flag} but the registry says it accepts it: {words:?}",
                        command_second.name()
                    );
                }
                Err(error) => panic!("dx {words:?} failed with {error} instead of naming {flag}"),
            }
        }
    }
}

#[test]
fn a_build_mode_flag_is_advertised_exactly_for_the_build_mode_owners() {
    use super::super::command::owners::BUILD_MODE_OWNERS;
    for command in Command::value_variants() {
        let flags = super::super::grammar::advertised_flags(*command);
        for flag in ["debug", "release"] {
            assert_eq!(
                flags.iter().any(|name| name == flag),
                BUILD_MODE_OWNERS.contains(command),
                "dx {} --{flag} help must match the build_mode owners",
                command.name()
            );
        }
    }
}

#[test]
fn every_command_rejects_empty_and_relative_scopes() {
    for command in Command::value_variants() {
        let command_second = *command;
        for scope in ["", ":target"] {
            let words = vec![command_second.name(), scope];
            assert_eq!(
                parse(&strings(&words)),
                Err(scope_error(scope)),
                "dx {} must reject the scope through the shared check: {words:?}",
                command_second.name()
            );
        }
    }
}

#[test]
fn update_with_a_selector_and_a_version_edits_that_package() {
    for (words, edits) in [
        (vec!["update", "cargo:anyhow", "1.2.3"], true),
        (
            vec!["update", "github-actions:actions/checkout", "v4"],
            true,
        ),
        (vec!["update", "maven:junit:junit", "4.13.3"], true),
        (
            vec!["update", "github-actions:actions/checkout", "deadbeefcafe"],
            true,
        ),
        (vec!["update"], false),
        (vec!["update", "cargo:anyhow"], false),
        (vec!["update", "cargo", "npm"], false),
        (vec!["update", "cargo:anyhow", "1.2.3", "npm:react"], false),
        (vec!["update", "cargo:anyhow", "//a:b"], false),
    ] {
        let got = parse(&strings(&words)).expect("parse update");
        assert_eq!(got.command, Command::Update);
        assert_eq!(got.edits_version(), edits, "{words:?}");
    }
    drop(parse(&strings(&["upgrade", "cargo:anyhow", "1.2.3"])).unwrap_err());
}

#[test]
fn upgrade_needs_a_to_version() {
    let upgrade_ok = parse(&strings(&["upgrade", "--to=2.0.0"])).expect("upgrade parses");
    assert_eq!(upgrade_ok.command, Command::Upgrade);
    assert_eq!(upgrade_ok.to, Some("2.0.0".to_owned()));
    assert_eq!(
        parse(&strings(&["build", "//a:one", "--to=2.0.0"])),
        Err(ArgsError::UnsupportedOption {
            command: "build",
            option: "--to".to_owned(),
        })
    );
}

#[test]
fn upgrade_needs_to_with_no_scopes() {
    let got = parse(&strings(&["upgrade", "--to=2.0.0"])).expect("parse upgrade");
    assert_eq!(got.command, Command::Upgrade);
    assert!(got.command.is_adoption());
    assert!(got.command.supports_json());
    assert_eq!(
        parse(&strings(&["upgrade", "--apply"])).map(|parsed| parsed.to),
        Ok(None)
    );
    assert_eq!(
        parse(&strings(&["upgrade", "--to=2.0.0", "//a:one"])),
        Err(ArgsError::UnsupportedOption {
            command: "upgrade",
            option: "//a:one".to_owned(),
        })
    );
    assert_eq!(
        parse(&strings(&["upgrade", "--to=2.0.0", "--diff"])),
        Err(ArgsError::UnsupportedOption {
            command: "upgrade",
            option: "--diff".to_owned(),
        })
    );
    let json = parse(&strings(&["upgrade", "--to=2.0.0", "--output=json"])).expect("upgrade json");
    assert_eq!(json.output, OutputMode::Json);
}

#[test]
fn run_rejects_machine_output_and_reports() {
    let got = parse(&strings(&["run", "//app:bin", "--output=json"])).expect("run json");
    assert_eq!(got.output, OutputMode::Json);
    assert!(got.command.supports_json());
    assert_eq!(
        parse(&strings(&["run", "//app:bin", "--diff"])),
        Err(ArgsError::UnsupportedOption {
            command: "run",
            option: "--diff".to_owned(),
        })
    );
    assert_eq!(
        parse(&strings(&["run", "--report=junit=out.xml"])),
        Err(ArgsError::UnsupportedOption {
            command: "run",
            option: "--report=junit=out.xml".to_owned(),
        })
    );
    let got_second =
        parse(&strings(&["run", "//app:bin", "--", "--port=8080"])).expect("parse run");
    assert_eq!(got_second.command, Command::Run);
    assert_eq!(got_second.targets, vec!["//app:bin".to_owned()]);
    assert_eq!(got_second.app_args(), ["--port=8080".to_owned()]);
    assert_eq!(got_second.bazel_options, Vec::<String>::new());
}

#[test]
fn run_bazel_options_route_apart_from_app_args() {
    let got = parse(&strings(&[
        "run",
        "--bazel-option=--jobs=4",
        "--bazel-option",
        "--config=ci",
        "//app:bin",
    ]))
    .expect("parse run");
    assert_eq!(got.bazel_options, strings(&["--jobs=4", "--config=ci"]));
    assert_eq!(got.app_args().len(), 0);
    let got_second = parse(&strings(&["run", "//a", "--", "--bazel-option=x"])).expect("app arg");
    assert_eq!(got_second.bazel_options, Vec::<String>::new());
    assert_eq!(got_second.app_args(), strings(&["--bazel-option=x"]));
    let got_third = parse(&strings(&[
        "run",
        "--bazel-option=--config=x",
        "//a",
        "--",
        "--y",
    ]))
    .expect("both");
    assert_eq!(got_third.bazel_options, strings(&["--config=x"]));
    assert_eq!(got_third.app_args(), strings(&["--y"]));
    for command in ["build", "deploy", "watch"] {
        assert!(
            matches!(
                parse(&strings(&[command, "--bazel-option=--jobs=4", "//a"])),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: _option
                })
            ),
            "{command}"
        );
    }
}

#[test]
fn output_contract_has_no_silent_ignore() {
    for command in [
        "lint",
        "typecheck",
        "format",
        "generate",
        "build",
        "test",
        "coverage",
        "run",
        "check",
        "security",
        "license",
        "update",
        "clean",
        "sync",
        "docs",
    ] {
        let got = parse(&strings(&[command, "--output=json"])).expect("json capable");
        assert_eq!(got.output, OutputMode::Json, "command: {command}");
        assert!(got.command.supports_json(), "command: {command}");
    }
    let got = parse(&strings(&[
        "update",
        "cargo:anyhow",
        "1.2.3",
        "--output=json",
    ]))
    .expect("update version json");
    assert_eq!(got.output, OutputMode::Json);
    assert!(got.command.supports_json());
    let got_second =
        parse(&strings(&["upgrade", "--to=2.0.0", "--output=json"])).expect("upgrade json");
    assert_eq!(got_second.output, OutputMode::Json);
    assert!(got_second.command.supports_json());
    let got_third = parse(&strings(&["status", "--output=json"])).expect("status json");
    assert_eq!(got_third.output, OutputMode::Json);
    assert!(Command::Status.supports_json());
    for (words, want) in [
        (vec!["watch", "test", "--output=json"], OutputMode::Json),
        (vec!["watch", "build", "-o", "json"], OutputMode::Json),
        (vec!["watch", "lint", "--diff"], OutputMode::Diff),
        (vec!["watch", "check", "--diff"], OutputMode::Diff),
        (vec!["watch", "--diff", "format"], OutputMode::Diff),
    ] {
        let got_fourth = parse(&strings(&words)).expect("the wrapped command takes the mode");
        assert_eq!(got_fourth.command, Command::Watch, "{words:?}");
        assert_eq!(got_fourth.output, want, "{words:?}");
    }
    for command in ["lint", "typecheck", "format", "generate", "check"] {
        let got_fifth = parse(&strings(&[command, "--diff"])).expect("diff capable");
        assert_eq!(got_fifth.output, OutputMode::Diff, "command: {command}");
        assert!(got_fifth.command.supports_diff(), "command: {command}");
    }
    for words in [
        vec!["clean", "--diff"],
        vec!["sync", "--diff"],
        vec!["run", "//app:bin", "--diff"],
        vec!["init", "proj", "--diff"],
        vec!["watch", "build", "--diff"],
        vec!["watch", "run", "//app:bin", "--diff"],
        vec!["completion", "bash", "--output=json"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: _option
                })
            ),
            "words: {words:?}"
        );
    }
    for words in [
        vec!["build", "//a:one", "--diff"],
        vec!["test", "//a:one", "--diff"],
        vec!["coverage", "--diff"],
        vec!["run", "//a:one", "--diff"],
        vec!["security", "--diff"],
        vec!["license", "--diff"],
        vec!["update", "--diff"],
        vec!["status", "--diff"],
        vec!["clean", "--diff"],
        vec!["sync", "--diff"],
        vec!["docs", "--diff"],
        vec!["update", "cargo:anyhow", "1.2.3", "--diff"],
        vec!["upgrade", "--to=2.0.0", "--diff"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::UnsupportedOption {
                command: words[0],
                option: "--diff".to_owned(),
            }),
            "words: {words:?}"
        );
    }
}

#[test]
fn bazel_is_an_unknown_command() {
    for (words, needle) in [
        (
            vec!["bazel", "build", "//...", "--", "--jobs=4"],
            "unrecognized subcommand 'bazel'",
        ),
        (vec!["bazel", "--jobs=4"], "unrecognized subcommand 'bazel'"),
        (
            vec!["--output=json", "bazel", "status"],
            "unexpected argument '--output'",
        ),
    ] {
        let err = parse(&strings(&words)).expect_err("bazel is not a command");
        assert_usage(&words, err, &[needle]);
    }
}

#[test]
fn and_coverage_keep_test_arg_passthrough_verbatim() {
    for command in ["test", "coverage"] {
        let got = parse(&strings(&[
            command,
            "//a:one",
            "--",
            "--test_arg=--exact",
            "--test_arg",
            "case with spaces h\u{e9}llo",
            "--test_filter=unit",
        ]))
        .expect("parse");
        assert_eq!(
            got.bazel_options,
            strings(&[
                "--test_arg=--exact",
                "--test_arg",
                "case with spaces h\u{e9}llo",
                "--test_filter=unit",
            ]),
            "{command}"
        );
    }
}

#[test]
fn version_flags_stay_with_their_commands() {
    for words in [
        vec!["status", "--serve"],
        vec!["test", "//a:one", "--to=0.1.0"],
        vec!["lint", "--serve"],
        vec!["status", "--to=0.1.0"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: _option
                })
            ),
            "words: {words:?}"
        );
    }
}

#[test]
fn check_defaults_to_check_and_applies_only_with_apply() {
    for command in ["lint", "typecheck", "format", "check"] {
        let bare = parse(&strings(&[command])).expect("bare parses");
        assert!(!bare.applies(), "{command} checks without --apply");
        assert_eq!(bare.operation(), OperationMode::Check, "{command}");
        let applied = parse(&strings(&[command, "--apply"])).expect("apply parses");
        assert!(applied.applies(), "{command}");
    }
}

#[test]
fn docs_check_serve_port_parse() {
    let got = parse(&strings(&["docs"])).expect("bare docs parses");
    assert_eq!(got.command, Command::Docs);
    assert!(!got.serve);
    assert_eq!(got.port, None);
    assert_eq!(got.host, None);
    assert!(!got.open);
    let got_second = parse(&strings(&["docs", "--serve"])).expect("serve parses");
    assert!(got_second.serve);
    assert_eq!(got_second.port, None);
    let got_third = parse(&strings(&["docs", "--serve", "--port=8080"])).expect("port parses");
    assert!(got_third.serve);
    assert_eq!(got_third.port, Some(8080));
    let got_fourth = parse(&strings(&["docs", "--serve", "--port", "9000"])).expect("split port");
    assert!(got_fourth.serve);
    assert_eq!(got_fourth.port, Some(9000));
    let got_fifth =
        parse(&strings(&["docs", "--serve", "--host=example.test"])).expect("host parses");
    assert_eq!(got_fifth.host, Some("example.test".to_owned()));
    let got_sixth =
        parse(&strings(&["docs", "--serve", "--host", "example.test"])).expect("split host");
    assert_eq!(got_sixth.host, Some("example.test".to_owned()));
    let got_seventh = parse(&strings(&["docs", "--serve", "--open"])).expect("open parses");
    assert!(got_seventh.open);
    for words in [
        vec!["docs", "--port=8080"],
        vec!["docs", "--port"],
        vec!["docs", "--port=notanumber"],
        vec!["docs", "--port="],
        vec!["docs", "--port=0"],
        vec!["docs", "--host=example.test"],
        vec!["docs", "--host"],
        vec!["docs", "--host="],
        vec!["docs", "--open"],
        vec!["build", "--serve"],
        vec!["lint", "--serve"],
        vec!["build", "--port=8080"],
        vec!["build", "--host=example.test"],
        vec!["build", "--open"],
        vec!["docs", "--fail-on=error"],
        vec!["docs", "--report=sarif=out.sarif"],
        vec!["docs", "--to=0.1.0"],
        vec!["docs", "--diff"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    option: _detail,
                    ..
                } | ArgsError::MissingValue { option: _detail }
                    | ArgsError::UnknownOption { option: _detail }
                    | ArgsError::Usage { text: _detail })
            ),
            "words: {words:?}"
        );
    }
    let got_eighth =
        parse(&strings(&["docs", "--", "--jobs=4"])).expect("docs forwards command options");
    assert_eq!(got_eighth.bazel_options, strings(&["--jobs=4"]));
    let got_ninth = parse(&strings(&["docs", "--", "--config=ci"])).expect("docs forwards");
    assert_eq!(got_ninth.bazel_options, strings(&["--config=ci"]));
}

#[test]
fn color_parses_globally_with_bad_values_rejected() {
    use dx_output::ColorMode;
    let got = parse(&strings(&["lint"])).expect("default color");
    assert_eq!(got.color, ColorMode::Auto);
    let got_second = parse(&strings(&["lint", "--color=never"])).expect("never parses");
    assert_eq!(got_second.color, ColorMode::Never);
    let got_third = parse(&strings(&["lint", "--color=always"])).expect("always parses");
    assert_eq!(got_third.color, ColorMode::Always);
    assert_eq!(
        parse(&strings(&["lint", "--color=bright"])),
        Err(ArgsError::BadColor {
            value: "bright".to_owned(),
        })
    );
    assert_usage(
        ["lint", "--color"],
        parse(&strings(&["lint", "--color"])).unwrap_err(),
        &["--color"],
    );
}

#[test]
fn managed_commands_parse_repo_and_exact_scopes() {
    {
        let command = "sync";
        let got = parse(&strings(&[command])).expect("parse");
        assert!(got.command.is_managed());
        assert_eq!(got.targets, Vec::<String>::new());
        assert_eq!(got.bazel_options, Vec::<String>::new());
        let got_second =
            parse(&strings(&[command, "//a:one", "--", "--jobs=4"])).expect("scoped parse");
        assert_eq!(got_second.targets, strings(&["//a:one"]));
        assert_eq!(got_second.bazel_options, strings(&["--jobs=4"]));
        let got_third = parse(&strings(&[command, "@repo//pkg:lib"])).expect("external label");
        assert_eq!(got_third.targets, strings(&["@repo//pkg:lib"]));
    }
    assert_eq!(
        parse(&strings(&["sync", "//a:one", "//b:two"])),
        Err(ArgsError::UnsupportedOption {
            command: "sync",
            option: "//b:two".to_owned(),
        })
    );
    for words in [
        vec!["sync", "//a/..."],
        vec!["sync", ":target"],
        vec!["sync", ""],
    ] {
        let outcome = parse(&strings(&words));
        assert!(
            matches!(outcome, Err(ArgsError::EmptyScope))
                || matches!(
                    outcome,
                    Err(ArgsError::RelativeLabel { scope: _detail }
                        | ArgsError::InvalidScope { scope: _detail }
                        | ArgsError::UnknownOption { option: _detail }
                        | ArgsError::Usage { text: _detail })
                ),
            "words: {words:?}"
        );
    }
    for words in [
        vec!["sync", "--fail-on=error"],
        vec!["sync", "--report=sarif=out.sarif"],
        vec!["sync", "--to=0.1.0"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    command: _command,
                    option: _option
                })
            ),
            "words: {words:?}"
        );
    }
    {
        let command = "sync";
        let got = parse(&strings(&[command])).expect("bare parses");
        assert_eq!(got.operation(), OperationMode::Apply);
        assert!(got.applies());
        drop(parse(&strings(&[command, "--apply"])).unwrap_err());
    }
}

#[test]
fn owners_deps_and_why_are_unknown_commands() {
    for words in [
        vec!["owners", "//a:one"],
        vec!["deps", "--configured", "//a:one"],
        vec!["why", "src/a.rs", "//a:one"],
    ] {
        let err = parse(&strings(&words)).expect_err("command was removed");
        assert_usage(&words, err, &["unrecognized subcommand", words[0]]);
    }
}

#[test]
fn init_has_no_overwrite_flag() {
    for words in [
        vec!["init", "--overwrite"],
        vec!["init", "--overwrite", "demo"],
    ] {
        assert_usage(
            &words,
            parse(&strings(&words)).unwrap_err(),
            &["--overwrite"],
        );
    }
}

#[test]
fn watch_takes_here_as_the_wrapped_command_does() {
    let got = parse(&strings(&["watch", "test", "--here"])).expect("here parses");
    assert_eq!(got.command, Command::Watch);
    assert!(got.here);
    assert_eq!(got.targets, vec!["test".to_owned()]);
    assert!(matches!(
        parse(&strings(&["watch", "run", "//:demo", "--here"])),
        Err(ArgsError::UnsupportedOption { command: _command, option }) if option == "--here"
    ));
}

#[test]
fn watch_defers_fail_on_to_the_wrapped_command() {
    let got = parse(&strings(&["watch", "lint", "--fail-on=error"])).expect("fail-on parses");
    assert_eq!(got.command, Command::Watch);
    assert_eq!(got.fail_on, Threshold::Error);
    assert_eq!(got.targets[0], "lint");
    assert!(matches!(
        parse(&strings(&["watch", "build", "--fail-on=error"])),
        Err(ArgsError::UnsupportedOption { command, option })
            if command == "build" && option == "--fail-on"
    ));
    assert!(matches!(
        parse(&strings(&["watch", "--fail-on=error"])),
        Err(ArgsError::MissingValue { option: _option })
    ));
    let got_second = parse(&strings(&["watch", "docs", "--fail-on=error"]))
        .expect("the runtime rejects a non-watchable target");
    assert_eq!(got_second.targets[0], "docs");
}

#[test]
fn here_selects_cwd_scope_only_via_explicit_flag() {
    for command in [
        "security",
        "license",
        "lint",
        "typecheck",
        "format",
        "generate",
        "build",
        "test",
        "coverage",
        "check",
        "docs",
    ] {
        let got = parse(&strings(&[command, "--here"])).expect("here parses");
        assert!(got.here, "command: {command}");
        assert!(got.targets.is_empty(), "command: {command}");
        assert!(got.command.supports_here(), "command: {command}");
        let err = parse(&strings(&[command, "--cwd"])).expect_err("--cwd is not a flag");
        assert_usage(command, err, &["unexpected argument '--cwd'"]);
        let bare = parse(&strings(&[command])).expect("bare parses");
        assert!(!bare.here, "command: {command}");
        assert!(bare.targets.is_empty(), "command: {command}");
    }
    for words in [
        vec!["build", "--here", "//a:one"],
        vec!["lint", "src/a.py", "--here"],
        vec!["test", "--here", "//..."],
        vec!["security", "--here", "//a:one"],
        vec!["license", "cli/cli", "--here"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::ConflictingHere),
            "words: {words:?}"
        );
    }
    for words in [
        vec!["clean", "--here"],
        vec!["update", "--here"],
        vec!["update", "cargo:anyhow", "1.2.3", "--here"],
        vec!["sync", "--here"],
        vec!["run", "//app:bin", "--here"],
        vec!["deploy", "//app:bin", "--here"],
        vec!["status", "--here"],
        vec!["completion", "bash", "--here"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::UnsupportedOption {
                command: words[0],
                option: "--here".to_owned(),
            }),
            "words: {words:?}"
        );
    }
}

#[test]
fn completion_takes_exactly_one_shell() {
    let plain = parse(&strings(&["completion", "bash"])).expect("plain renders");
    assert_eq!(plain.command, Command::Completion);
    assert_eq!(plain.targets, vec!["bash".to_owned()]);
    assert_eq!(
        parse(&strings(&["completion", "bash", "zsh"])),
        Err(ArgsError::UnsupportedOption {
            command: "completion",
            option: "zsh".to_owned(),
        })
    );
    assert_eq!(
        parse(&strings(&["completion"])),
        Err(ArgsError::MissingValue {
            option: "<shell>".to_owned(),
        })
    );
}

#[test]
fn explain_takes_at_most_one_code() {
    let bare = parse(&strings(&["explain"])).expect("no code lists them all");
    assert_eq!(bare.targets, Vec::<String>::new());
    let one = parse(&strings(&["explain", "lock_stale"])).expect("one code");
    assert_eq!(one.command, Command::Explain);
    assert_eq!(one.targets, vec!["lock_stale".to_owned()]);
    assert_eq!(
        parse(&strings(&["explain", "lock_stale", "disk_full"])),
        Err(ArgsError::UnsupportedOption {
            command: "explain",
            option: "disk_full".to_owned(),
        })
    );
}

#[test]
fn build_and_test_offline_disable_bazel_downloads_and_never_use_nofetch() {
    for command in ["build", "test"] {
        let got = parse(&strings(&[
            command,
            "--offline",
            "//a:one",
            "--",
            "--jobs=4",
        ]))
        .expect("offline parses");
        assert!(got.offline, "command: {command}");
        assert_eq!(
            got.raw_bazel_options(),
            ["--repository_disable_download", "--jobs=4"],
            "command: {command}"
        );
        assert!(
            !got.raw_bazel_options()
                .iter()
                .any(|option| option.contains("nofetch")),
            "command: {command}"
        );
        let online = parse(&strings(&[command, "//a:one"])).expect("online parses");
        assert!(online.raw_bazel_options().is_empty(), "command: {command}");
    }
}

#[test]
fn fetch_takes_scopes_and_an_optional_vendor_dir() {
    let bare = parse(&strings(&["fetch"])).expect("bare fetch");
    assert_eq!(bare.command, Command::Fetch);
    assert_eq!(bare.vendor, None);
    let vendor = parse(&strings(&["fetch", "--vendor", "//pkg/..."])).expect("vendor");
    assert_eq!(vendor.vendor.as_deref(), Some("vendor_src"));
    assert_eq!(vendor.targets, ["//pkg/..."]);
    let dir = parse(&strings(&["fetch", "--vendor=third_party/vendor"])).expect("vendor dir");
    assert_eq!(dir.vendor.as_deref(), Some("third_party/vendor"));
    drop(parse(&strings(&["fetch", "--vendor="])).unwrap_err());
    assert!(
        parse(&strings(&["fetch", "--release"]))
            .expect("release")
            .release
    );
    for option in ["--report=junit=r.xml", "--timings"] {
        assert_eq!(
            parse(&strings(&["fetch", option])),
            Err(ArgsError::UnsupportedOption {
                command: "fetch",
                option: option.to_owned(),
            }),
            "option: {option}"
        );
    }
}

#[test]
fn offline_and_frozen_are_independent_policies_on_audit_and_update() {
    for command in ["security", "license", "update"] {
        let got = parse(&strings(&[command, "--offline"])).expect("offline parses");
        assert!(got.offline, "command: {command}");
        assert!(!got.frozen, "command: {command}");
        let frozen = parse(&strings(&[command, "--frozen"])).expect("frozen parses");
        assert!(frozen.frozen, "command: {command}");
        assert!(!frozen.offline, "command: {command}");
        let both = parse(&strings(&[command, "--offline", "--frozen"])).expect("combined parses");
        assert!(both.offline && both.frozen, "command: {command}");
        let bare = parse(&strings(&[command])).expect("bare parses");
        assert!(!bare.offline, "command: {command}");
        assert!(!bare.frozen, "command: {command}");
    }
    let update = parse(&strings(&["update", "cargo:anyhow", "1.2.3", "--offline"]))
        .expect("version offline");
    assert!(update.offline);
    assert!(!update.frozen);
    let update_frozen =
        parse(&strings(&["update", "cargo:anyhow", "1.2.3", "--frozen"])).expect("version frozen");
    assert!(update_frozen.frozen);
    assert!(!update_frozen.offline);
    for words in [
        vec!["lint", "--offline"],
        vec!["coverage", "//a:one", "--offline"],
        vec!["fetch", "--offline"],
        vec!["clean", "--offline"],
        vec!["sync", "--offline"],
        vec!["status", "--offline"],
        vec!["docs", "--offline"],
        vec!["upgrade", "--to=2.0.0", "--offline"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::UnsupportedOption {
                command: words[0],
                option: "--offline".to_owned(),
            }),
            "words: {words:?}"
        );
    }
    for words in [
        vec!["lint", "--frozen"],
        vec!["build", "//a:one", "--frozen"],
        vec!["clean", "--frozen"],
        vec!["status", "--frozen"],
        vec!["docs", "--frozen"],
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::UnsupportedOption {
                command: words[0],
                option: "--frozen".to_owned(),
            }),
            "words: {words:?}"
        );
    }
    assert_usage(
        ["security", "--offline=yes"],
        parse(&strings(&["security", "--offline=yes"])).unwrap_err(),
        &["--offline"],
    );
}

#[test]
fn a_refused_output_diff_is_named_before_any_other_flag_the_command_refuses() {
    for (command, also_refused) in [
        ("clean", "--report=junit=one.xml"),
        ("update", "--report=junit=one.xml"),
        ("upgrade", "--report=junit=one.xml"),
        ("sync", "--report=junit=one.xml"),
        ("docs", "--port=1"),
    ] {
        let words = owned_option_words(
            Command::parse(command).unwrap_or_else(|| panic!("registry names {command}")),
            &["--diff", also_refused],
        );
        assert_eq!(
            parse(&words),
            Err(ArgsError::UnsupportedOption {
                command,
                option: "--diff".to_owned(),
            }),
            "words: {words:?}"
        );
    }
    assert_eq!(
        parse(&[
            "clean".to_owned(),
            "--report=junit=one.xml".to_owned(),
            "--report=sarif=two.sarif".to_owned(),
        ]),
        Err(ArgsError::UnsupportedOption {
            command: "clean",
            option: "--report=junit=one.xml".to_owned(),
        })
    );
}

#[test]
fn clean_names_its_scope_before_the_passthrough_it_also_refuses() {
    for (words, option) in [
        (
            vec!["clean", "//:demo", "--", "--config=ci"],
            "//:demo".to_owned(),
        ),
        (
            vec!["upgrade", "--to=2.0.0", "--", "--config=ci"],
            "--".to_owned(),
        ),
    ] {
        assert_eq!(
            parse(&strings(&words)),
            Err(ArgsError::UnsupportedOption {
                command: words[0],
                option,
            }),
            "words: {words:?}"
        );
    }
}

#[test]
fn worktree_subcommands_parse_with_their_flags() {
    let got = parse(&strings(&[
        "worktree",
        "add",
        "topic",
        "--create=origin/main",
    ]))
    .expect("add");
    assert_eq!(got.command, Command::Worktree);
    assert_eq!(got.targets, vec!["add", "topic"]);
    assert_eq!(got.create.as_deref(), Some("origin/main"));
    let got_second = parse(&strings(&["worktree", "add", "topic", "--path-only"])).expect("path");
    assert!(got_second.path_only);
    let got_third = parse(&strings(&["worktree", "release", "--force"])).expect("release");
    assert!(got_third.force);
    let got_fourth = parse(&strings(&["worktree", "prune", "--apply"])).expect("prune");
    assert!(got_fourth.apply);
    assert!(!got_fourth.disk);
    assert!(!got_fourth.bases);
    let got_fifth = parse(&strings(&["worktree", "prune", "--apply", "--bases"])).expect("bases");
    assert!(got_fifth.bases && got_fifth.apply);
    let aged = parse(&strings(&["worktree", "prune", "--download-age=7"])).expect("age");
    assert_eq!(aged.download_age, Some(7));
    assert_eq!(got_fourth.download_age, None);
    let _unused = parse(&strings(&["worktree", "prune", "--download-age=36501"]))
        .expect_err("over the maximum");
    let got_sixth = parse(&strings(&["status", "--capabilities"])).expect("status");
    assert!(got_sixth.capabilities);
    assert!(!parse(&strings(&["status"])).expect("status").capabilities);
    assert_eq!(
        parse(&strings(&["lint", "--capabilities"])),
        Err(ArgsError::UnsupportedOption {
            command: "lint",
            option: "--capabilities".to_owned(),
        })
    );
    let got_seventh = parse(&strings(&["status", "--files"])).expect("status --files");
    assert!(got_seventh.files);
    assert!(!parse(&strings(&["status"])).expect("status").files);
    drop(parse(&strings(&["lint", "--files"])).unwrap_err());
    let got_eighth = parse(&strings(&["worktree", "list", "--disk"])).expect("list --disk");
    assert!(got_eighth.disk);
    let got_ninth = parse(&strings(&["worktree", "--disk"])).expect("bare --disk");
    assert!(got_ninth.disk);
    let got_tenth = parse(&strings(&["worktree", "list"])).expect("list");
    assert!(!got_tenth.disk);
    drop(parse(&strings(&["worktree"])).unwrap());
    drop(parse(&strings(&["worktree", "hook", "guard"])).unwrap());
    drop(parse(&strings(&["worktree", "hook", "stop"])).unwrap());
    let got_eleventh =
        parse(&strings(&["worktree", "add", "topic", "--force"])).expect("add force");
    assert!(got_eleventh.force);
}

#[test]
fn worktree_hook_rejects_unknown_hook_names() {
    for name in ["bogus", "remvoe", "delete"] {
        let error = parse(&strings(&["worktree", "hook", name])).expect_err(name);
        assert_eq!(
            error.to_string(),
            format!(
                "unknown dx worktree hook {name:?}: want one of: create, remove, stop, guard, bazel"
            )
        );
    }
}

#[test]
fn worktree_rejects_bad_subcommands_and_arity() {
    assert_unsupported(&["worktree", "bogus"], "bogus");
    assert_unsupported(&["worktree", "add", "a", "b"], "b");
    assert_unsupported(&["worktree", "list", "extra"], "extra");
    assert_unsupported(&["worktree", "list", "--", "--jobs=1"], "--");
    assert_eq!(
        parse(&strings(&["worktree", "add"])).expect_err("add without a name"),
        ArgsError::MissingValue {
            option: "worktree".to_owned()
        }
    );
    assert_usage(
        ["worktree", "hook", "other"],
        parse(&strings(&["worktree", "hook", "other"])).expect_err("bad hook"),
        &["unknown dx worktree hook \"other\""],
    );
    assert_usage(
        ["worktree", "list", "--disk=yes"],
        parse(&strings(&["worktree", "list", "--disk=yes"])).expect_err("disk value"),
        &["unexpected value 'yes' for '--disk'"],
    );
}

#[test]
fn generate_refuses_external_labels_but_takes_main_repo_forms() {
    assert_eq!(
        parse(&strings(&["generate", "@ext//p"])),
        Err(ArgsError::InvalidScope {
            scope: "@ext//p".to_owned()
        })
    );
    for scope in ["@//p:x", "@@//p/..."] {
        drop(
            parse(&strings(&["generate", scope])).unwrap_or_else(|err| panic!("{scope}: {err:?}")),
        );
    }
}

#[test]
fn init_rejects_with_and_full() {
    for name in ["with", "full"] {
        let flag = format!("--{name}");
        let err = parse(&strings(&["init", &flag])).expect_err("init rejects the flag");
        assert_usage(&flag, err, &["unexpected argument", &flag]);
    }
}

#[test]
fn timings_parses_on_build_test_coverage_and_run() {
    for command in ["build", "test", "coverage", "run"] {
        assert!(
            parse(&strings(&[command, "--timings"]))
                .expect(command)
                .timings
        );
        assert!(!parse(&strings(&[command])).expect(command).timings);
    }
    drop(parse(&strings(&["lint", "--timings"])).unwrap_err());
}

#[test]
fn explain_is_not_a_flag() {
    for words in [
        vec!["build", "--explain"],
        vec!["test", "--explain"],
        vec!["coverage", "--explain"],
        vec!["check", "--explain"],
    ] {
        let err = parse(&strings(&words)).expect_err("explain was removed");
        assert_usage(&words, err, &["explain"]);
    }
}

#[test]
fn mutate_and_env_are_unknown_commands() {
    for words in [
        vec!["mutate"],
        vec!["mutate", "//a:one"],
        vec!["env"],
        vec!["env", "--apply"],
    ] {
        let err = parse(&strings(&words)).expect_err("command does not exist");
        assert_usage(&words, err, &["unrecognized subcommand", words[0]]);
    }
}

#[test]
fn update_pr_takes_a_scope() {
    let got = parse(&strings(&["update", "--pr", "cargo"])).expect("pr");
    assert!(got.pr);
    let got_second = parse(&strings(&[
        "update",
        "--pr",
        "--automerge=minor",
        "--min-age=0",
        "--allow-major",
        "--max-prs=2",
    ]))
    .expect("policy");
    assert_eq!(got_second.automerge.as_deref(), Some("minor"));
    assert_eq!(got_second.min_age, Some(0));
    assert!(got_second.allow_major);
    assert_eq!(got_second.max_prs, Some(2));
    let exported = parse(&strings(&["update", "--pr", "--export=/out"])).expect("export");
    assert_eq!(exported.export.as_deref(), Some("/out"));
    let got_third = parse(&strings(&["update", "--pr", "--min-age=36500"])).expect("max age");
    assert_eq!(got_third.min_age, Some(36_500));
    assert!(!parse(&strings(&["update"])).expect("bare").pr);
    for (words, option) in [
        (&["update", "--pr", "--outdated"][..], "--outdated"),
        (&["update", "--pr", "--apply"], "--apply"),
        (&["update", "--pr", "--offline"], "--offline"),
        (&["update", "--pr", "cargo:anyhow", "1.0.0"], "<version>"),
        (&["update", "--automerge=all"], "--automerge"),
        (&["update", "--min-age=1"], "--min-age"),
        (&["update", "--allow-major"], "--allow-major"),
        (&["update", "--max-prs=2"], "--max-prs"),
        (&["update", "--export=/out"], "--export"),
        (&["build", "--pr"], "--pr"),
    ] {
        assert_unsupported(words, option);
    }
    for (words, needle) in [
        (
            &["update", "--pr", "--automerge=some"][..],
            "invalid value 'some' for '--automerge <LEVEL>'",
        ),
        (
            &["update", "--pr", "--group=set"],
            "unexpected argument '--group' found",
        ),
        (
            &["update", "--pr", "--labels=deps"],
            "unexpected argument '--labels' found",
        ),
        (
            &["update", "--pr", "--ignore=cargo:serde"],
            "unexpected argument '--ignore' found",
        ),
        (
            &["update", "--pr", "--prereleases"],
            "unexpected argument '--prereleases' found",
        ),
        (
            &["update", "--pr", "--max-prs=0"],
            "invalid value '0' for '--max-prs <N>'",
        ),
        (
            &["update", "--pr", "--min-age", "100000000"],
            "invalid value '100000000' for '--min-age <DAYS>'",
        ),
        (
            &["update", "--pr", "--min-age=36501"],
            "invalid value '36501' for '--min-age <DAYS>'",
        ),
    ] {
        assert_usage(
            words,
            parse(&strings(words)).expect_err("must be rejected"),
            &[needle],
        );
    }
}

#[test]
fn update_outdated_is_a_read_only_listing() {
    let got = parse(&strings(&["update", "--outdated", "cargo"])).expect("outdated");
    assert!(got.outdated);
    assert!(!got.edits_version());
    assert!(!parse(&strings(&["update"])).expect("bare").outdated);
    for words in [
        vec!["update", "--outdated", "--apply"],
        vec!["update", "--outdated", "cargo:anyhow", "1.0.0"],
        vec!["build", "--outdated"],
    ] {
        assert!(
            matches!(
                parse(&strings(&words)),
                Err(ArgsError::UnsupportedOption {
                    option: _detail,
                    ..
                } | ArgsError::UnknownOption { option: _detail })
            ),
            "{words:?}"
        );
    }
}

#[test]
fn unsupported_flag_names_the_commands_that_take_it() {
    drop(parse(&strings(&["test", "//a/...", "--plan-only"])).unwrap());
    let err = parse(&strings(&["run", "--plan-only"]))
        .expect_err("run takes no --plan-only")
        .to_string();
    assert!(err.contains("use it with dx"), "{err}");
    assert!(err.contains("test"), "{err}");
    assert_eq!(
        super::super::unsupported_hint("run", "--nope"),
        "run dx run --help"
    );
}

#[test]
fn update_prune_needs_apply() {
    let got = parse(&strings(&["update", "--apply", "--prune", "cargo"])).expect("prune");
    assert!(got.prune && got.apply);
    assert!(
        !parse(&strings(&["update", "--apply"]))
            .expect("apply")
            .prune
    );
    for (words, option) in [
        (&["update", "--prune"][..], "--prune without --apply"),
        (
            &["update", "--apply", "--prune", "--frozen"],
            "--prune with --frozen",
        ),
        (&["update", "--pr", "--apply", "--prune"], "--prune"),
        (&["build", "--prune"], "--prune"),
    ] {
        assert_unsupported(words, option);
    }
}

#[test]
fn update_apply_accepts_a_package_without_a_version() {
    let got = parse(&strings(&["update", "--apply", "npm:left-pad"])).expect("add");
    assert!(got.apply && !got.edits_version());
    assert_eq!(got.targets, ["npm:left-pad"]);
}

#[test]
fn update_add_missing_needs_apply_and_network() {
    let got = parse(&strings(&["update", "--apply", "--add-missing", "cargo"])).expect("add");
    assert!(got.add_missing && got.apply);
    assert!(
        !parse(&strings(&["update", "--apply"]))
            .expect("apply")
            .add_missing
    );
    for (words, option) in [
        (
            &["update", "--add-missing"][..],
            "--add-missing without --apply",
        ),
        (
            &["update", "--apply", "--add-missing", "--frozen"],
            "--add-missing with --frozen",
        ),
        (
            &["update", "--apply", "--add-missing", "--offline"],
            "--add-missing with --offline",
        ),
        (
            &["update", "--pr", "--apply", "--add-missing"],
            "--add-missing",
        ),
        (&["build", "--add-missing"], "--add-missing"),
    ] {
        assert_unsupported(words, option);
    }
}

#[test]
fn max_findings_needs_json_output() {
    for command in ["lint", "typecheck", "format", "check"] {
        match parse(&strings(&[command, "--max-findings=5"])) {
            Err(ArgsError::NeedsJson { option }) => assert_eq!(option, "--max-findings"),
            other => panic!("dx {command} gave {other:?} instead of NeedsJson"),
        }
        let words = [command, "--max-findings", "5", "--output=json"];
        let invocation = parse(&strings(&words)).expect("json accepts --max-findings");
        assert_eq!(invocation.max_findings, Some(5), "{words:?}");
        let invocation_second =
            parse(&strings(&[command, "--output=json"])).expect("json alone parses");
        assert_eq!(invocation_second.max_findings, None, "{command}");
    }
}

#[test]
fn no_generate_is_an_init_flag() {
    let init = parse(&strings(&["init", "--apply", "--no-generate"])).unwrap();
    assert!(init.no_generate);
    let plain = parse(&strings(&["init", "--apply"])).unwrap();
    assert!(!plain.no_generate);
    drop(parse(&strings(&["build", "--no-generate"])).unwrap_err());
}

#[test]
fn accept_license_is_a_repeatable_init_flag() {
    let init = parse(&strings(&[
        "init",
        "--apply",
        "--accept-license",
        "cuda-eula",
        "--accept-license=android-sdk-license",
    ]))
    .unwrap();
    assert_eq!(init.accept_license, ["cuda-eula", "android-sdk-license"]);
    drop(parse(&strings(&["init", "--accept-license="])).unwrap_err());
    drop(parse(&strings(&["build", "--accept-license", "cuda-eula"])).unwrap_err());
}

#[test]
fn value_flags_accept_a_space_or_equals() {
    for (space, equals) in [
        (
            vec!["init", "--agents", "claude,codex"],
            vec!["init", "--agents=claude,codex"],
        ),
        (
            vec!["bench", "--max-regression", "20"],
            vec!["bench", "--max-regression=20"],
        ),
        (
            vec!["update", "--pr", "--max-prs", "2"],
            vec!["update", "--pr", "--max-prs=2"],
        ),
        (vec!["fuzz", "--budget", "5m"], vec!["fuzz", "--budget=5m"]),
    ] {
        let spaced = parse(&strings(&space)).unwrap_or_else(|err| panic!("{space:?}: {err:?}"));
        let joined = parse(&strings(&equals)).unwrap_or_else(|err| panic!("{equals:?}: {err:?}"));
        assert_eq!(spaced.command, joined.command, "{space:?}");
    }
    drop(parse(&strings(&["fuzz", "--time", "5m"])).unwrap_err());
}

#[test]
fn platforms_lists_hosts_once_each_and_only_for_lint() {
    let invocation = parse(&strings(&[
        "lint",
        "--platforms=windows_x86_64,linux_arm64",
        "--platforms=windows_x86_64",
    ]))
    .expect("hosts parse");
    assert_eq!(invocation.platforms, ["windows_x86_64", "linux_arm64"]);
    let request = invocation.quality_request().expect("lint request");
    assert_eq!(request.platforms, invocation.platforms);
    let plain = parse(&strings(&["lint"])).expect("plain lint");
    assert_eq!(plain.platforms, Vec::<String>::new());
}

#[test]
fn platform_becomes_the_bazel_platforms_option() {
    for (platform, label) in [
        ("linux_arm64", rules_dx_label("platforms:linux_arm64")),
        ("android_arm64", rules_dx_label("platforms:android_arm64")),
        ("//tools:board", "//tools:board".to_owned()),
    ] {
        for command in ["build", "test", "coverage", "run"] {
            let mut invocation =
                parse(&strings(&[command, "//app", "--platform", platform])).expect(command);
            invocation.build_for_platform();
            assert_eq!(
                invocation.raw_bazel_options(),
                [format!("--platforms={label}")],
                "dx {command}"
            );
        }
    }
    let mut last_wins = parse(&strings(&[
        "build",
        "--platform=linux_arm64",
        "--platform=windows_x86_64",
        "--",
        "--jobs=4",
    ]))
    .expect("repeated");
    last_wins.build_for_platform();
    assert_eq!(
        last_wins.raw_bazel_options(),
        [
            format!("--platforms={}", rules_dx_label("platforms:windows_x86_64")),
            "--jobs=4".to_owned()
        ]
    );
    let mut plain = parse(&strings(&["build"])).expect("no platform");
    plain.build_for_platform();
    assert_eq!(plain.raw_bazel_options(), Vec::<String>::new());
}

#[test]
fn all_platforms_takes_no_other_platform_and_no_timings() {
    let mut plain = parse(&strings(&["build", "--all-platforms", "--", "--jobs=4"]))
        .expect("all platforms alone");
    assert!(plain.all_platforms);
    plain.build_for_platform();
    assert_eq!(plain.raw_bazel_options(), ["--jobs=4"]);
    for (words, named) in [
        (
            ["build", "--all-platforms", "--platform=linux_arm64"].as_slice(),
            "--platform",
        ),
        (&["build", "--all-platforms", "--timings"], "--timings"),
        (
            &[
                "build",
                "--all-platforms",
                "--",
                "--platforms=//tools:board",
            ],
            "--platforms",
        ),
        (
            &[
                "build",
                "--all-platforms",
                "--",
                "--platforms",
                "//tools:board",
            ],
            "--platforms",
        ),
    ] {
        let text = parse(&strings(words)).expect_err(named).to_string();
        assert!(
            text.contains("--all-platforms") && text.contains(named),
            "{words:?}: {text}"
        );
    }
}

#[test]
fn an_unknown_platform_name_lists_the_known_ones() {
    assert_usage(
        "build --platform=plan9",
        parse(&strings(&["build", "--platform=plan9"])).expect_err("unknown platform"),
        &["unknown platform", "plan9", "linux_x86_64", "ios_arm64"],
    );
}

#[test]
fn platforms_reject_unknown_hosts_and_fixes() {
    drop(parse(&strings(&["lint", "--platforms=plan9_x86_64"])).expect_err("unknown host"));
    for fixes in ["--apply", "--diff"] {
        assert!(matches!(
            parse(&strings(&["lint", "--platforms=linux_arm64", fixes])),
            Err(ArgsError::PlatformsNeedCheck)
        ));
    }
}
