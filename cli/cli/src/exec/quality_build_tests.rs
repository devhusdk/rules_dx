use super::test_support::*;

fn aspects_of(argv: &[String]) -> Vec<String> {
    argv.iter()
        .find_map(|arg| arg.strip_prefix("--aspects="))
        .expect("aspects flag")
        .split(',')
        .map(|aspect| {
            aspect
                .rsplit_once('%')
                .map_or(aspect, |(_, name)| name)
                .to_owned()
        })
        .collect()
}

fn clean_harness(name: &str) -> Harness {
    let mut harness = Harness::new(name);
    harness.write_source("MODULE.bazel", "module(name = \"rules_dx\")\n");
    harness.write_source("src/a.py", "x = 1\n");
    harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![]),
    );
    harness
}

fn names(labels: &[&str]) -> Vec<String> {
    aspects_of(&[format!("--aspects={}", labels.join(","))])
}

#[test]
fn each_quality_command_runs_one_build_with_every_aspect() {
    for (command, parsed) in [
        ("lint", dx_plan::args::Command::Lint),
        ("format", dx_plan::args::Command::Format),
        ("typecheck", dx_plan::args::Command::Typecheck),
    ] {
        let harness = clean_harness(&format!("one-build-{command}"));
        let (code, out, err) = harness.run(&[command, "--output=text"]);
        assert_eq!(code, 0, "{command}: {out}{err}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), 1, "{command}: {builds:?}");
        assert_eq!(
            aspects_of(&builds[0]),
            names(&{
                let found = dx_plan::plan::bundles(&[parsed], None);
                [found.providers, found.aspects].concat()
            }),
            "{command}"
        );
        let sets: Vec<&String> = builds[0]
            .iter()
            .filter(|arg| arg.starts_with("--repo_env=DX_QUALITY_SET="))
            .collect();
        assert_eq!(sets.len(), 1, "{command}: {builds:?}");
    }
}

#[test]
fn a_repeated_command_runs_the_same_single_build() {
    let harness = clean_harness("one-build-repeated");
    assert_eq!(harness.run(&["lint", "--output=text"]).0, 0);
    assert_eq!(harness.run(&["lint", "--output=text"]).0, 0);
    let builds = harness.build_argv.borrow();
    assert_eq!(builds.len(), 2, "{builds:?}");
    assert_eq!(aspects_of(&builds[0]), aspects_of(&builds[1]));
}

#[test]
fn unsafe_reaches_the_build_argv_and_the_started_event() {
    const PARAMETER: &str = "--aspects_parameters=unsafe_fixes=true";
    let harness = clean_harness("build-unsafe");
    let (code, out, _) = harness.run(&["lint", "--apply", "--unsafe", "--output=json"]);
    assert_eq!(code, 0, "{out}");
    let started: serde_json::Value =
        serde_json::from_str(out.lines().next().expect("started line")).expect("json");
    assert_eq!(started["event"], "command_started");
    assert_eq!(started["unsafe_fixes"], true);
    assert!(
        harness.build_argv.borrow()[0]
            .iter()
            .any(|arg| arg == PARAMETER)
    );

    let harness = clean_harness("build-safe");
    let (code, out, _) = harness.run(&["lint", "--apply", "--output=json"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        !out.lines()
            .next()
            .expect("started line")
            .contains("unsafe_fixes")
    );
    assert!(
        !harness.build_argv.borrow()[0]
            .iter()
            .any(|arg| arg.contains("aspects_parameters"))
    );
}

#[test]
fn unsafe_apply_prints_one_text_notice() {
    let harness = umbrella_findings("unsafe-notice");
    let (code, out, _) = harness.run(&["lint", "--apply", "--unsafe", "--output=text"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        out.matches("--unsafe: fixes the tools mark unsafe").count(),
        1,
        "{out}"
    );
    let harness = umbrella_findings("safe-no-notice");
    let (_, out, _) = harness.run(&["lint", "--apply", "--output=text"]);
    assert!(!out.contains("--unsafe"), "{out}");
}

fn quality_set(argv: &[String]) -> Vec<String> {
    argv.iter()
        .find_map(|arg| arg.strip_prefix("--repo_env=DX_QUALITY_SET="))
        .expect("DX_QUALITY_SET")
        .split(',')
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_rules_dx_scope_requests_only_the_families_of_its_source_files() {
    let run = |name: &str, target: &str| {
        let harness = clean_harness(name);
        harness.write_source("pkg/BUILD.bazel", "");
        for _ in 0..2 {
            harness.query.script_graph(&[
                graph_rule("//pkg:docs", &["//pkg:README.md"], &[]),
                graph_rule("//pkg:lib", &["//pkg:lib.rs"], &[]),
            ]);
        }
        let (code, out, err) = harness.run(&["lint", target, "--output=text"]);
        assert_eq!(code, 0, "{target}: {out}{err}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), 1, "{target}: {builds:?}");
        quality_set(&builds[0])
    };
    let docs = run("seed-families-docs", "//pkg:docs");
    assert!(docs.contains(&"markdown".to_owned()), "{docs:?}");
    assert!(!docs.contains(&"rust".to_owned()), "{docs:?}");
    let lib = run("seed-families-lib", "//pkg:lib");
    assert!(lib.contains(&"rust".to_owned()), "{lib:?}");
    let all = dx_plan::plan::bundles(&[dx_plan::args::Command::Lint], None).families;
    assert!(
        docs.len() < all.len() && lib.len() < all.len(),
        "{docs:?} {lib:?} {all:?}"
    );
}
