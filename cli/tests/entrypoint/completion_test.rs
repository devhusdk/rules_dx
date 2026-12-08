//! Checks the shell completion candidates of the consumer entry point.
use std::env;
use std::fs;

type Failure = Box<dyn std::error::Error>;

fn read(key: &str) -> Result<String, Failure> {
    let rel =
        env::var(key).map_err(|error| format!("{key} must name a captured output: {error}"))?;
    let path = dx_testing::resolve_runfiles(&rel);
    let text =
        fs::read_to_string(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    Ok(text)
}

fn candidates(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("candidate="))
        .collect()
}

fn assert_quiet(name: &str, text: &str) {
    assert!(
        text.lines().any(|line| line == "stderr_bytes=0"),
        "{name} must complete without terminal noise: {text}"
    );
}

#[test]
fn the_shell_callback_queries_the_flag_workspace_with_ordered_startup_tokens() {
    let flag = read("DX_COMPLETION_FLAG").unwrap();
    assert_quiet("flag", &flag);
    assert_eq!(
        candidates(&flag),
        vec!["//pkg:alpha", "//pkg:another"],
        "the bash callback must offer the probe labels that match: {flag}"
    );
    let argv = read("DX_COMPLETION_ARGV").unwrap();
    let lines: Vec<&str> = argv.lines().collect();
    assert_eq!(
        lines,
        vec![
            "ROOT/consumer ws \u{fc}",
            "--nohome_rc",
            "--nosystem_rc",
            "--noblock_for_lock",
            "--output_base=ROOT/base \u{fc}",
            "--output_user_root=ROOT/user root",
            "query",
            "--output=label",
            "kind(rule, //pkg:*)",
        ],
        "the query must run in the selected workspace with the typed startup tokens before the verb"
    );
}

#[test]
fn the_shell_callback_follows_the_environment_workspace() {
    let env = read("DX_COMPLETION_ENV").unwrap();
    assert_quiet("env", &env);
    let got = candidates(&env);
    assert!(got.contains(&"//lib/..."), "env: {env}");
    assert!(!got.contains(&"//pkg/..."), "env: {env}");
}

#[test]
fn failed_queries_degrade_quietly() {
    let failed = read("DX_COMPLETION_FAILED_QUERY").unwrap();
    assert_quiet("failed query", &failed);
    assert!(
        candidates(&failed).iter().all(|value| !value.contains(':')),
        "a failed query offers no targets: {failed}"
    );
}
