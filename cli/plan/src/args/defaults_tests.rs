use super::super::{ArgsError, OperationMode};
use super::{parse_with, parse_with_ci};
use dx_adopt::defaults::ENV_DEFAULTS;
use dx_output::OutputMode;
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
fn agent_markers_default_json_and_explicit_choices_win() {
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
fn the_output_flag_beats_the_environment_and_ci_reads_only_the_flag() {
    const TEXT: OutputMode = OutputMode::Text { quiet: false };
    const QUIET: OutputMode = OutputMode::Text { quiet: true };
    for (words, dx_output, is_ci, want) in [
        (&["lint"][..], None, false, Ok(TEXT)),
        (&["lint", "--quiet"], None, false, Ok(QUIET)),
        (&["lint"], Some("json"), false, Ok(OutputMode::Json)),
        (&["build"], Some("json"), false, Ok(OutputMode::Json)),
        (&["lint"], Some(""), false, Ok(TEXT)),
        (&["lint", "--output=text"], Some("json"), false, Ok(TEXT)),
        (&["completion", "bash"], Some("json"), false, Ok(TEXT)),
        (&["lint"], Some("json"), true, Ok(TEXT)),
        (&["lint"], Some("yaml"), true, Ok(TEXT)),
        (&["lint", "--output=json"], None, true, Ok(OutputMode::Json)),
        (&["init"], Some("yaml"), false, Err("yaml")),
    ] {
        let pairs: Vec<(&str, &str)> = dx_output
            .map(|value| ("DX_OUTPUT", value))
            .into_iter()
            .collect();
        let got = parse_with_ci(&strings(words), &env_of(&pairs), is_ci).map(|got| got.output);
        let want = want.map_err(|value| ArgsError::BadOutput {
            value: value.to_owned(),
        });
        assert_eq!(got, want, "{words:?} DX_OUTPUT={dx_output:?} ci={is_ci}");
    }
}
