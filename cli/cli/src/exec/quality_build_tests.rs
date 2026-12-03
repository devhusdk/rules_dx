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

fn families(argv: &[String]) -> Vec<String> {
    argv.iter()
        .find_map(|arg| arg.strip_prefix("--repo_env=DX_QUALITY_SET="))
        .expect("quality set")
        .split(',')
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_target_takes_the_families_of_the_sources_it_reads_from_other_packages() {
    let rows: [(&str, &str, Vec<String>, &str, bool); 5] = [
        (
            "//app:lib",
            "//app/gen:x.py",
            vec![graph_rule("//app:lib", &["//app/gen:x.py"], &[])],
            "python",
            true,
        ),
        (
            "//app:lib",
            "//app:files",
            vec![
                graph_rule("//app:lib", &["//app:files"], &[]),
                graph_rule_of_kind("//app:files", "filegroup", &["//app/gen:x.py"], &[]),
            ],
            "python",
            true,
        ),
        (
            "//app:lib",
            "//app:notes.md",
            vec![graph_rule("//app:lib", &["//app:notes.md"], &[])],
            "python",
            false,
        ),
        (
            "//gazelle/java:compile_test",
            "//tools/testing:gazelle_compile_test.rs",
            vec![graph_rule(
                "//gazelle/java:compile_test",
                &["//tools/testing:gazelle_compile_test.rs"],
                &[],
            )],
            "rust",
            true,
        ),
        (
            "//gazelle/java:compile_test",
            "//gazelle/java:notes.md",
            vec![graph_rule(
                "//gazelle/java:compile_test",
                &["//gazelle/java:notes.md"],
                &[],
            )],
            "rust",
            false,
        ),
    ];
    for (index, (rule, inputs, graph, family, present)) in rows.into_iter().enumerate() {
        let mut harness = Harness::new(&format!("cross-package-sources-{index}"));
        for (path, text) in [
            ("app/BUILD.bazel", ""),
            ("app/notes.md", "# notes\n"),
            ("app/gen/BUILD.bazel", ""),
            ("app/gen/x.py", "x = 1\n"),
            ("gazelle/java/BUILD.bazel", ""),
            ("gazelle/java/notes.md", "# notes\n"),
            ("tools/testing/BUILD.bazel", ""),
            ("tools/testing/gazelle_compile_test.rs", "fn main() {}\n"),
        ] {
            harness.write_source(path, text);
        }
        harness
            .results
            .insert(rule.to_owned(), harness.valid_result(vec![], vec![]));
        harness.query.stand_graph(&graph);
        let (code, out, err) = harness.run(&["lint", rule, "--output=text"]);
        assert_eq!(code, 0, "{rule} {inputs}: {out}{err}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), 1, "{builds:?}");
        assert_eq!(
            families(&builds[0]).iter().any(|id| id == family),
            present,
            "{rule} reading {inputs}: {builds:?}"
        );
    }
}

#[test]
fn each_quality_command_runs_one_build_over_the_families_in_scope() {
    for (command, want) in [
        (
            "lint",
            &[
                "asciidoc",
                "core",
                "css",
                "gherkin",
                "go_module",
                "graphql",
                "html",
                "json",
                "jupyter",
                "markdown",
                "objc",
                "oci_image",
                "protobuf",
                "python",
                "rst",
                "starlark",
                "text",
                "toml",
            ][..],
        ),
        (
            "format",
            &[
                "asciidoc",
                "core",
                "css",
                "gherkin",
                "go_module",
                "graphql",
                "html",
                "json",
                "jupyter",
                "markdown",
                "objc",
                "protobuf",
                "python",
                "rst",
                "starlark",
                "toml",
            ][..],
        ),
        (
            "typecheck",
            &[
                "asciidoc",
                "core",
                "css",
                "gherkin",
                "go_module",
                "graphql",
                "html",
                "json",
                "jupyter",
                "markdown",
                "objc",
                "oci_image",
                "protobuf",
                "python",
                "rst",
                "starlark",
                "toml",
            ][..],
        ),
    ] {
        let harness = clean_harness(&format!("one-build-{command}"));
        let (code, out, err) = harness.run(&[command, "--output=text"]);
        assert_eq!(code, 0, "{command}: {out}{err}");
        let builds = harness.build_argv.borrow();
        assert_eq!(builds.len(), 1, "{command}: {builds:?}");
        let sets: Vec<&String> = builds[0]
            .iter()
            .filter(|arg| arg.starts_with("--repo_env=DX_QUALITY_SET="))
            .collect();
        assert_eq!(families(&builds[0]), want, "{command}");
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
