use super::super::{Command, OperationMode};
use super::parse_with;
use dx_adopt::defaults::ENV_DEFAULTS;
use dx_output::{ColorMode, OutputMode, Threshold};
use dx_testing::cli::strings;

fn env_of<'pairs>(
    pairs: &'pairs [(&'pairs str, &'pairs str)],
) -> impl Fn(&str) -> Option<String> + 'pairs {
    move |name| {
        pairs
            .iter()
            .find(|&&(key, _)| key == name)
            .map(|&(_, value)| value.to_owned())
    }
}

#[test]
fn flag_only_parses_with_builtin_defaults() {
    let got = parse_with(&strings(&["lint"]), &env_of(&[])).expect("parse");
    assert_eq!(got.command, Command::Lint);
    assert_eq!(got.workspace, None);
    assert!(!got.verbose);
    assert_eq!(got.color, ColorMode::Auto);
    assert!(!got.quiet);
    assert_eq!(got.output, OutputMode::Text { quiet: false });
    assert_eq!(got.fail_on, Threshold::Warning);
}

#[test]
fn env_supplies_output() {
    let env = env_of(&[("DX_OUTPUT", "json")]);
    let got = parse_with(&strings(&["lint"]), &env).expect("env parse");
    assert_eq!(got.output, OutputMode::Json);
}

#[test]
fn unsupported_defaults_fall_back_per_command() {
    let env = env_of(&[("DX_OUTPUT", "json")]);
    for words in [
        &["build"][..],
        &["clean"][..],
        &["init"][..],
        &["completion", "bash"][..],
    ] {
        let got = parse_with(&strings(words), &env)
            .unwrap_or_else(|error| panic!("{words:?}: {error:?}"));
        if got.command.supports_json() {
            assert_eq!(got.output, OutputMode::Json, "{words:?}");
        } else {
            assert_eq!(got.output, OutputMode::Text { quiet: false }, "{words:?}");
        }
    }
    let got = parse_with(&strings(&["lint"]), &env).expect("lint keeps defaults");
    assert_eq!(got.output, OutputMode::Json);
}

#[test]
fn path_only_is_a_worktree_add_flag() {
    let got = parse_with(
        &strings(&["worktree", "add", "topic", "--path-only"]),
        &env_of(&[]),
    )
    .expect("add path-only");
    assert!(got.path_only);
    let got_second =
        parse_with(&strings(&["worktree", "add", "topic"]), &env_of(&[])).expect("add");
    assert!(!got_second.path_only);
    drop(parse_with(&strings(&["worktree", "list", "--path-only"]), &env_of(&[])).unwrap_err());
}

#[test]
fn explicit_unsupported_flags_and_bad_output_default_stay_errors() {
    use super::super::ArgsError;
    assert_eq!(
        parse_with(&strings(&["build", "--fail-on=error"]), &env_of(&[])),
        Err(ArgsError::UnsupportedOption {
            command: "build",
            option: "--fail-on".to_owned(),
        })
    );
    assert_eq!(
        parse_with(&strings(&["build", "--diff"]), &env_of(&[])),
        Err(ArgsError::UnsupportedOption {
            command: "build",
            option: "--diff".to_owned(),
        })
    );
    assert_eq!(
        parse_with(&strings(&["init"]), &env_of(&[("DX_OUTPUT", "yaml")])),
        Err(ArgsError::BadOutput {
            value: "yaml".to_owned(),
        })
    );
}

#[test]
fn precedence_is_flag_over_env() {
    let env = env_of(&[("DX_OUTPUT", "json")]);
    let got = parse_with(&strings(&["lint", "--output=text"]), &env).expect("flag wins");
    assert_eq!(got.output, OutputMode::Text { quiet: false });
    let got_second = parse_with(&strings(&["lint"]), &env).expect("env wins");
    assert_eq!(got_second.output, OutputMode::Json);
}

#[test]
fn invalid_env_values_fail_closed() {
    use super::super::ArgsError;
    let env = env_of(&[("DX_OUTPUT", "yaml")]);
    assert_eq!(
        parse_with(&strings(&["lint"]), &env),
        Err(ArgsError::BadOutput {
            value: "yaml".to_owned(),
        })
    );
    let env_second = env_of(&[("DX_OUTPUT", "")]);
    let got = parse_with(&strings(&["lint"]), &env_second).expect("empty env absent");
    assert_eq!(got.output, OutputMode::Text { quiet: false });
}

#[test]
fn color_flag_is_validated() {
    let got = parse_with(&strings(&["lint", "--color=never"]), &env_of(&[])).expect("flag");
    assert_eq!(got.color, ColorMode::Never);
    drop(parse_with(&strings(&["lint", "--color=bright"]), &env_of(&[])).unwrap_err());
}

#[test]
fn quiet_flows_into_text_mode() {
    let got = parse_with(&strings(&["lint", "--quiet"]), &env_of(&[])).expect("quiet");
    assert!(got.quiet);
    assert_eq!(got.output, OutputMode::Text { quiet: true });
}

#[test]
fn quiet_and_verbose_take_no_value() {
    for (flag, verbose) in [
        ("--quiet", false),
        ("-q", false),
        ("--verbose", true),
        ("-v", true),
    ] {
        let got = parse_with(&strings(&["lint", flag]), &env_of(&[])).expect(flag);
        assert_eq!(got.verbose, verbose, "{flag}");
        assert_eq!(got.quiet, !verbose, "{flag}");
    }
    for flag in ["--quiet=false", "--verbose=false", "-v=false"] {
        assert!(
            parse_with(&strings(&["lint", flag]), &env_of(&[])).is_err(),
            "{flag}"
        );
    }
}

#[test]
fn no_default_source_selects_apply() {
    for (env, _, _) in ENV_DEFAULTS {
        assert_ne!(env, "DX_APPLY", "no environment default may select apply");
    }
    let got = parse_with(&strings(&["lint"]), &env_of(&[("DX_APPLY", "1")]))
        .expect("an unknown variable is unread");
    assert!(!got.apply);
    assert_eq!(got.operation(), OperationMode::Check);
}

#[test]
fn every_agent_has_a_marker_or_a_reason() {
    use super::super::grammar::Agent;
    for agent in Agent::ALL {
        let marker = match agent {
            Agent::Claude => Some("CLAUDECODE"),
            Agent::Codex => Some("CODEX_THREAD_ID"),
            Agent::Gemini => Some("GEMINI_CLI"),
            Agent::Copilot => None,
        };
        if let Some(env_name) = marker {
            assert!(dx_process::AGENT_ENVS.contains(&env_name), "{agent:?}");
        }
    }
}

#[test]
fn agent_markers_default_json_and_explicit_choices_win() {
    use super::parse_with_ci;
    for marker in dx_process::AGENT_ENVS {
        let pairs = [(marker, "1")];
        let env = env_of(&pairs);
        let got = parse_with(&strings(&["test"]), &env).expect("agent");
        assert_eq!(got.output, OutputMode::Json, "{marker}");
        assert!(got.agent, "{marker}");
    }
    let env = env_of(&[("CLAUDECODE", "1")]);
    let got = parse_with(&strings(&["test", "--output=text"]), &env).expect("flag wins");
    assert_eq!(got.output, OutputMode::Text { quiet: false });
    let env_second = env_of(&[("CLAUDECODE", "1"), ("DX_OUTPUT", "text")]);
    let got_second = parse_with(&strings(&["test"]), &env_second).expect("env wins");
    assert_eq!(got_second.output, OutputMode::Text { quiet: false });
    let env_third = env_of(&[("CLAUDECODE", "")]);
    let got_third = parse_with(&strings(&["test"]), &env_third).expect("empty");
    assert_eq!(got_third.output, OutputMode::Text { quiet: false });
    assert!(!got_third.agent);
    let env_fourth = env_of(&[("CLAUDECODE", "1")]);
    let got_fourth =
        parse_with_ci(&strings(&["test"]), &env_fourth, true).expect("ci ignores agents");
    assert_eq!(got_fourth.output, OutputMode::Text { quiet: false });
    assert!(!got_fourth.agent);
}

#[test]
fn init_apply_ignores_the_agent_json_default() {
    let env = env_of(&[("CLAUDECODE", "1")]);
    let got = parse_with(&strings(&["init", "--apply"]), &env).expect("apply");
    assert_eq!(got.output, OutputMode::Text { quiet: false });
    let got_second = parse_with(&strings(&["init"]), &env).expect("plan");
    assert_eq!(got_second.output, OutputMode::Json);
    let got_third =
        parse_with(&strings(&["init", "--apply", "--output=json"]), &env).expect("parses");
    assert_eq!(got_third.output, OutputMode::Json);
}

#[test]
fn ci_ignores_preference_env_but_keeps_flags() {
    use super::parse_with_ci;
    let env = env_of(&[("DX_OUTPUT", "json")]);
    let got = parse_with_ci(&strings(&["lint"]), &env, true).expect("ci parses");
    assert_eq!(got.output, OutputMode::Text { quiet: false });
    let got_second =
        parse_with_ci(&strings(&["lint", "--output=json"]), &env, true).expect("flags win in ci");
    assert_eq!(got_second.output, OutputMode::Json);
    let got_third = parse_with(&strings(&["lint"]), &env).expect("non-ci reads env");
    assert_eq!(got_third.output, OutputMode::Json);
}
