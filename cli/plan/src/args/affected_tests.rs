use super::super::{ArgsError, Command};
use super::parse;
use dx_testing::cli::strings;

const AFFECTED: [Command; 9] = [
    Command::Build,
    Command::Test,
    Command::Coverage,
    Command::Lint,
    Command::Typecheck,
    Command::Format,
    Command::Check,
    Command::Security,
    Command::License,
];

#[test]
fn affected_is_accepted_by_the_scope_taking_commands() {
    for command in AFFECTED {
        let words = [command.name(), "--affected"];
        let invocation = parse(&strings(&words)).expect("parses");
        assert!(invocation.affected, "{}", command.name());
        assert_eq!(invocation.targets, Vec::<String>::new());
    }
}

#[test]
fn affected_takes_scopes_on_the_graph_commands() {
    for command in [
        Command::Build,
        Command::Test,
        Command::Coverage,
        Command::Lint,
        Command::Typecheck,
        Command::Format,
        Command::Check,
        Command::Fetch,
    ] {
        let name = command.name();
        for words in [
            [name, "--affected", "//a/..."],
            [name, "//a/...", "--affected"],
        ] {
            let invocation = parse(&strings(&words)).expect("parses");
            assert!(invocation.affected, "{name}");
            assert_eq!(invocation.targets, ["//a/..."], "{name}");
        }
    }
    for command in [Command::Security, Command::License, Command::Deploy] {
        assert_eq!(
            parse(&strings(&[command.name(), "--affected", "//a:b"])),
            Err(ArgsError::ConflictingAffected),
            "{}",
            command.name()
        );
    }
}

#[test]
fn affected_conflicts_with_here() {
    assert_eq!(
        parse(&strings(&["lint", "--affected", "--here"])),
        Err(ArgsError::AffectedWithHere)
    );
    drop(parse(&strings(&["test", "--affected=yes"])).unwrap_err());
}

#[test]
fn the_grammar_accepts_affected_exactly_for_the_affected_owners() {
    use crate::args::command::owners::AFFECTED_OWNERS;
    use crate::args::grammar::accepts_long;
    use clap::ValueEnum as _;
    for command in Command::value_variants() {
        assert_eq!(
            accepts_long(*command, "affected"),
            AFFECTED_OWNERS.contains(command) || *command == Command::Watch,
            "{}",
            command.name()
        );
    }
}

#[test]
fn scoped_commands_run_everything_without_a_scope() {
    for command in AFFECTED.iter().copied() {
        let name = command.name();
        let bare = parse(&strings(&[name])).expect("bare");
        assert!(!bare.affected && bare.targets.is_empty(), "{name}");
        let typed = parse(&strings(&[name, "--affected"])).expect("typed");
        assert!(typed.affected, "{name}");
        assert!(!parse(&strings(&[name, "//..."])).expect("scoped").affected);
        assert!(!parse(&strings(&[name, "--here"])).expect("here").affected);
    }
}

#[test]
fn base_and_since_are_removed() {
    for command in ["test", "check", "deploy", "fetch", "license", "watch"] {
        for (words, want) in [
            (
                vec![command, "--affected", "--base", "origin/develop"],
                ArgsError::BaseRemoved,
            ),
            (
                vec![command, "--base=origin/develop"],
                ArgsError::BaseRemoved,
            ),
            (
                vec![command, "--affected", "--since=main"],
                ArgsError::SinceRemoved,
            ),
            (vec![command, "--since", "HEAD~1"], ArgsError::SinceRemoved),
        ] {
            assert_eq!(parse(&strings(&words)), Err(want), "{words:?}");
        }
    }
    assert_eq!(
        ArgsError::BaseRemoved.to_string(),
        "option \"--base\" was removed: --affected compares the tree with the last green run"
    );
}

#[test]
fn deploy_takes_affected_but_no_label() {
    let invocation = parse(&strings(&["deploy", "--affected"])).expect("parses");
    assert!(invocation.affected);
    assert_eq!(invocation.targets, Vec::<String>::new());
    assert_eq!(
        parse(&strings(&["deploy", "--affected", "//a:b"])),
        Err(ArgsError::ConflictingAffected)
    );
}

#[test]
fn lint_scope_needs_affected_and_only_lint_and_check_take_it() {
    for command in ["lint", "check"] {
        let closure =
            parse(&strings(&[command, "--affected", "--lint-scope=closure"])).expect("closure");
        assert!(closure.lint_closure, "{command}");
        let direct =
            parse(&strings(&[command, "--affected", "--lint-scope", "direct"])).expect("direct");
        assert!(!direct.lint_closure, "{command}");
        let default = parse(&strings(&[command, "--affected"])).expect("default");
        assert!(!default.lint_closure, "{command}");
        assert_eq!(
            parse(&strings(&[command, "--lint-scope=closure"])),
            Err(ArgsError::LintScopeNeedsAffected)
        );
        drop(parse(&strings(&[command, "--affected", "--lint-scope=all"])).unwrap_err());
    }
    for command in ["test", "format", "typecheck"] {
        drop(parse(&strings(&[command, "--affected", "--lint-scope=closure"])).unwrap_err());
    }
}

#[test]
fn plan_only_needs_affected_and_only_build_test_coverage_and_check_take_it() {
    for command in ["build", "test", "coverage", "check"] {
        let listed = parse(&strings(&[command, "--affected", "--plan-only"])).expect("plan-only");
        assert!(listed.plan_only, "{command}");
        let default = parse(&strings(&[command, "--affected"])).expect("default");
        assert!(!default.plan_only, "{command}");
        assert_eq!(
            parse(&strings(&[command, "--plan-only"])),
            Err(ArgsError::PlanOnlyNeedsAffected)
        );
    }
    for command in ["lint", "format", "run"] {
        drop(parse(&strings(&[command, "--affected", "--plan-only"])).unwrap_err());
    }
}

#[test]
fn plan_only_takes_file_and_label_scopes_on_build_test_and_coverage_only() {
    for command in ["build", "test", "coverage"] {
        for scope in ["cli/path/src/lib.rs", "//cli/path:path_test"] {
            let listed = parse(&strings(&[command, scope, "--plan-only"])).expect("plan-only");
            assert!(listed.plan_only, "{command} {scope}");
            assert!(!listed.affected, "{command} {scope}");
            assert_eq!(listed.targets, vec![scope.to_owned()]);
        }
    }
    assert_eq!(
        parse(&strings(&["check", "cli/path/src/lib.rs", "--plan-only"])),
        Err(ArgsError::PlanOnlyNeedsAffected)
    );
}

#[test]
fn check_coverage_takes_the_affected_or_the_whole_repository_scope() {
    for words in [
        &["check", "--coverage"][..],
        &["check", "--coverage", "//..."],
        &["check", "--affected", "--coverage"],
        &["check", "--affected", "--coverage", "//a/..."],
    ] {
        assert!(
            parse(&strings(words)).expect("parses").coverage,
            "{words:?}"
        );
    }
    for words in [
        &["check", "--coverage", "//a/..."][..],
        &["check", "--coverage", "//...", "//a:x"],
        &["check", "--coverage", "--here"],
    ] {
        assert_eq!(
            parse(&strings(words)),
            Err(ArgsError::CoverageNeedsAffected),
            "{words:?}"
        );
    }
}

#[test]
fn shadow_needs_affected_and_does_not_combine_with_apply_or_plan_only() {
    for command in ["build", "test", "coverage", "check"] {
        let shadow = parse(&strings(&[command, "--affected", "--shadow"])).expect("shadow");
        assert!(shadow.shadow, "{command}");
        assert!(
            !parse(&strings(&[command, "--affected"]))
                .expect("plain")
                .shadow
        );
        assert_eq!(
            parse(&strings(&[command, "--shadow"])),
            Err(ArgsError::ShadowNeedsAffected)
        );
        assert_eq!(
            parse(&strings(&[
                command,
                "--affected",
                "--shadow",
                "--plan-only"
            ])),
            Err(ArgsError::ShadowIsReadOnly)
        );
    }
    assert_eq!(
        parse(&strings(&["check", "--affected", "--shadow", "--apply"])),
        Err(ArgsError::ShadowIsReadOnly)
    );
    for command in ["lint", "format", "typecheck", "deploy"] {
        drop(parse(&strings(&[command, "--affected", "--shadow"])).unwrap_err());
    }
}
