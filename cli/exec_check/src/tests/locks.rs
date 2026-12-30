use crate::test_support::Harness;
use dx_cli_testing::{bazel_argv, dx_notes, intended_witness, without_bep_file};
use dx_plan::plan::{GENERATE_ENV_DEPENDENCY_SETS, PROBE_EXPR};

fn untimed_notes(err: &str) -> Vec<&str> {
    dx_notes(err)
        .into_iter()
        .filter(|note| !note.starts_with("phase "))
        .collect()
}

#[test]
fn check_names_the_dependency_sets_and_only_checks_their_locks() {
    let (mut harness, hub) = Harness::composer_lock("check-lock-to-build");
    harness.app_code = Some(0i32);
    let (code, out, err) = harness.run(&["check"]);
    let resolver = hub.resolver.as_deref().expect("resolver");
    let runs = harness.resolver_runs(resolver);
    assert_eq!(runs.len(), 1, "{out}{err}");
    assert!(runs[0].iter().any(|arg| arg == "--check"), "{runs:?}");
    assert_eq!(
        (code, untimed_notes(&err)),
        (
            1i32,
            vec![
                "incomplete_results: no test.xml artifacts were reported",
                "phases: generate clean, format clean, lint clean, typecheck clean, test failed"
            ]
        )
    );
    let seen = harness.seen_env.borrow();
    let sets = seen
        .iter()
        .flatten()
        .find_map(|pair| (pair.0 == GENERATE_ENV_DEPENDENCY_SETS).then_some(pair.1.as_str()));
    assert_eq!(sets, Some(r#"[{"dir":"php","name":"web"}]"#), "{seen:?}");
}

#[test]
fn lock_resolvers_carry_the_bazel_options_after_the_double_dash() {
    let options = ["--config=ci", "--jobs=3"];
    for words in [
        ["generate", "--apply", "--", "--config=ci", "--jobs=3"],
        ["check", "--apply", "--", "--config=ci", "--jobs=3"],
    ] {
        let (mut harness, hub) = Harness::composer_lock(&format!("lock-options-{}", words[0]));
        harness.intended = Some(intended_witness("default", true, "", ""));
        let resolver = hub.resolver.as_deref().expect("resolver");
        let (_, out, err) = harness.run(&words);
        let builds: Vec<Vec<String>> = harness
            .build_argv
            .borrow()
            .iter()
            .filter(|argv| argv.last().map(String::as_str) == Some(resolver))
            .map(|argv| without_bep_file(argv))
            .collect();
        let runs = harness.resolver_runs(resolver);
        let queries = harness.query.calls.borrow();
        let cqueries: Vec<Vec<String>> = queries
            .iter()
            .filter(|argv| argv.last().map(String::as_str) == Some(resolver))
            .cloned()
            .collect();
        let dir = harness.workspace.join("php").to_string_lossy().into_owned();
        assert_eq!(
            (builds, runs, cqueries),
            (
                vec![bazel_argv(
                    "build",
                    &options,
                    &[
                        "--remote_download_outputs=toplevel",
                        "--keep_going",
                        resolver
                    ]
                )],
                vec![bazel_argv(
                    "run",
                    &options,
                    &[resolver, "--", "--dir", &dir]
                )],
                vec![bazel_argv(
                    "cquery",
                    &options,
                    &["--keep_going", "--output=starlark", PROBE_EXPR, resolver]
                )]
            ),
            "{words:?}\n{out}{err}"
        );
    }
}

#[test]
fn a_crashed_lock_tools_probe_fails_the_apply() {
    for code in [33i32, 37i32] {
        let (mut harness, hub) = Harness::composer_lock(&format!("check-lock-probe-{code}"));
        harness.intended = Some(intended_witness("default", true, "", ""));
        let resolver = hub.resolver.as_deref().expect("resolver");
        harness
            .query
            .script_failure(code, "FATAL: bazel ran out of memory and crashed\n");
        let (exit, out, err) = harness.run(&["check", "--apply"]);
        assert_ne!(exit, 0i32, "probe exit {code}\n{out}{err}");
        assert_eq!(
            untimed_notes(&err),
            [
                "preparing the lock tools with Bazel".to_owned(),
                format!(
                    "lock of web not written: {resolver} has no probe answer: bazel cquery exited {code}"
                ),
                "phases: generate findings, format clean, lint clean, typecheck clean".to_owned()
            ]
        );
        assert!(harness.resolver_runs(resolver).is_empty(), "{err}");
    }
}
