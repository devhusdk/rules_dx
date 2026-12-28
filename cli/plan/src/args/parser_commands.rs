use super::super::command::owners::BUILD_MODE_OWNERS;
use super::super::scope_error;
use super::super::{ArgsError, Command, assert_usage};
use super::parse;
use crate::plan::rules_dx_label;
use crate::resolve::{DeployTarget, FakeQuery, ResolveError, resolve_deploy, resolve_run};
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

const OWNED_OPTIONS: [(&str, &[&str], &[&str]); 14] = [
    (
        "--offline",
        &["--offline"],
        &[
            "security",
            "license",
            "add",
            "remove",
            "update",
            "build",
            "test",
            "coverage",
            "bench",
            "run",
            "fuzz",
            "check",
            "lint",
            "typecheck",
            "format",
        ],
    ),
    ("--group", &["--group=dev"], &["add"]),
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
        &["build", "test", "coverage", "bench", "run"],
    ),
    ("--hosts", &["--hosts=linux_x86_64"], &["lint"]),
    ("--unsafe", &["--diff", "--unsafe"], &["lint", "check"]),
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

const REGISTRY_GATES: [RegistryGate; 3] = [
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

fn required_words(name: &str) -> &'static [&'static str] {
    match name {
        "upgrade" => &["--to=2.0.0"],
        "run" | "deploy" => &["//:demo"],
        "watch" => &["run", "//:demo"],
        "add" | "remove" => &["crates:anyhow"],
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
    for command in ["lint", "check"] {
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
            let mut words = owned_option_words(command_second, argv);
            if command_second == Command::Update {
                words.push("--outdated".to_owned());
            }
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
                | Command::Add
                | Command::Remove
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
    let hex = "aB".repeat(32);
    let [digest, short, long, sha512] = [
        format!("sha256:{hex}"),
        format!("sha256:{}", &hex[1..]),
        format!("sha256:{hex}0"),
        format!("sha512:{hex}"),
    ];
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
        (vec!["update", "cargo:anyhow", "npm:react"], false),
        (vec!["update", "containers:base", &digest], true),
        (vec!["update", "containers:base", &short], false),
        (vec!["update", "containers:base", &long], false),
        (vec!["update", "containers:base", &sha512], false),
        (vec!["update", &digest], false),
    ] {
        let got = parse(&strings(&words)).expect("parse update");
        assert_eq!(got.command, Command::Update);
        assert_eq!(got.edits_version(), edits, "{words:?}");
    }
    drop(parse(&strings(&["upgrade", "cargo:anyhow", "1.2.3"])).unwrap_err());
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
fn offline_disables_bazel_downloads_and_never_uses_nofetch() {
    for command in ["run", "fuzz"] {
        let got = parse(&strings(&[command, "--offline", "//a:one"])).expect("offline parses");
        assert_eq!(
            got.raw_bazel_options(),
            ["--repository_disable_download"],
            "command: {command}"
        );
    }
    for command in [
        "build",
        "test",
        "coverage",
        "bench",
        "check",
        "lint",
        "typecheck",
        "format",
    ] {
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
fn offline_refuses_the_flags_that_need_the_network() {
    assert_eq!(
        parse(&strings(&["check", "--apply", "--offline"])),
        Err(ArgsError::UnsupportedOption {
            command: "check",
            option: "--apply with --offline".to_owned(),
        })
    );
    assert_usage(
        "lint --online --offline",
        parse(&strings(&["lint", "--online", "--offline"])).expect_err("needs the network"),
        &["--online", "--offline"],
    );
    for command in ["lint", "typecheck", "format"] {
        let got = parse(&strings(&[command, "--apply", "--offline"])).expect(command);
        assert!(got.apply && got.offline, "command: {command}");
    }
}

#[test]
fn check_accepts_existing_findings_with_a_reason_and_without_the_flags_that_clash() {
    let reason = |words: &[&str]| {
        let parsed = parse(&strings(words)).expect("parses");
        parsed.umbrella_request().expect("request").accept_reason
    };
    assert_eq!(reason(&["check"]), None);
    let default = reason(&["check", "--accept-existing"]);
    assert_eq!(default.as_deref(), Some("accepted as existing by dx"));
    let given = reason(&["check", "--accept-existing", "--diff", "--reason", "old"]);
    assert_eq!(given.as_deref(), Some("old"));
    for (words, option) in [
        (
            &["--accept-existing", "--apply"][..],
            "--accept-existing with --apply",
        ),
        (
            &["--accept-existing", "--coverage"],
            "--accept-existing with --coverage",
        ),
        (
            &["--accept-existing", "--offline"],
            "--accept-existing with --offline",
        ),
        (
            &["--accept-existing", "--report=sarif=a.sarif"],
            "--accept-existing with --report",
        ),
        (
            &["--accept-existing", "--diff", "--unsafe"],
            "--accept-existing with --unsafe",
        ),
        (&["--reason", "old"], "--reason without --accept-existing"),
    ] {
        assert_eq!(
            parse(&strings(&[&["check"], words].concat())),
            Err(ArgsError::UnsupportedOption {
                command: "check",
                option: option.to_owned(),
            })
        );
    }
    drop(parse(&strings(&["lint", "--accept-existing"])).unwrap_err());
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
fn offline_goes_only_with_commands_that_take_it() {
    for command in ["security", "license", "update"] {
        let got = parse(&strings(&[command, "--offline"])).expect("offline parses");
        assert!(got.offline, "command: {command}");
        let bare = parse(&strings(&[command])).expect("bare parses");
        assert!(!bare.offline, "command: {command}");
    }
    let update = parse(&strings(&["update", "cargo:anyhow", "1.2.3", "--offline"]))
        .expect("version offline");
    assert!(update.offline);
    for words in [
        vec!["deploy", "//a:one", "--offline"],
        vec!["generate", "--offline"],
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
    let got_sixth = parse(&strings(&["status", "--capabilities"])).expect("status");
    assert!(got_sixth.capabilities);
    assert!(!got_sixth.all);
    assert!(
        parse(&strings(&["status", "--all"]))
            .expect("status --all")
            .all
    );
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
fn worktree_rejects_bad_subcommands_and_arity() {
    assert_unsupported(&["worktree", "bogus"], "bogus");
    assert_unsupported(&["worktree", "add", "a", "b"], "b");
    assert_unsupported(&["worktree", "list", "extra"], "extra");
    assert_unsupported(&["worktree", "list", "--", "--jobs=1"], "--");
    let hook = ["worktree", "hook", "delete"];
    assert_usage(
        hook,
        parse(&strings(&hook)).expect_err("bad hook"),
        &["\"delete\"", "create, remove, stop, guard, bazel"],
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
fn timings_parses_on_build_test_coverage_and_run() {
    for command in ["build", "test", "coverage", "run"] {
        assert!(
            parse(&strings(&[command, "--timings"]))
                .expect(command)
                .timings
        );
        assert!(!parse(&strings(&[command])).expect(command).timings);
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
        (&["update", "--pr", "--apply", "--prune"], "--prune"),
        (
            &["update", "--pr", "--apply", "--add-missing"],
            "--add-missing",
        ),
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
fn update_refuses_flags_its_mode_does_not_read() {
    let got = parse(&strings(&["update", "--outdated", "--fail-on=error"])).expect("outdated");
    assert!(got.outdated);
    assert_eq!(got.fail_on, Threshold::Error);
    for (words, option) in [
        (
            &["update", "--fail-on=error"][..],
            "--fail-on without --outdated",
        ),
        (
            &["update", "--apply", "--fail-on=warning"],
            "--fail-on without --outdated",
        ),
        (
            &["update", "--pr", "--fail-on=error"],
            "--fail-on without --outdated",
        ),
    ] {
        assert_unsupported(words, option);
    }
}

#[test]
fn accept_refuses_a_threshold_and_a_report() {
    let accept = ["--accept=x", "--reason=r", "--expires=2999-01-01"];
    for command in ["security", "license"] {
        let words = [&[command][..], &accept].concat();
        assert_eq!(parse(&strings(&words)).expect("accept").accept, ["x"]);
        for (flag, option) in [
            ("--fail-on=error", "--accept with --fail-on"),
            ("--report=sarif=out.sarif", "--accept with --report"),
        ] {
            assert_unsupported(&[words.as_slice(), &[flag]].concat(), option);
        }
    }
}

#[test]
fn clean_takes_bazel_or_expunge() {
    for flags in [["--bazel", "--expunge"], ["--expunge", "--bazel"]] {
        let words = ["clean", flags[0], flags[1]];
        assert_usage(
            words,
            parse(&strings(&words)).expect_err("must be rejected"),
            &["--bazel", "--expunge", "cannot be used with"],
        );
    }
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
        (&["update", "--pr", "--apply", "--prune"], "--prune"),
        (&["build", "--prune"], "--prune"),
    ] {
        assert_unsupported(words, option);
    }
}

#[test]
fn add_takes_a_package_a_version_and_a_group() {
    let got = parse(&strings(&[
        "add",
        "--apply",
        "--group=dev",
        "npm:left-pad",
        "1.3.0",
    ]))
    .expect("add");
    assert!(got.apply);
    assert_eq!(got.group.as_deref(), Some("dev"));
    assert_eq!(got.targets, ["npm:left-pad", "1.3.0"]);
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
fn hosts_lists_each_host_once_and_only_for_lint() {
    let invocation = parse(&strings(&[
        "lint",
        "--hosts=windows_x86_64,linux_arm64",
        "--hosts=windows_x86_64",
    ]))
    .expect("hosts parse");
    assert_eq!(invocation.hosts, ["windows_x86_64", "linux_arm64"]);
    let request = invocation.quality_request().expect("lint request");
    assert_eq!(request.hosts, invocation.hosts);
    let plain = parse(&strings(&["lint"])).expect("plain lint");
    assert_eq!(plain.hosts, Vec::<String>::new());
}

#[test]
fn platform_becomes_the_bazel_platforms_option() {
    for (platform, label) in [
        ("linux_arm64", rules_dx_label("platforms:linux_arm64")),
        ("android_arm64", rules_dx_label("platforms:android_arm64")),
        ("//tools:board", "//tools:board".to_owned()),
    ] {
        for command in ["build", "test", "coverage", "bench", "run"] {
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
fn hosts_reject_unknown_hosts_and_fixes() {
    drop(parse(&strings(&["lint", "--hosts=plan9_x86_64"])).expect_err("unknown host"));
    for fixes in ["--apply", "--diff"] {
        assert!(matches!(
            parse(&strings(&["lint", "--hosts=linux_arm64", fixes])),
            Err(ArgsError::HostsNeedCheck)
        ));
    }
}

#[test]
fn the_published_scope_policy_is_what_the_command_does() {
    let named = |name: &str| parse(&strings(&[name, "cargo"])).expect(name);
    for command in Command::value_variants() {
        let name = command.name();
        let bare = parse(&strings(&[name]));
        let scoped = parse(&strings(&[name, "//pkg:target"]));
        match command.scope_policy() {
            "default-only-runnable" => {
                let scratch = dx_test_scratch::tempdir("dx-scope-policy-");
                let query = FakeQuery::new(vec![
                    FakeQuery::ok("//app:bin\n//app:lib\n"),
                    FakeQuery::ok("@@//app:bin|True\n@@//app:lib|False\n"),
                ]);
                let targets = bare.expect(name).targets;
                assert_eq!(
                    resolve_run(&targets, scratch.path(), &query, &[]),
                    Ok(strings(&["//app:bin"])),
                    "dx {name}"
                );
                assert!(scoped.is_ok(), "dx {name}: {scoped:?}");
            }
            policy @ ("default-//..." | "default-repo" | "default-repo|exact-label") => {
                assert_ne!(command, &Command::Run, "{policy}");
                assert!(bare.is_ok(), "dx {name} ({policy}): {bare:?}");
                assert!(scoped.is_ok(), "dx {name} ({policy}): {scoped:?}");
            }
            policy @ ("optional-name" | "selector-default-all") => {
                let several = parse(&strings(&[name, "cargo", "npm"]));
                assert!(bare.is_ok(), "dx {name} ({policy}): {bare:?}");
                assert_eq!(named(name).targets, ["cargo"], "dx {name} ({policy})");
                assert_eq!(
                    several.is_ok(),
                    policy == "selector-default-all",
                    "dx {name} ({policy}): {several:?}"
                );
            }
            "require-label|pattern" => {
                let label = "//pkg:target".to_owned();
                let pattern = "//...".to_owned();
                for (words, apply, want) in [
                    (
                        &[name][..],
                        false,
                        Err(ResolveError::DeployCount { count: 0 }),
                    ),
                    (
                        &[name, &label],
                        false,
                        Ok(DeployTarget::Label(label.clone())),
                    ),
                    (
                        &[name, &label],
                        true,
                        Ok(DeployTarget::Label(label.clone())),
                    ),
                    (
                        &[name, &pattern],
                        false,
                        Ok(DeployTarget::Release(pattern.clone())),
                    ),
                    (
                        &[name, &pattern],
                        true,
                        Err(ResolveError::DeployScope {
                            scope: pattern.clone(),
                        }),
                    ),
                ] {
                    let targets = parse(&strings(words)).expect(name).targets;
                    assert_eq!(resolve_deploy(&targets, apply), want, "{words:?} {apply}");
                }
            }
            "require" => assert!(
                matches!(bare, Err(ArgsError::MissingValue { .. })),
                "dx {name}: {bare:?}"
            ),
            "reject" if matches!(command, Command::Config | Command::Explain) => {
                assert!(bare.is_ok(), "dx {name}: {bare:?}");
                assert_eq!(named(name).targets, ["cargo"], "dx {name}");
            }
            "reject" => assert_eq!(
                scoped,
                Err(ArgsError::UnsupportedOption {
                    command: name,
                    option: "//pkg:target".to_owned(),
                }),
                "dx {name}"
            ),
            policy => panic!("dx {name} has the unknown policy {policy:?}"),
        }
    }
}

#[test]
fn a_missing_or_extra_word_is_named() {
    for (words, option) in [
        (
            &["watch"][..],
            "<build|test|run|lint|typecheck|format|check>",
        ),
        (&["completion"], "<shell>"),
        (&["add"], "<set:package>"),
        (&["remove"], "<set:package>"),
        (&["config", "diff"], "<tool>"),
        (&["config", "override"], "<tool>"),
        (&["worktree", "add"], "<branch>"),
        (&["worktree", "path"], "<branch>"),
        (&["worktree", "hook"], "<create|remove|stop|guard|bazel>"),
    ] {
        assert_eq!(
            parse(&strings(words)),
            Err(ArgsError::MissingValue {
                option: option.to_owned(),
            }),
            "{words:?}"
        );
    }
    for words in [
        &["status", "extra"][..],
        &["init", "one", "extra"],
        &["completion", "bash", "extra"],
        &["explain", "lock_stale", "extra"],
        &["config", "hlint", "extra"],
        &["config", "diff", "hlint", "extra"],
        &["upgrade", "--to=2.0.0", "extra"],
        &["lock", "extra"],
        &["add", "crates:anyhow", "extra"],
        &["add", "crates:anyhow", "1.0.0", "extra"],
        &["remove", "crates:anyhow", "extra"],
    ] {
        assert_unsupported(words, "extra");
    }
}

#[test]
fn watch_takes_the_output_modes_of_the_wrapped_command() {
    for (words, want) in [
        (&["watch", "test", "--output=json"][..], OutputMode::Json),
        (&["watch", "build", "-o", "json"], OutputMode::Json),
        (&["watch", "lint", "--diff"], OutputMode::Diff),
        (&["watch", "--diff", "format"], OutputMode::Diff),
    ] {
        let got = parse(&strings(words)).unwrap_or_else(|error| panic!("{words:?}: {error}"));
        assert_eq!(got.command, Command::Watch, "{words:?}");
        assert_eq!(got.output, want, "{words:?}");
    }
    for words in [
        &["watch", "build", "--diff"][..],
        &["watch", "run", "//app:bin", "--diff"],
    ] {
        assert_eq!(
            parse(&strings(words)),
            Err(ArgsError::UnsupportedOption {
                command: Command::parse(words[1]).expect("a command").name(),
                option: "--diff".to_owned(),
            }),
            "{words:?}"
        );
    }
}

#[test]
fn upgrade_without_a_version_leaves_the_choice_to_the_command() {
    for (words, to) in [
        (&["upgrade", "--to=2.0.0"][..], Some("2.0.0")),
        (&["upgrade", "--apply"], None),
    ] {
        let got = parse(&strings(words)).unwrap_or_else(|error| panic!("{words:?}: {error}"));
        assert_eq!(got.to.as_deref(), to, "{words:?}");
    }
}

#[test]
fn docs_server_flags_need_serve() {
    for (words, port, host, open) in [
        (&["docs", "--serve"][..], None, None, false),
        (&["docs", "--serve", "--port=1"], Some(1), None, false),
        (
            &["docs", "--serve", "--port", "65535"],
            Some(65535),
            None,
            false,
        ),
        (
            &["docs", "--serve", "--host", "example.test"],
            None,
            Some("example.test"),
            false,
        ),
        (&["docs", "--serve", "--open"], None, None, true),
    ] {
        let got = parse(&strings(words)).unwrap_or_else(|error| panic!("{words:?}: {error}"));
        assert!(got.serve, "{words:?}");
        assert_eq!(got.port, port, "{words:?}");
        assert_eq!(got.host.as_deref(), host, "{words:?}");
        assert_eq!(got.open, open, "{words:?}");
    }
    assert!(!parse(&strings(&["docs"])).expect("bare docs").serve);
    for (flag, option) in [
        ("--port=8080", "--port without --serve"),
        ("--host=example.test", "--host without --serve"),
        ("--open", "--open without --serve"),
    ] {
        assert_unsupported(&["docs", flag], option);
    }
}

#[test]
fn a_regression_limit_needs_a_baseline() {
    assert_unsupported(
        &["bench", "--max-regression=20"],
        "--max-regression without --compare",
    );
}

#[test]
fn color_parses_on_a_command() {
    use dx_output::ColorMode;
    for (words, color) in [
        (&["lint"][..], ColorMode::Auto),
        (&["lint", "--color=never"], ColorMode::Never),
        (&["status", "--color", "always"], ColorMode::Always),
    ] {
        assert_eq!(
            parse(&strings(words)).expect("parse").color,
            color,
            "{words:?}"
        );
    }
}

#[test]
fn update_outdated_is_a_read_only_listing() {
    let got = parse(&strings(&["update", "--outdated", "cargo"])).expect("outdated");
    assert!(got.outdated && !got.edits_version() && !got.applies());
    assert_unsupported(&["update", "--outdated", "--apply"], "--apply");
    assert_unsupported(
        &["update", "--outdated", "cargo:anyhow", "1.0.0"],
        "<version>",
    );
}

#[test]
fn a_value_reads_the_same_after_a_space_or_equals() {
    for (words, flag, value) in [
        (&["init"][..], "--agents", "claude,codex"),
        (&["init"], "--accept-license", "cuda-eula"),
        (&["bench", "--compare=main"], "--max-regression", "20"),
        (&["update", "--pr"], "--max-prs", "2"),
        (&["fuzz"], "--budget", "5m"),
        (&["lint"], "--workspace", "/w"),
    ] {
        let joined = format!("{flag}={value}");
        let read = |rest: &[&str]| {
            let words: Vec<&str> = words.iter().chain(rest).copied().collect();
            parse(&strings(&words)).unwrap_or_else(|error| panic!("{words:?}: {error}"))
        };
        let spaced = read(&[flag, value]);
        assert_eq!(spaced, read(&[&joined]), "{flag}");
        assert_ne!(spaced, read(&[]), "{flag} {value} has no effect");
    }
}

#[test]
fn init_flags_reach_the_invocation() {
    let got = parse(&strings(&[
        "init",
        "--apply",
        "--no-generate",
        "--accept-license",
        "cuda-eula",
        "--accept-license=android-sdk-license",
    ]))
    .expect("init flags");
    assert!(got.no_generate);
    assert_eq!(got.accept_license, ["cuda-eula", "android-sdk-license"]);
    assert!(!parse(&strings(&["init"])).expect("bare init").no_generate);
}
