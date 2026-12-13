use super::*;
use crate::resolve::FakeQuery;
use crate::resolve::rule_graph;
use dx_test_scratch::write_settled as write;
use dx_testing::cli::{graph_rule, graph_stdout};

fn graph_argv() -> Vec<String> {
    rule_graph::query_argv(Path::new("/w"), &[])
}

fn workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-resolve-graph-seed-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"w\")\n").unwrap();
    write(root, "pkg/BUILD.bazel", "").unwrap();
    write(root, "pkg/defs.bzl", "").unwrap();
    write(root, "pkg/a.py", "x = 1\n").unwrap();
    write(root, "other/BUILD.bazel", "").unwrap();
    write(root, "other/b.py", "y = 1\n").unwrap();
    scratch
}

fn lines(rules: &[(&str, &[&str])]) -> String {
    let rendered: Vec<String> = rules
        .iter()
        .map(|(name, inputs)| graph_rule(name, inputs, &[]))
        .collect();
    graph_stdout(&rendered)
}

fn base_graph() -> String {
    lines(&[
        ("//pkg:a", &["@ext//:lib", "//pkg:a.py"]),
        ("//other:b", &["//other:b.py"]),
        ("@ext//:lib", &[]),
        ("@ext//:toolchain_type", &["@ext//:BUILD"]),
    ])
}

fn served(root: &Path) -> Vec<u8> {
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    query.served_graph().expect("a full query serves its graph")
}

fn seeded(root: &Path, seed: Vec<u8>, fake: &FakeQuery) -> QueryResult {
    let query = PersistentGraphQuery::new(fake);
    query.offer_graph(seed);
    let result = query.run_query(&graph_argv(), root).unwrap();
    assert_eq!(
        query
            .served_graph()
            .and_then(|body| unpack(&body).map(|(_, records)| records.to_vec())),
        Some(result.stdout.clone()),
        "the answer is served for the next baseline"
    );
    result
}

fn compacted(rules: &[(&str, &[&str])]) -> Vec<u8> {
    compact(&lines(rules)).unwrap()
}

#[test]
fn a_seed_requeries_only_the_packages_whose_build_file_or_file_names_changed() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    write(root, "pkg/c.py", "z = 1\n").unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&lines(&[
        ("//pkg:a", &["@ext//:new", "//other:b"]),
        ("//other:b", &["//other:b.py"]),
        ("@ext//:new", &[]),
    ]))]);
    let got = seeded(root, seed, &fake);
    assert_eq!(fake.expressions(), ["kind('rule', deps(\"//pkg:all\"))"]);
    assert!(
        fake.calls()[0]
            .0
            .iter()
            .any(|arg| arg.starts_with("--query_file="))
    );
    assert_eq!(
        got.stdout,
        compacted(&[
            ("@ext//:toolchain_type", &["@ext//:BUILD"]),
            ("//pkg:a", &["@ext//:new", "//other:b"]),
            ("//other:b", &["//other:b.py"]),
            ("@ext//:new", &[]),
        ]),
        "a repo only the old package used is dropped, one no edge reaches stays"
    );
}

#[test]
fn a_seed_with_the_same_names_is_used_without_bazel() {
    let first = workspace();
    let seed = served(first.path());
    let second = workspace();
    write(second.path(), "pkg/a.py", "x = 2\n").unwrap();
    let fake = FakeQuery::new(Vec::new());
    let got = seeded(second.path(), seed, &fake);
    assert_eq!(fake.calls(), []);
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
}

#[test]
fn a_deleted_package_drops_its_rules_without_bazel() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    fs::remove_file(root.join("other/BUILD.bazel")).unwrap();
    let fake = FakeQuery::new(Vec::new());
    let got = seeded(root, seed, &fake);
    assert_eq!(fake.calls(), []);
    assert_eq!(
        got.stdout,
        compacted(&[
            ("//pkg:a", &["@ext//:lib", "//pkg:a.py"]),
            ("@ext//:lib", &[]),
            ("@ext//:toolchain_type", &["@ext//:BUILD"]),
        ])
    );
}

#[test]
fn an_added_build_file_requeries_its_package_and_the_one_that_held_its_files() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    write(root, "pkg/sub/BUILD.bazel", "").unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&lines(&[
        ("//pkg:a", &["@ext//:lib", "//pkg:a.py"]),
        ("@ext//:lib", &[]),
    ]))]);
    drop(seeded(root, seed, &fake));
    assert_eq!(
        fake.expressions(),
        ["kind('rule', deps(\"//pkg:all\" + \"//pkg/sub:all\"))"]
    );
}

#[test]
fn a_seed_is_not_used_when_more_than_build_files_and_file_names_changed() {
    let edits: [(&str, &str); 4] = [
        ("pkg/defs.bzl", "# edit\n"),
        ("MODULE.bazel", "module(name = \"w\", version = \"1\")\n"),
        ("user.bazelrc", "build --jobs=3\n"),
        ("nested/MODULE.bazel", "module(name = \"n\")\n"),
    ];
    for (rel, text) in edits {
        let scratch = workspace();
        let root = scratch.path();
        let seed = served(root);
        write(root, rel, text).unwrap();
        let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
        drop(seeded(root, seed, &fake));
        assert_eq!(
            fake.calls()[0].0,
            graph_argv(),
            "{rel} runs the whole query"
        );
    }
}

#[test]
fn a_build_file_inside_a_nested_repo_runs_the_whole_query() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "nested/REPO.bazel", "").unwrap();
    let seed = served(root);
    write(root, "nested/BUILD.bazel", "").unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    drop(seeded(root, seed, &fake));
    assert_eq!(fake.calls()[0].0, graph_argv());
}

#[test]
fn a_seed_for_other_options_or_a_failed_package_query_runs_the_whole_query() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    let mut other = graph_argv();
    other.insert(1, "--output_base=/o".to_owned());
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let query = PersistentGraphQuery::new(&fake);
    query.offer_graph(seed.clone());
    drop(query.run_query(&other, root).unwrap());
    assert_eq!(fake.calls()[0].0, other, "the request must match");

    write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    let failing = FakeQuery::new(vec![
        FakeQuery::failed("boom"),
        FakeQuery::ok(&base_graph()),
    ]);
    let got = seeded(root, seed, &failing);
    assert_eq!(failing.calls().len(), 2);
    assert_eq!(failing.calls()[1].0, graph_argv());
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
}

#[test]
fn a_cache_hit_serves_the_entry() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    let fake = FakeQuery::new(Vec::new());
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    assert_eq!(fake.calls(), []);
    assert_eq!(query.served_graph(), Some(seed));
}
