use dx_testing::Run;

fn ok(run: &Run, what: &str) {
    assert_eq!(run.status.code(), Some(0), "{what}: {}", run.combined());
}

fn bazel(case: &dx_nested::Case, args: &[String]) -> Run {
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let env = dx_nested_fixtures::hermetic_env().unwrap_or_else(|error| panic!("{error}"));
    let env: Vec<(&str, &str)> = env
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    case.bazel_with(&argv, &env)
}

#[test]
fn consumer_builds_tests_and_covers_offline() {
    let set = std::env::var("DX_NESTED_CACHE_SET").expect("DX_NESTED_CACHE_SET names the set");
    let manifest =
        dx_nested_fixtures::hermetic_manifest().unwrap_or_else(|error| panic!("{error}"));
    let case = dx_nested_fixtures::hermetic(&set).unwrap_or_else(|error| panic!("{error}"));
    case.use_fixture_lock(&set);
    let commands = dx_nested_fixtures::hermetic_commands(&manifest);

    ok(&bazel(&case, &commands.test), "bazel test");

    for (label, marker, build) in &commands.failures {
        let run = bazel(&case, build);
        let log = run.combined();
        assert_ne!(run.status.code(), Some(0), "{label} must fail to build");
        assert!(
            log.contains(marker.as_str()),
            "{label} fails without {marker:?}: {log}"
        );
    }

    if let Some(coverage) = &commands.coverage {
        ok(&bazel(&case, coverage), "bazel coverage");
        let report =
            dx_testing::read_text(&case.root().join("bazel-out/_coverage/_coverage_report.dat"));
        let sources = hermetic::coverage_sources(&report).unwrap_or_else(|error| panic!("{error}"));
        hermetic::check_coverage(&sources, &manifest).unwrap_or_else(|error| panic!("{error}"));
    }
}
