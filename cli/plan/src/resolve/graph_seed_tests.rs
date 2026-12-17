use super::*;
use crate::resolve::FakeQuery;
use crate::resolve::RuleGraph;
use crate::resolve::repository_query::with_repository_options;
use crate::resolve::rule_graph;
use dx_test_scratch::write_settled as write;
use dx_testing::cli::{graph_rule, graph_stdout, strings};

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

fn build_file(name: &str, loads: &[&str]) -> String {
    serde_json::json!({
        "type": "SOURCE_FILE",
        "sourceFile": {"name": name, "subinclude": loads},
    })
    .to_string()
}

fn base_graph() -> String {
    let mut text = lines(&[
        ("//pkg:a", &["@ext//:lib", "//pkg:a.py"]),
        ("//other:b", &["//other:b.py"]),
        ("@ext//:lib", &[]),
        ("@ext//:toolchain_type", &["@ext//:BUILD"]),
    ]);
    for line in [
        build_file("//pkg:BUILD.bazel", &["//pkg:defs.bzl"]),
        build_file("//other:BUILD.bazel", &["@ext//:x.bzl", "@ext//:y.bzl"]),
        build_file("@ext//:BUILD", &["//pkg:shared.bzl"]),
    ] {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn full(deps: &str) -> String {
    format!("let graph = deps({deps}) in kind('rule', $graph) + buildfiles($graph)")
}

fn ext_changed() -> SeedRepos {
    SeedRepos {
        changed: ["ext+".to_owned()].into(),
        mapping: [("ext".to_owned(), "ext+".to_owned())].into(),
    }
}

fn served(root: &Path) -> Vec<u8> {
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    assert_eq!(fake.expressions(), [full("//...")]);
    query
        .served_graph()
        .expect("a full query serves its graph")
        .body
        .to_vec()
}

fn loaded(seed: Vec<u8>) -> GraphLoader {
    Box::new(move || Some(seed))
}

fn counted(seed: Option<Vec<u8>>, loads: &Rc<Cell<usize>>) -> GraphLoader {
    let loads = Rc::clone(loads);
    Box::new(move || {
        loads.set(loads.get() + 1);
        seed
    })
}

fn seeded(root: &Path, seed: Vec<u8>, fake: &FakeQuery) -> QueryResult {
    seeded_with(root, seed, Some(SeedRepos::default()), fake)
}

fn seeded_with(
    root: &Path,
    seed: Vec<u8>,
    repos: Option<SeedRepos>,
    fake: &FakeQuery,
) -> QueryResult {
    let query = PersistentGraphQuery::new(fake);
    query.offer_graph(loaded(seed), repos);
    let result = query.run_query(&graph_argv(), root).unwrap();
    assert_eq!(
        query
            .served_graph()
            .and_then(|served| Seed::unpack(&served.body).map(|unpacked| unpacked.records.to_vec())),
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
    assert_eq!(
        fake.expressions(),
        [full("siblings(\"//pkg:BUILD.bazel\")")]
    );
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
        [full(
            "siblings(\"//pkg:BUILD.bazel\") + siblings(\"//pkg/sub:BUILD.bazel\")"
        )]
    );
}

#[test]
fn a_changed_bzl_requeries_only_the_packages_that_load_it() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    write(root, "pkg/defs.bzl", "# edit\n").unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&lines(&[(
        "//pkg:a",
        &["@ext//:lib", "//pkg:a.py"],
    )]))]);
    drop(seeded(root, seed.clone(), &fake));
    assert_eq!(
        fake.expressions(),
        [full("siblings(\"//pkg:BUILD.bazel\")")]
    );

    write(root, "pkg/shared.bzl", "# added\n").unwrap();
    let fresh = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    drop(seeded(root, seed, &fresh));
    assert_eq!(
        fresh.expressions(),
        [full(
            "siblings(\"//pkg:BUILD.bazel\") + \"@ext//:lib\" + \"@ext//:toolchain_type\""
        )],
        "an external package that loads it re-queries its rules, an added file its package"
    );
}

#[test]
fn a_changed_bzl_requeries_a_package_that_loads_it_without_a_listed_build_file() {
    let scratch = workspace();
    let root = scratch.path();
    write(
        root,
        "other/BUILD.bazel",
        "load(\"//pkg:defs.bzl\", \"x\")\n",
    )
    .unwrap();
    let seed = served(root);
    write(root, "pkg/defs.bzl", "# edit\n").unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    drop(seeded(root, seed, &fake));
    assert_eq!(
        fake.expressions(),
        [full(
            "siblings(\"//other:BUILD.bazel\") + siblings(\"//pkg:BUILD.bazel\")"
        )],
        "the query can list a BUILD file without its loads, so the files are read as well"
    );
}

fn with_set(set: &str) -> Vec<String> {
    with_repository_options(
        &graph_argv(),
        &[format!("--repo_env={QUALITY_SET_ENV}={set}")],
    )
}

fn quality_graph() -> String {
    let mut text = base_graph();
    text.push_str(&build_file(
        "//other:BUILD.bazel",
        &["//core/quality:bundles.bzl", "@dx_quality//:bundles.bzl"],
    ));
    text.push('\n');
    text
}

#[test]
fn a_new_quality_set_requeries_only_the_packages_that_load_dx_quality() {
    let scratch = workspace();
    let root = scratch.path();
    let first = FakeQuery::new(vec![FakeQuery::ok(&quality_graph())]);
    drop(
        PersistentGraphQuery::new(&first)
            .run_query(&with_set("rust,text"), root)
            .unwrap(),
    );
    assert_eq!(first.expressions(), [full("//...")]);

    let refresh = FakeQuery::new(vec![FakeQuery::ok(&lines(&[(
        "//other:b",
        &["//other:b.py"],
    )]))]);
    drop(
        PersistentGraphQuery::new(&refresh)
            .run_query(&with_set("rust,starlark,text"), root)
            .unwrap(),
    );
    assert_eq!(
        refresh.expressions(),
        [full("siblings(\"//other:BUILD.bazel\")")],
        "its aspect edges follow the set"
    );
    assert!(
        refresh.calls()[0]
            .0
            .contains(&format!("--repo_env={QUALITY_SET_ENV}=rust,starlark,text")),
        "{:?}",
        refresh.calls()
    );

    let again = FakeQuery::new(Vec::new());
    drop(
        PersistentGraphQuery::new(&again)
            .run_query(&with_set("rust,starlark,text"), root)
            .unwrap(),
    );
    assert_eq!(again.calls(), []);
}

fn main_with_set(set: &str) -> Vec<String> {
    let mut argv = with_set(set);
    if let Some(last) = argv.last_mut() {
        "kind('rule', //...)".clone_into(last);
    }
    argv
}

#[test]
fn only_a_full_graph_of_the_same_quality_set_answers_the_main_graph_query() {
    let scratch = workspace();
    let root = scratch.path();
    let first = FakeQuery::new(vec![FakeQuery::ok(&quality_graph())]);
    drop(
        PersistentGraphQuery::new(&first)
            .run_query(&with_set("rust,text"), root)
            .unwrap(),
    );

    let same = FakeQuery::new(Vec::new());
    drop(
        PersistentGraphQuery::new(&same)
            .run_query(&main_with_set("rust,text"), root)
            .unwrap(),
    );
    assert_eq!(same.calls(), []);

    let other = FakeQuery::new(vec![FakeQuery::ok(&lines(&[(
        "//other:b",
        &["//other:b.py"],
    )]))]);
    drop(
        PersistentGraphQuery::new(&other)
            .run_query(&main_with_set("rust,starlark,text"), root)
            .unwrap(),
    );
    assert_eq!(other.expressions(), ["kind('rule', //...)"]);
}

#[test]
fn a_new_quality_set_keeps_a_graph_that_never_loads_dx_quality() {
    let scratch = workspace();
    let root = scratch.path();
    let first = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let served = PersistentGraphQuery::new(&first)
        .run_query(&with_set("rust,text"), root)
        .unwrap();
    let unchanged = FakeQuery::new(Vec::new());
    let answer = PersistentGraphQuery::new(&unchanged)
        .run_query(&with_set("go,text"), root)
        .unwrap();
    assert_eq!(unchanged.calls(), []);
    assert_eq!(answer.stdout, served.stdout);
}

#[test]
fn a_changed_repo_requeries_the_packages_without_listed_loads() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "third/BUILD.bazel", "").unwrap();
    let mut graph = base_graph();
    graph.push_str(&lines(&[("//third:c", &[])]));
    let fake = FakeQuery::new(vec![FakeQuery::ok(&graph)]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    let seed = query
        .served_graph()
        .expect("a full query serves its graph")
        .body
        .to_vec();
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\", version = \"1\")\n",
    )
    .unwrap();
    let fresh = FakeQuery::new(vec![FakeQuery::ok(&graph)]);
    drop(seeded_with(root, seed, Some(ext_changed()), &fresh));
    assert_eq!(
        fresh.expressions(),
        [full(
            "siblings(\"//other:BUILD.bazel\") + siblings(\"//third:BUILD.bazel\") + \"@ext//:lib\" + \"@ext//:toolchain_type\""
        )]
    );
}

#[test]
fn a_changed_repo_requeries_its_packages_and_the_packages_that_load_from_it() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\", version = \"1\")\n",
    )
    .unwrap();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    drop(seeded_with(root, seed.clone(), Some(ext_changed()), &fake));
    assert_eq!(
        fake.expressions(),
        [full(
            "siblings(\"//other:BUILD.bazel\") + \"@ext//:lib\" + \"@ext//:toolchain_type\""
        )]
    );

    let unchanged = FakeQuery::new(Vec::new());
    drop(seeded(root, seed, &unchanged));
    assert_eq!(
        unchanged.calls(),
        [],
        "a MODULE.bazel edit that changes no repo"
    );
}

#[test]
fn a_required_external_rule_that_nothing_reaches_any_more_is_dropped() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\", version = \"1\")\n",
    )
    .unwrap();
    write(root, "pkg/defs.bzl", "# edit\n").unwrap();
    let fresh = graph_stdout(&[
        graph_rule("//pkg:a", &["//pkg:a.py"], &[]),
        graph_rule("//other:b", &["//other:b.py"], &[]),
        graph_rule("@ext//:lib", &[], &[]),
        graph_rule("@ext//:toolchain_type", &["@ext//:BUILD"], &[]),
        graph_rule("@ext//:tc", &[], &[]),
    ]);
    let fake = FakeQuery::new(vec![FakeQuery::ok(&fresh)]);
    let got = seeded_with(root, seed, Some(ext_changed()), &fake);
    let names = |bytes: &[u8]| record_names(bytes).expect("records");
    assert_eq!(
        names(&got.stdout),
        ["//pkg:a", "//other:b", "@ext//:toolchain_type", "@ext//:tc"],
        "a rule nothing reaches any more is dropped, a new one may sit behind a toolchain"
    );
}

#[test]
fn a_seed_is_not_used_when_the_change_cannot_be_narrowed() {
    let module = "module(name = \"w\")\n";
    let extension = "e = use_extension(\"//pkg:ext.bzl\", \"e\")\nuse_repo(e, \"r\")\n";
    let overridden = "override_repo(e, r = \"other\")\n";
    let edits: [(&str, &str, &str, Option<SeedRepos>); 6] = [
        (
            "MODULE.bazel",
            "",
            "module(name = \"w\", version = \"1\")\n",
            None,
        ),
        (
            "user.bazelrc",
            "",
            "build --jobs=3\n",
            Some(SeedRepos::default()),
        ),
        (
            "nested/MODULE.bazel",
            "",
            "module(name = \"n\")\n",
            Some(SeedRepos::default()),
        ),
        (
            "pkg/ext.bzl",
            extension,
            "# edit\n",
            Some(SeedRepos::default()),
        ),
        (
            "MODULE.bazel",
            extension,
            overridden,
            Some(SeedRepos::default()),
        ),
        (
            "MODULE.bazel",
            "",
            "",
            Some(SeedRepos {
                mapping: BTreeMap::new(),
                ..ext_changed()
            }),
        ),
    ];
    for (rel, setup, text, repos) in edits {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "MODULE.bazel", &format!("{module}{setup}")).unwrap();
        write(root, "pkg/ext.bzl", "").unwrap();
        let seed = served(root);
        let edited = if rel == "MODULE.bazel" {
            format!("{module}{setup}{text}# edit\n")
        } else {
            text.to_owned()
        };
        write(root, rel, &edited).unwrap();
        let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
        drop(seeded_with(root, seed, repos, &fake));
        assert_eq!(
            fake.expressions(),
            [full("//...")],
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
    assert_eq!(fake.expressions(), [full("//...")]);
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
    query.offer_graph(loaded(seed.clone()), Some(SeedRepos::default()));
    drop(query.run_query(&other, root).unwrap());
    assert_eq!(fake.calls()[0].0[1], other[1], "the request must match");
    assert_eq!(fake.expressions(), [full("//...")]);

    write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    let failing = FakeQuery::new(vec![
        FakeQuery::failed("boom"),
        FakeQuery::ok(&base_graph()),
    ]);
    let got = seeded(root, seed, &failing);
    assert_eq!(
        failing.expressions(),
        [full("siblings(\"//pkg:BUILD.bazel\")"), full("//...")]
    );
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
    let served = query.served_graph().expect("the entry is served");
    assert_eq!(*served.body, *seed);
    assert!(!served.unchanged, "a cache hit is not the offered graph");
}

#[test]
fn the_seed_loads_once_and_only_when_the_local_graph_misses() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = served(root);
    let loads = Rc::new(Cell::new(0));
    let idle = FakeQuery::new(Vec::new());
    let warm = PersistentGraphQuery::new(&idle);
    warm.offer_graph(
        counted(Some(seed.clone()), &loads),
        Some(SeedRepos::default()),
    );
    drop(warm.run_query(&graph_argv(), root).unwrap());
    assert_eq!(loads.get(), 0, "a local hit never loads the seed");

    write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    let fake = FakeQuery::new(vec![
        FakeQuery::ok(&base_graph()),
        FakeQuery::ok(&base_graph()),
    ]);
    let cold = PersistentGraphQuery::new(&fake);
    cold.offer_graph(counted(Some(seed), &loads), Some(SeedRepos::default()));
    for _ in 0..2 {
        fs::remove_dir_all(state::local_dir(root).join(RULE_GRAPH)).unwrap();
        drop(cold.run_query(&graph_argv(), root).unwrap());
    }
    assert_eq!(loads.get(), 1, "a miss loads the seed once");
    assert_eq!(
        fake.expressions(),
        vec![full("siblings(\"//pkg:BUILD.bazel\")"); 2]
    );

    let failing = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let unloaded = PersistentGraphQuery::new(&failing);
    unloaded.offer_graph(counted(None, &loads), Some(SeedRepos::default()));
    fs::remove_dir_all(state::local_dir(root).join(RULE_GRAPH)).unwrap();
    let got = unloaded.run_query(&graph_argv(), root).unwrap();
    assert_eq!(loads.get(), 2);
    assert_eq!(
        failing.expressions(),
        [full("//...")],
        "no seed runs the whole query"
    );
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
}

#[test]
fn only_a_seed_with_nothing_stale_is_served_unchanged() {
    let scratch = workspace();
    let root = scratch.path();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    let queried = query.served_graph().expect("a full query serves its graph");
    assert!(!queried.unchanged, "a full query changes the graph");
    fs::remove_dir_all(state::local_dir(root).join(RULE_GRAPH)).unwrap();
    let idle = FakeQuery::new(Vec::new());
    let seeded = PersistentGraphQuery::new(&idle);
    seeded.offer_graph(loaded(queried.body.to_vec()), Some(SeedRepos::default()));
    let got = seeded.run_query(&graph_argv(), root).unwrap();
    assert_eq!(idle.calls(), []);
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
    let served = seeded.served_graph().expect("the seed is served");
    assert!(served.unchanged, "nothing stale keeps the offered graph");
    assert_eq!(
        Seed::unpack(&served.body).map(|seed| seed.records.to_vec()),
        Some(got.stdout)
    );
}

fn partial(stdout: &str, stderr: &str) -> QueryResult {
    QueryResult {
        code: Some(KEEP_GOING_PARTIAL),
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[test]
fn an_unfetched_repo_links_its_users_to_the_labels_its_definition_names() {
    let scratch = workspace();
    let root = scratch.path();
    let definition = serde_json::json!({
        "canonicalName": "+ext+x",
        "repoRuleBzlLabel": "@@//pkg:defs.bzl",
        "attribute": [
            {"name": "build_script", "type": "LABEL", "stringValue": "//other:b"},
            {"name": "deps", "type": "LABEL_LIST", "stringListValue": ["@@y+//:dep"]},
            {"name": "build_file_content", "type": "STRING",
             "stringValue": "deps = [\"@sib//:s\", \"not a label\"]"},
        ],
    });
    let sibling = serde_json::json!({"canonicalName": "+ext+sib"});
    let stderr = format!(
        "ERROR: {0}/pkg/BUILD.bazel:1:1: no such package '@@+ext+x//': download is disabled\n\
         ERROR: {0}/pkg/BUILD.bazel:2:1: no such package '@@m+//': download is disabled\n",
        root.display()
    );
    let listed = lines(&[
        ("//pkg:a", &["@x//:lib", "//pkg:a.py"]),
        ("//pkg:c", &["@m//:lib"]),
        ("//other:b", &["//other:b.py"]),
    ]);
    let not_on_disk = |label: &str, repo: &str| {
        format!(
            "ERROR: Skipping '{label}': no such package '@@{repo}//': to fix, run\n\
             \tbazel fetch //...\n\
             External repository @@{repo} not found and fetching repositories is disabled.\n"
        )
    };
    let left = format!(
        "{}{}",
        not_on_disk("@m//:lib", "m+"),
        not_on_disk("@x//:lib", "+ext+x")
    );
    let fake = FakeQuery::new(vec![
        partial(&listed, &stderr),
        FakeQuery::ok(&format!("{definition}\n{sibling}\n")),
        FakeQuery::ok(r#"{"x": "+ext+x", "y": "y+", "m": "m+"}"#),
        FakeQuery::failed("ERROR: still unavailable on this host\n"),
        partial("", &left),
        FakeQuery::ok(&lines(&[
            ("@y//:dep", &["//other:b.py"]),
            ("@@+ext+sib//:s", &["//other:s.py"]),
        ])),
        FakeQuery::ok("{\"\": \"\", \"dep\": \"y+\", \"m\": \"m+\"}\n"),
    ]);
    let query = PersistentGraphQuery::new(&fake);
    let graph = RuleGraph::load(root, &query, &[]).expect("partial graph loads");
    let expressions = fake.expressions();
    assert_eq!(expressions.len(), 7, "{expressions:?}");
    assert_eq!(expressions[2], "");
    let fetch = &fake.calls()[3].0;
    assert!(fetch.contains(&"fetch".to_owned()), "{fetch:?}");
    assert!(!fetch.contains(&"--repository_disable_download".to_owned()));
    assert_eq!(expressions[4], full("set(\"@m//:lib\" \"@x//:lib\")"));
    assert!(
        on_disk(&fake.calls()[4].0),
        "after the host fetch only repos on disk are read"
    );
    assert_eq!(
        expressions[5],
        full("set(\"@@+ext+sib//:s\" \"@@y+//:dep\" \"@y//:dep\")")
    );
    assert!(
        fake.calls()[5]
            .0
            .contains(&"--repository_disable_download".to_owned())
    );
    assert!(
        !fake.calls()[5].0.contains(&"--nofetch".to_owned()),
        "a round may fetch the repos a definition names"
    );
    assert_eq!(expressions[6], "m+");
    assert_eq!(graph.unloaded_packages(), Vec::<String>::new());
    let seeds = |label: &str| graph.affected(&[label.to_owned()]);
    assert!(seeds("//other:b").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:b.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:s.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//pkg:defs.bzl").contains(&"//pkg:a".to_owned()));
    assert!(seeds("@@y+//:BUILD").contains(&"//pkg:c".to_owned()));
    assert!(!seeds("//other:s.py").contains(&"//pkg:c".to_owned()));
    let timing = query.graph_timing().expect("a run query is timed");
    assert_eq!((timing.fetched, timing.rounds, timing.unfetched), (2, 1, 2));
    let warm = FakeQuery::new(Vec::new());
    let cached = PersistentGraphQuery::new(&warm)
        .run_query(&graph_argv(), root)
        .unwrap();
    assert_eq!(cached.code, Some(0i32), "no workspace package failed");
    assert_eq!(warm.calls(), []);
}

fn on_disk(argv: &[String]) -> bool {
    ON_DISK
        .iter()
        .all(|flag| argv.contains(&(*flag).to_owned()))
}

#[test]
fn the_full_graph_query_reads_only_repos_already_on_disk() {
    let scratch = workspace();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    let got = PersistentGraphQuery::new(&fake)
        .run_query(&graph_argv(), scratch.path())
        .unwrap();
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
    assert_eq!(fake.expressions(), [full("//...")]);
    assert!(on_disk(&fake.calls()[0].0), "{:?}", fake.calls()[0].0);
}

#[test]
fn the_on_disk_graph_query_never_downloads() {
    let scratch = workspace();
    let argv = graph_argv();
    let fake = FakeQuery::new(vec![FakeQuery::ok(&base_graph())]);
    drop(
        PersistentGraphQuery::new(&fake)
            .run_query(&argv, scratch.path())
            .unwrap(),
    );
    let query = &fake.calls()[0].0;
    assert!(on_disk(query), "{query:?}");
    assert!(
        query.contains(&"--repository_disable_download".to_owned()),
        "{query:?}"
    );
}

#[test]
fn an_output_base_without_the_module_repos_loads_the_build_files_first() {
    let scratch = workspace();
    let fake = FakeQuery::new(vec![
        FakeQuery::failed(
            "ERROR: Error computing the main repository mapping: to fix, run\n\
             \tbazel fetch //...\n\
             External repository @@rules_py+ not found and fetching repositories is disabled.\n",
        ),
        FakeQuery::ok(""),
        FakeQuery::ok(&base_graph()),
    ]);
    let got = PersistentGraphQuery::new(&fake)
        .run_query(&graph_argv(), scratch.path())
        .unwrap();
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
    assert_eq!(
        fake.expressions(),
        [full("//..."), "buildfiles(//...)".to_owned(), full("//...")]
    );
    let calls = fake.calls();
    assert!(
        !calls[1].0.contains(&"--nofetch".to_owned()),
        "{:?}",
        calls[1].0
    );
    assert!(on_disk(&calls[2].0), "{:?}", calls[2].0);
}

#[test]
fn a_repo_read_from_out_of_date_contents_is_fetched_and_queried_again() {
    let scratch = workspace();
    let stale = QueryResult {
        code: Some(0i32),
        stdout: base_graph().into_bytes(),
        stderr:
            b"WARNING: External repository '@@ext+' is not up-to-date and fetching is disabled. \
                  To update, run the build without the '--nofetch' command line option.\n"
                .to_vec(),
    };
    let fresh = lines(&[
        ("//pkg:a", &["@ext//:lib"]),
        ("@ext//:lib", &["@ext//:new.txt"]),
    ]);
    let fake = FakeQuery::new(vec![stale, FakeQuery::ok(""), FakeQuery::ok(&fresh)]);
    let got = PersistentGraphQuery::new(&fake)
        .run_query(&graph_argv(), scratch.path())
        .unwrap();
    assert_eq!(got.stdout, compact(&fresh).unwrap());
    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    let fetch = &calls[1].0;
    assert!(fetch.contains(&"fetch".to_owned()), "{fetch:?}");
    assert!(fetch.contains(&"--repo=@@ext+".to_owned()), "{fetch:?}");
    assert!(!fetch.contains(&"--nofetch".to_owned()), "{fetch:?}");
    assert_eq!(fake.expressions()[2], full("//..."));
    assert!(on_disk(&calls[2].0), "{:?}", calls[2].0);
}

fn output_base(live: &[&str], gone: &[&str]) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-resolve-graph-output-base-");
    let base = scratch.path();
    write(base, "external/plain+/MODULE.bazel", "").unwrap();
    write(base, "external/@plain+.marker", "abc\n").unwrap();
    install(base, "a");
    for repo in live.iter().chain(gone) {
        write(base, &format!("cache/{repo}/MODULE.bazel"), "").unwrap();
        dx_os_sys_core::fs::link_dir(
            &base.join("cache").join(repo),
            &base.join("external").join(repo),
        )
        .unwrap();
    }
    for repo in gone {
        fs::remove_dir_all(base.join("cache").join(repo)).unwrap();
    }
    scratch
}

fn uninstall(base: &Path) {
    let link = base.join("install");
    drop(fs::remove_file(&link).or_else(|_| fs::remove_dir(&link)));
}

fn install(base: &Path, id: &str) {
    uninstall(base);
    fs::create_dir_all(base.join("installs").join(id)).unwrap();
    dx_os_sys_core::fs::link_dir(&base.join("installs").join(id), &base.join("install")).unwrap();
}

fn reaching_graph() -> String {
    let mut text = lines(&[
        ("//pkg:a", &["@@gone+//:lib", "//pkg:a.py"]),
        ("//other:b", &["@@far+//:lib", "//other:b.py"]),
        ("@@gone+//:lib", &[]),
        ("@@far+//:lib", &[]),
    ]);
    for line in [
        build_file("//pkg:BUILD.bazel", &["//pkg:defs.bzl"]),
        build_file("//other:BUILD.bazel", &["@@far+//:x.bzl"]),
    ] {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn reaching_seed(root: &Path) -> Vec<u8> {
    let fake = FakeQuery::new(vec![FakeQuery::ok(&reaching_graph())]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    query
        .served_graph()
        .expect("a full query serves its graph")
        .body
        .to_vec()
}

fn refreshed_pkg() -> QueryResult {
    FakeQuery::ok(&lines(&[
        ("//pkg:a", &["@@gone+//:lib", "//pkg:a.py"]),
        ("@@gone+//:lib", &[]),
    ]))
}

fn refresh_over(
    root: &Path,
    edit: &str,
    seed: Vec<u8>,
    base: &Path,
    outputs: Vec<QueryResult>,
) -> FakeQuery {
    write(root, "pkg/BUILD.bazel", edit).unwrap();
    let fake = FakeQuery::new(outputs).with_info(FakeQuery::ok(&format!("{}\n", base.display())));
    drop(seeded(root, seed, &fake));
    let calls = fake.calls();
    let last = &calls.last().expect("the refresh queries").0;
    assert!(on_disk(last), "{last:?}");
    assert_eq!(
        fake.expressions().last(),
        Some(&full("siblings(\"//pkg:BUILD.bazel\")"))
    );
    fake
}

fn fetched(fake: &FakeQuery) -> Vec<String> {
    fake.calls()
        .iter()
        .filter(|(argv, _)| argv.contains(&"fetch".to_owned()))
        .flat_map(|(argv, _)| argv.iter().filter_map(|arg| arg.strip_prefix("--repo=")))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_repo_the_query_reads_whose_cache_entry_is_gone_is_fetched_before_the_on_disk_query() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = reaching_seed(root);
    let base = output_base(&["kept+"], &["gone+"]);
    let fake = refresh_over(
        root,
        "# 1\n",
        seed,
        base.path(),
        vec![FakeQuery::ok(""), refreshed_pkg()],
    );
    assert_eq!(fetched(&fake), ["@@gone+"]);
    let calls = fake.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(
        !calls[0].0.contains(&"--nofetch".to_owned()),
        "{:?}",
        calls[0].0
    );
    let info: Vec<String> = fake.info_calls()[0].iter().rev().take(2).cloned().collect();
    assert_eq!(info, ["output_base", "info"]);
}

#[test]
fn a_dangling_repo_that_left_the_graph_is_not_fetched() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = reaching_seed(root);
    let base = output_base(&["gone+"], &["crate__old-1.0+"]);
    let fake = refresh_over(root, "# 2\n", seed, base.path(), vec![refreshed_pkg()]);
    assert_eq!(fetched(&fake), Vec::<String>::new());
}

#[test]
fn a_dangling_repo_the_query_does_not_reach_is_not_fetched() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = reaching_seed(root);
    let base = output_base(&["gone+"], &["far+"]);
    let fake = refresh_over(root, "# 3\n", seed, base.path(), vec![refreshed_pkg()]);
    assert_eq!(fetched(&fake), Vec::<String>::new());
}

#[test]
fn an_undefined_repo_is_fetched_again_only_once_its_link_changes() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = reaching_seed(root);
    let base = output_base(&[], &["gone+"]);
    let first = refresh_over(
        root,
        "# 4\n",
        seed.clone(),
        base.path(),
        vec![undefined("gone+"), refreshed_pkg()],
    );
    assert_eq!(fetched(&first), ["@@gone+"]);
    let again = refresh_over(
        root,
        "# 5\n",
        seed.clone(),
        base.path(),
        vec![refreshed_pkg()],
    );
    assert_eq!(fetched(&again), Vec::<String>::new());
    let link = base.path().join("external/gone+");
    fs::remove_file(&link).unwrap();
    write(base.path(), "cache/elsewhere/MODULE.bazel", "").unwrap();
    dx_os_sys_core::fs::link_dir(&base.path().join("cache/elsewhere"), &link).unwrap();
    fs::remove_dir_all(base.path().join("cache/elsewhere")).unwrap();
    let relinked = refresh_over(
        root,
        "# 6\n",
        seed,
        base.path(),
        vec![FakeQuery::ok(""), refreshed_pkg()],
    );
    assert_eq!(fetched(&relinked), ["@@gone+"]);
}

fn undefined(repo: &str) -> QueryResult {
    FakeQuery::failed(&format!(
        "ERROR: Fetching some repos failed with errors: Repository '@@{repo}' is not defined\n"
    ))
}

fn missing(repo: &str) -> QueryResult {
    partial(
        "",
        &format!(
            "ERROR: Skipping '//...': no such package '@@{repo}//shell': to fix, run\n\
             \tbazel fetch //...\n\
             External repository @@{repo} not found and fetching repositories is disabled.\n"
        ),
    )
}

fn queried_over(root: &Path, base: &Path, outputs: Vec<QueryResult>) -> (FakeQuery, QueryResult) {
    queried_with(root, base, &[], outputs)
}

fn queried_with(
    root: &Path,
    base: &Path,
    options: &[String],
    outputs: Vec<QueryResult>,
) -> (FakeQuery, QueryResult) {
    let fake = FakeQuery::new(outputs).with_info(FakeQuery::ok(&format!("{}\n", base.display())));
    let got = PersistentGraphQuery::new(&fake)
        .with_build_options(options.to_vec())
        .run_query(&graph_argv(), root)
        .unwrap();
    (fake, got)
}

fn forget_graphs(root: &Path) {
    let dir = state::local_dir(root).join(RULE_GRAPH);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name() != "failed_fetches" && entry.path().is_file() {
            fs::remove_file(entry.path()).unwrap();
        }
    }
}

#[test]
fn a_dangling_repo_the_on_disk_query_reports_missing_is_fetched_and_queried_again() {
    let scratch = workspace();
    let base = output_base(&[], &["new+"]);
    let (fake, got) = queried_over(
        scratch.path(),
        base.path(),
        vec![
            missing("new+"),
            FakeQuery::ok(""),
            FakeQuery::ok(&base_graph()),
        ],
    );
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
    assert_eq!(fetched(&fake), ["@@new+"]);
    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(on_disk(&calls[2].0), "{:?}", calls[2].0);
}

#[test]
fn each_dangling_repo_a_rerun_reveals_is_fetched_in_turn() {
    let scratch = workspace();
    let base = output_base(&[], &["a+", "b+"]);
    let (fake, got) = queried_over(
        scratch.path(),
        base.path(),
        vec![
            missing("a+"),
            FakeQuery::ok(""),
            missing("b+"),
            FakeQuery::ok(""),
            FakeQuery::ok(&base_graph()),
        ],
    );
    assert_eq!(got.stdout, compact(&base_graph()).unwrap());
    assert_eq!(fetched(&fake), ["@@a+", "@@b+"]);
}

#[test]
fn a_dangling_repo_a_build_edit_adds_is_fetched_after_the_refresh_reports_it() {
    let scratch = workspace();
    let root = scratch.path();
    let seed = reaching_seed(root);
    let base = output_base(&["gone+"], &["new+"]);
    let fake = refresh_over(
        root,
        "# 7\n",
        seed,
        base.path(),
        vec![missing("new+"), FakeQuery::ok(""), refreshed_pkg()],
    );
    assert_eq!(fetched(&fake), ["@@new+"]);
    assert_eq!(fake.calls().len(), 3);
}

#[test]
fn a_missing_repo_without_a_dangling_link_is_not_fetched() {
    let scratch = workspace();
    let base = output_base(&["new+"], &[]);
    let (fake, _) = queried_over(scratch.path(), base.path(), still_missing(vec![]));
    assert_eq!(fetched(&fake), Vec::<String>::new());
    assert_eq!(on_disk_queries(&fake), 1);
}

#[test]
fn a_repo_still_missing_after_its_fetch_is_not_fetched_twice() {
    let scratch = workspace();
    let base = output_base(&[], &["new+"]);
    let (fake, _) = queried_over(
        scratch.path(),
        base.path(),
        after_missing(FakeQuery::ok("")),
    );
    assert_eq!(fetched(&fake), ["@@new+"]);
    assert_eq!(on_disk_queries(&fake), 2);
}

fn still_missing(before: Vec<QueryResult>) -> Vec<QueryResult> {
    let mut outputs = before;
    outputs.extend([
        missing("new+"),
        FakeQuery::failed("ERROR: no module graph\n"),
    ]);
    outputs
}

fn after_missing(fetch: QueryResult) -> Vec<QueryResult> {
    missing_after("new+", fetch)
}

fn missing_after(repo: &str, fetch: QueryResult) -> Vec<QueryResult> {
    vec![
        missing(repo),
        fetch,
        missing(repo),
        FakeQuery::failed("ERROR: no module graph\n"),
    ]
}

fn on_disk_queries(fake: &FakeQuery) -> usize {
    fake.calls()
        .iter()
        .filter(|(argv, _)| on_disk(argv))
        .count()
}

#[test]
fn an_undefined_repo_is_not_fetched_again_until_the_module_resolution_changes() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    let (first, _) = queried_over(root, base.path(), after_missing(undefined("new+")));
    assert_eq!(fetched(&first), ["@@new+"]);
    forget_graphs(root);
    let (again, _) = queried_over(root, base.path(), still_missing(vec![]));
    assert_eq!(fetched(&again), Vec::<String>::new());
    assert_eq!(on_disk_queries(&again), 1);
    forget_graphs(root);
    write(root, "MODULE.bazel.lock", "{}\n").unwrap();
    let (resolved, _) = queried_over(root, base.path(), after_missing(FakeQuery::ok("")));
    assert_eq!(fetched(&resolved), ["@@new+"]);
}

#[test]
fn without_a_lockfile_a_module_file_edit_fetches_an_undefined_repo_again() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\")\ninclude(\"//deps:more.MODULE.bazel\")\n",
    )
    .unwrap();
    write(root, "deps/more.MODULE.bazel", "").unwrap();
    let (first, _) = queried_over(root, base.path(), after_missing(undefined("new+")));
    assert_eq!(fetched(&first), ["@@new+"]);
    forget_graphs(root);
    let (again, _) = queried_over(root, base.path(), still_missing(vec![]));
    assert_eq!(fetched(&again), Vec::<String>::new());
    forget_graphs(root);
    write(
        root,
        "deps/more.MODULE.bazel",
        "bazel_dep(name = \"new\")\n",
    )
    .unwrap();
    let (included, _) = queried_over(root, base.path(), after_missing(undefined("new+")));
    assert_eq!(fetched(&included), ["@@new+"]);
    forget_graphs(root);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\", version = \"1\")\ninclude(\"//deps:more.MODULE.bazel\")\n",
    )
    .unwrap();
    let (resolved, _) = queried_over(root, base.path(), after_missing(FakeQuery::ok("")));
    assert_eq!(fetched(&resolved), ["@@new+"]);
    assert!(!root.join("MODULE.bazel.lock").exists());
}

fn refetched_after_edit(root: &Path, base: &Path, options: &[String], rel: &str, text: &str) {
    let (again, _) = queried_with(root, base, options, still_missing(vec![]));
    assert_eq!(
        fetched(&again),
        Vec::<String>::new(),
        "memoized before {rel}"
    );
    forget_graphs(root);
    write(root, rel, text).unwrap();
    let (edited, _) = queried_with(root, base, options, after_missing(undefined("new+")));
    assert_eq!(fetched(&edited), ["@@new+"], "{rel}");
    forget_graphs(root);
}

fn memoize_undefined(root: &Path, base: &Path, options: &[String]) {
    let (first, _) = queried_with(root, base, options, after_missing(undefined("new+")));
    assert_eq!(fetched(&first), ["@@new+"], "{options:?}");
    forget_graphs(root);
}

#[test]
fn an_edit_in_an_include_of_an_include_fetches_an_undefined_repo_again() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\")\ninclude(\"//deps:more.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "deps/more.MODULE.bazel",
        "include(\"//deps:deeper.MODULE.bazel\")\n",
    )
    .unwrap();
    write(root, "deps/deeper.MODULE.bazel", "").unwrap();
    memoize_undefined(root, base.path(), &[]);
    refetched_after_edit(
        root,
        base.path(),
        &[],
        "deps/deeper.MODULE.bazel",
        "bazel_dep(name = \"new\")\n",
    );
}

#[test]
fn an_edit_in_a_local_module_or_repository_fetches_an_undefined_repo_again() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\")\n\
         local_path_override(module_name = \"near\", path = \"near\")\n\
         local = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:local.bzl\", \"local_repository\")\n\
         local(name = \"vendored\", path = \"vendored\")\n\
         named = use_repo_rule(repo_rule_bzl_file = \"@bazel_tools//tools/build_defs/repo:local.bzl\", repo_rule_name = \"local_repository\")\n\
         named(name = \"kept\", path = \"kept\")\n\
         local_path_override(module_name = \"linked\", path = \"linked\")\n",
    )
    .unwrap();
    write(
        root,
        "near/MODULE.bazel",
        "module(name = \"near\")\ninclude(\"//:deps.MODULE.bazel\")\n",
    )
    .unwrap();
    write(root, "near/deps.MODULE.bazel", "").unwrap();
    write(
        root,
        ".bazelrc",
        "common --override_module=over=%workspace%/over_link\n",
    )
    .unwrap();
    for (link, real) in [("linked", "linked_real"), ("over_link", "over_real")] {
        write(root, &format!("{real}/MODULE.bazel"), "").unwrap();
        dx_os_sys_core::fs::link_dir(&root.join(real), &root.join(link)).unwrap();
    }
    memoize_undefined(root, base.path(), &[]);
    for (rel, text) in [
        ("near/deps.MODULE.bazel", "bazel_dep(name = \"new\")\n"),
        ("near/MODULE.bazel", "module(name = \"near\")\n"),
        ("vendored/MODULE.bazel", "module(name = \"vendored\")\n"),
        ("kept/MODULE.bazel", "module(name = \"kept\")\n"),
        ("linked_real/MODULE.bazel", "module(name = \"linked\")\n"),
        ("over_real/MODULE.bazel", "module(name = \"over\")\n"),
    ] {
        refetched_after_edit(root, base.path(), &[], rel, text);
    }
}

#[test]
fn a_module_resolution_option_fetches_an_undefined_repo_again() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    write(root, "new/MODULE.bazel", "module(name = \"new\")\n").unwrap();
    memoize_undefined(root, base.path(), &[]);
    let overridden = format!("new={}", root.join("new").display());
    let split = strings(&["--override_module", &overridden]);
    for options in [
        vec![format!("--override_module={overridden}")],
        split.clone(),
        strings(&["--override_repository=new+=/elsewhere"]),
        strings(&["--registry=https://registry.example"]),
        strings(&["--ignore_dev_dependency"]),
        strings(&["--lockfile_mode=off"]),
    ] {
        memoize_undefined(root, base.path(), &options);
    }
    memoize_undefined(root, base.path(), &split);
    refetched_after_edit(
        root,
        base.path(),
        &split,
        "new/MODULE.bazel",
        "module(name = \"new\")\nbazel_dep(name = \"more\")\n",
    );
}

#[test]
fn an_edit_to_an_override_patch_or_the_bazel_setup_fetches_an_undefined_repo_again() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    write(
        root,
        "MODULE.bazel",
        "module(name = \"w\")\n\
         single_version_override(module_name = \"dep\", patches = [\"//patches:dep.patch\"])\n\
         archive_override(module_name = \"far\", urls = [\"https://example.com/far.tar.gz\"], integrity = \"sha256-x\", patches = [\"//patches:far.patch\"])\n\
         include(\"//deps:more.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        root,
        "deps/more.MODULE.bazel",
        "git_override(module_name = \"near\", remote = \"https://example.com/near.git\", commit = \"a\", patches = [\"//:near.patch\"])\n",
    )
    .unwrap();
    for patch in ["patches/dep.patch", "patches/far.patch", "near.patch"] {
        write(root, patch, "").unwrap();
    }
    write(
        root,
        ".bazelrc",
        "common:pinned --override_module=new=%workspace%/new\nfetch --downloader_config=tools/dl.cfg\n",
    )
    .unwrap();
    write(root, "new/MODULE.bazel", "module(name = \"new\")\n").unwrap();
    write(root, "tools/dl.cfg", "").unwrap();
    memoize_undefined(root, base.path(), &[]);
    for (rel, text) in [
        ("patches/dep.patch", "--- a/MODULE.bazel\n"),
        ("patches/far.patch", "--- a/MODULE.bazel\n"),
        ("near.patch", "--- a/MODULE.bazel\n"),
        (
            "new/MODULE.bazel",
            "module(name = \"new\")\nbazel_dep(name = \"more\")\n",
        ),
        (
            "tools/dl.cfg",
            "rewrite example.com/(.*) mirror.example/$1\n",
        ),
        (".bazelrc", "common --registry=https://registry.example\n"),
    ] {
        refetched_after_edit(root, base.path(), &[], rel, text);
    }
}

#[test]
fn another_bazel_install_fetches_an_undefined_repo_again_and_none_keeps_no_memo() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    memoize_undefined(root, base.path(), &[]);
    let (again, _) = queried_over(root, base.path(), still_missing(vec![]));
    assert_eq!(fetched(&again), Vec::<String>::new());
    forget_graphs(root);
    install(base.path(), "b");
    let (moved, _) = queried_over(root, base.path(), after_missing(undefined("new+")));
    assert_eq!(fetched(&moved), ["@@new+"]);
    forget_graphs(root);
    uninstall(base.path());
    for run in ["first", "second"] {
        let (gone, _) = queried_over(root, base.path(), after_missing(undefined("new+")));
        assert_eq!(fetched(&gone), ["@@new+"], "{run}");
        forget_graphs(root);
    }
}

#[test]
fn an_undefined_extension_repo_is_fetched_again_on_the_next_run() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["+ext+new", "new+ext+tool"]);
    for repo in ["+ext+new", "new+ext+tool"] {
        for run in ["first", "second"] {
            let (result, _) = queried_over(root, base.path(), missing_after(repo, undefined(repo)));
            assert_eq!(fetched(&result), [format!("@@{repo}")], "{repo} {run}");
            forget_graphs(root);
        }
    }
}

#[test]
fn an_unpinned_or_unreadable_module_input_memoizes_no_failed_fetch() {
    for (module, options, wrapper) in [
        ("include(\"//deps:gone.MODULE.bazel\")\n", vec![]),
        (
            "single_version_override(module_name = \"dep\", patches = [\"//patches:gone.patch\"])\n",
            vec![],
        ),
        (
            "single_version_override(module_name = \"dep\", patches = PATCHES)\n",
            vec![],
        ),
        (
            "archive_override(module_name = \"dep\", urls = [\"https://example.com/dep.tar.gz\"], integrity = \"sha256-x\", patches = [\"@other//:dep.patch\"])\n",
            vec![],
        ),
        (
            "local_path_override(module_name = \"near\", path = NEAR)\n",
            vec![],
        ),
        (
            "single_version_override(module_name = \"dep\", registry = \"file:///registry\")\n",
            vec![],
        ),
        (
            "multiple_version_override(module_name = \"dep\", versions = [\"1.0\"], registry = \"file:///registry\")\n",
            vec![],
        ),
        (
            "archive_override(module_name = \"dep\", urls = [\"file:///dep.tar.gz\"], integrity = \"sha256-x\")\n",
            vec![],
        ),
        (
            "archive_override(module_name = \"dep\", urls = [\"https://example.com/dep.tar.gz\"])\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"https://example.com/dep.git\", branch = \"main\")\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"/repos/dep\", commit = \"a\")\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"file:///repos/dep\", commit = \"a\")\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"C:\\\\repos\\\\dep\", commit = \"a\")\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"C:/repos/dep\", commit = \"a\")\n",
            vec![],
        ),
        (
            "single_version_override(**{\"module_name\": \"dep\", \"patches\": [\"//:dep.patch\"]})\n",
            vec![],
        ),
        (
            "single_version_override(module_name = \"dep\", registry = REGISTRY)\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = \"https://example.com/dep.git\", commit = COMMIT)\n",
            vec![],
        ),
        (
            "git_override(module_name = \"dep\", remote = REMOTE, commit = \"a\")\n",
            vec![],
        ),
        (
            "o = local_path_override\no(module_name = \"near\", path = \"near\")\n",
            vec![],
        ),
        (
            "[local_path_override(module_name = n, path = n) for n in [\"near\"]]\n",
            vec![],
        ),
        ("i = include\ni(\"//deps:more.MODULE.bazel\")\n", vec![]),
        (
            "u = use_repo_rule\nlocal = u(\"@bazel_tools//tools/build_defs/repo:local.bzl\", \"local_repository\")\nlocal(name = \"near\", path = \"near\")\n",
            vec![],
        ),
        (
            "local = use_repo_rule(\"@bazel_tools//tools/build_defs/repo:local.bzl\", \"local_repository\")\n[local(name = n, path = n) for n in [\"near\"]]\n",
            vec![],
        ),
        ("include(\"//deps:alias.MODULE.bazel\")\n", vec![]),
        ("", strings(&["--downloader_config=missing.cfg"])),
        (
            "",
            strings(&["--experimental_downloader_config=missing.cfg"]),
        ),
        ("", strings(&["--override_module=new"])),
        ("", strings(&["--flagfile=flags.txt"])),
        ("", strings(&["--registry=file:///local/registry"])),
    ]
    .map(|(module, options)| (module, options, None))
    .into_iter()
    .chain(["tools/bazel", "tools/bazel.bat", "tools/bazel.ps1"].map(|wrapper| ("", vec![], Some(wrapper))))
    {
        let scratch = workspace();
        let root = scratch.path();
        let base = output_base(&[], &["new+"]);
        write(
            root,
            "MODULE.bazel",
            &format!("module(name = \"w\")\n{module}"),
        )
        .unwrap();
        for (rel, text) in [
            ("dep.patch", ""),
            ("near/MODULE.bazel", "module(name = \"near\")\n"),
            ("deps/more.MODULE.bazel", ""),
            (
                "deps/alias.MODULE.bazel",
                "o = local_path_override\no(module_name = \"near\", path = \"near\")\n",
            ),
        ]
        .into_iter()
        .chain(wrapper.map(|rel| (rel, "")))
        {
            write(root, rel, text).unwrap();
        }
        for run in ["first", "second"] {
            let (result, _) = queried_with(
                root,
                base.path(),
                &options,
                after_missing(undefined("new+")),
            );
            assert_eq!(
                fetched(&result),
                ["@@new+"],
                "{module} {options:?} {wrapper:?} {run}"
            );
            forget_graphs(root);
        }
    }
}

#[test]
fn a_fetch_that_failed_for_another_reason_is_tried_again_on_the_next_run() {
    let scratch = workspace();
    let root = scratch.path();
    let base = output_base(&[], &["new+"]);
    let offline = FakeQuery::failed(
        "ERROR: An error occurred during the fetch of repository 'new+':\n   \
         Error downloading [https://example.com/new.tar.gz]: connect timed out\n",
    );
    let (first, _) = queried_over(root, base.path(), after_missing(offline));
    assert_eq!(fetched(&first), ["@@new+"]);
    forget_graphs(root);
    let (again, _) = queried_over(root, base.path(), after_missing(FakeQuery::ok("")));
    assert_eq!(fetched(&again), ["@@new+"]);
}

#[test]
fn a_package_whose_loads_are_not_on_disk_is_fetched_for_the_host() {
    let scratch = workspace();
    let root = scratch.path();
    let stderr = format!(
        "ERROR: {}/other/BUILD.bazel:1:1: error loading package 'other': \
         no such package '@@new+//': to fix, run\n\
         \tbazel fetch //...\n\
         External repository @@new+ not found and fetching repositories is disabled.\n",
        root.display()
    );
    let fake = FakeQuery::new(vec![
        partial(&lines(&[("//pkg:a", &["//pkg:a.py"])]), &stderr),
        FakeQuery::ok(&format!(
            "{}\n",
            serde_json::json!({"canonicalName": "new+"})
        )),
        FakeQuery::ok(r#"{"new": "new+"}"#),
        FakeQuery::ok(""),
        FakeQuery::ok(&lines(&[("//other:b", &["//other:b.py", "@new//:lib"])])),
    ]);
    let query = PersistentGraphQuery::new(&fake);
    let graph = RuleGraph::load(root, &query, &[]).expect("graph loads");
    let calls = fake.calls();
    assert!(
        calls[3].0.contains(&"fetch".to_owned()),
        "a package that failed to load is fetched with no user record: {calls:?}"
    );
    assert_eq!(fake.expressions()[4], full("set(\"//other:all\")"));
    assert!(on_disk(&calls[4].0), "{:?}", calls[4].0);
    assert_eq!(graph.unloaded_packages(), Vec::<String>::new());
    assert!(
        graph
            .affected(&["//other:b.py".to_owned()])
            .contains(&"//other:b".to_owned())
    );
}

#[test]
fn the_main_mapping_call_also_maps_the_module_repos_the_completion_misses() {
    let definition = serde_json::json!({
        "canonicalName": "+ext+x",
        "attribute": [{"name": "deps", "type": "LABEL_LIST", "stringListValue": ["@@y+//:dep"]}],
    });
    let module = serde_json::json!({"canonicalName": "m+"});
    let main = r#"{"x": "+ext+x", "y": "y+", "m": "m+"}"#;
    let mapped = r#"{"": "", "dep": "y+", "m": "m+"}"#;
    let listed = lines(&[
        ("//pkg:a", &["@x//:lib", "//pkg:a.py"]),
        ("//pkg:c", &["@m//:lib"]),
    ]);
    let load = |batched: bool| {
        let scratch = workspace();
        let root = scratch.path();
        let stderr = format!(
            "ERROR: {0}/pkg/BUILD.bazel:1:1: no such package '@@+ext+x//': download is disabled\n\
             ERROR: {0}/pkg/BUILD.bazel:2:1: no such package '@@m+//': download is disabled\n",
            root.display()
        );
        let mut outputs = vec![partial(&listed, &stderr)];
        if batched {
            outputs.extend([
                FakeQuery::ok(&format!("{definition}\n{module}\n")),
                FakeQuery::ok(&format!("{main}\n{mapped}\n")),
            ]);
        } else {
            outputs.extend([
                FakeQuery::ok(&format!("{definition}\n")),
                FakeQuery::ok(main),
            ]);
        }
        outputs.extend([
            FakeQuery::failed("ERROR: still unavailable on this host\n"),
            partial(&listed, &stderr),
            FakeQuery::ok(&lines(&[("@y//:dep", &["//other:b.py"])])),
        ]);
        if !batched {
            outputs.push(FakeQuery::ok(&format!("{mapped}\n")));
        }
        let fake = FakeQuery::new(outputs);
        let query = PersistentGraphQuery::new(&fake);
        let graph = RuleGraph::load(root, &query, &[]).expect("graph loads");
        assert!(
            graph
                .affected(&["@@y+//:BUILD".to_owned()])
                .contains(&"//pkg:c".to_owned())
        );
        let records = query
            .served_graph()
            .and_then(|served| Seed::unpack(&served.body).map(|seed| seed.records.to_vec()));
        let mapping: Vec<Vec<String>> = fake
            .calls()
            .into_iter()
            .map(|(argv, _)| argv)
            .filter(|argv| argv.contains(&"dump_repo_mapping".to_owned()))
            .collect();
        (records, mapping)
    };
    let (alone, alone_mapping) = load(false);
    let (batched, batched_mapping) = load(true);
    assert!(alone.is_some());
    assert_eq!(batched, alone);
    assert_eq!(alone_mapping.len(), 2, "{alone_mapping:#?}");
    assert_eq!(batched_mapping.len(), 1, "{batched_mapping:#?}");
    assert!(batched_mapping[0].ends_with(&strings(&["dump_repo_mapping", "", "m+"])));
}

#[test]
fn after_the_host_fetch_only_what_the_first_query_missed_is_queried_again() {
    let scratch = workspace();
    let root = scratch.path();
    let broken_in = |dir: &Path| {
        format!(
            "ERROR: {}/other/BUILD.bazel:1:1: name 'nope' is not defined\n",
            dir.display()
        )
    };
    let broken = broken_in(root);
    let stderr = format!(
        "ERROR: {}/pkg/BUILD.bazel:1:1: no such package '@@+ext+x//': download is disabled\n{broken}",
        root.display()
    );
    let first = [
        ("//pkg:a", &["@x//:lib", "@@y+//:tool", "//pkg:a.py"][..]),
        ("@@y+//:tool", &[][..]),
    ];
    let reached = [
        ("@x//:lib", &["@@y+//:tool", "//pkg:x.txt"][..]),
        ("@@y+//:tool", &[][..]),
    ];
    let fake = FakeQuery::new(vec![
        partial(&lines(&first), &stderr),
        FakeQuery::ok(&format!(
            "{}\n",
            serde_json::json!({"canonicalName": "+ext+x"})
        )),
        FakeQuery::ok(r#"{"x": "+ext+x", "y": "y+"}"#),
        FakeQuery::ok(""),
        partial(&lines(&reached), &broken),
    ]);
    let query = PersistentGraphQuery::new(&fake);
    let graph = RuleGraph::load(root, &query, &[]).expect("graph loads");
    let expressions = fake.expressions();
    assert!(
        !expressions[1..].contains(&expressions[0]),
        "{expressions:?}"
    );
    assert_eq!(
        expressions.last(),
        Some(&full("set(\"//other:all\" \"@x//:lib\")"))
    );
    assert_eq!(graph.unloaded_packages(), ["//other"]);
    assert!(
        graph
            .affected(&["//pkg:x.txt".to_owned()])
            .contains(&"//pkg:a".to_owned())
    );
    let timing = query.graph_timing().expect("a run query is timed");
    assert_eq!((timing.fetched, timing.rounds, timing.unfetched), (1, 0, 0));
    let spliced = query
        .served_graph()
        .expect("the spliced graph is served")
        .body;
    let elsewhere = workspace();
    let once = FakeQuery::new(vec![partial(
        &lines(&[first[0], first[1], reached[0]]),
        &broken_in(elsewhere.path()),
    )]);
    let single = PersistentGraphQuery::new(&once);
    drop(single.run_query(&graph_argv(), elsewhere.path()).unwrap());
    assert!(!once.calls().is_empty(), "the comparison graph is queried");
    assert_eq!(
        Seed::unpack(&spliced).map(|seed| seed.records.to_vec()),
        single
            .served_graph()
            .and_then(|served| Seed::unpack(&served.body).map(|seed| seed.records.to_vec())),
        "the splice holds each record once, as one query after the fetch would"
    );
}

#[test]
fn the_unfetched_completion_reuses_the_module_reads_of_the_baseline() {
    let run_options = ["--lockfile_mode=error", "--config=ci"].map(str::to_owned);
    let mapping = FakeQuery::ok(r#"{"x": "+ext+x", "y": "y+"}"#);
    let definition = serde_json::json!({
        "canonicalName": "+ext+x",
        "attribute": [{"name": "dep", "type": "LABEL", "stringValue": "@@y+//:dep"}],
    });
    let repos = FakeQuery::ok(&format!("{definition}\n"));
    let used = lines(&[("//pkg:a", &["@x//:lib", "//pkg:a.py"])]);
    let reached = lines(&[("@y//:dep", &["//other:b.py"])]);
    let load = |baseline: bool| {
        let scratch = workspace();
        let root = scratch.path();
        let stderr = format!(
            "ERROR: {}/pkg/BUILD.bazel:1:1: no such package '@@+ext+x//': download is disabled\n",
            root.display()
        );
        let mut outputs = vec![partial(&used, &stderr), repos.clone(), mapping.clone()];
        if baseline {
            outputs.rotate_left(1);
        }
        outputs.extend([
            FakeQuery::failed("ERROR: still unavailable on this host\n"),
            partial(&used, &stderr),
            FakeQuery::ok(&reached),
        ]);
        let fake = FakeQuery::new(outputs);
        let (records, timing) = crate::resolve::with_analysis_query(
            &fake,
            &run_options,
            crate::args::BuildMode::Dev,
            |runner| {
                if baseline {
                    let inputs = crate::resolve::ModuleInputCache::new(root);
                    let scope = crate::resolve::RcScope::default();
                    let env = runner.client_env();
                    let head =
                        crate::resolve::head_state(root, runner, &[], None, &inputs, scope, &env);
                    drop(head.unwrap());
                }
                drop(RuleGraph::load(root, runner, &[]).expect("graph loads"));
                let served = runner.served_graph().expect("the graph is served");
                let records = Seed::unpack(&served.body).map(|seed| seed.records.to_vec());
                (records, runner.graph_timing().expect("timed"))
            },
        );
        let calls: Vec<Vec<String>> = fake.calls().into_iter().map(|(argv, _)| argv).collect();
        (records, timing, calls)
    };
    let (alone, alone_timing, alone_calls) = load(false);
    let (reused, reused_timing, reused_calls) = load(true);
    assert_eq!(reused, alone);
    assert!(alone.is_some());
    assert_eq!(
        (
            reused_timing.fetched,
            reused_timing.rounds,
            reused_timing.unfetched
        ),
        (
            alone_timing.fetched,
            alone_timing.rounds,
            alone_timing.unfetched
        )
    );
    assert_eq!(reused_calls.len(), alone_calls.len(), "{reused_calls:#?}");
    let module_reads = |calls: &[Vec<String>]| {
        calls
            .iter()
            .filter(|argv| argv.contains(&"mod".to_owned()))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(module_reads(&reused_calls), module_reads(&alone_calls));
    assert!(
        reused_calls[..2]
            .iter()
            .all(|argv| argv.contains(&"mod".to_owned())),
        "{reused_calls:#?}"
    );
}

#[test]
fn the_host_fetch_carries_the_run_build_options_and_the_query_options() {
    let scratch = workspace();
    let root = scratch.path();
    let run_options: Vec<String> = [
        "--lockfile_mode=error",
        "--allow_analysis_cache_discard=false",
        "--//config:cross_tests",
        "--config=ci",
        "--nobuild_runfile_links",
    ]
    .map(str::to_owned)
    .to_vec();
    let stderr = format!(
        "ERROR: {}/pkg/BUILD.bazel:1:1: no such package '@@+ext+x//': download is disabled\n",
        root.display()
    );
    let used = lines(&[("//pkg:a", &["@x//:lib", "//pkg:a.py"])]);
    let definition = serde_json::json!({"canonicalName": "+ext+x"});
    let fake = FakeQuery::new(vec![
        partial(&used, &stderr),
        FakeQuery::ok(&format!("{definition}\n")),
        FakeQuery::ok(r#"{"x": "+ext+x"}"#),
        FakeQuery::ok(""),
        FakeQuery::ok(&lines(&[
            ("//pkg:a", &["@x//:lib", "//pkg:a.py"]),
            ("@x//:lib", &[]),
        ])),
    ]);
    drop(crate::resolve::with_analysis_query(
        &fake,
        &run_options,
        crate::args::BuildMode::Dev,
        |runner| RuleGraph::load(root, runner, &[]).expect("graph loads"),
    ));
    let calls: Vec<Vec<String>> = fake.calls().into_iter().map(|(argv, _)| argv).collect();
    let split = |argv: &[String], verb: &str| {
        let at = argv.iter().position(|arg| arg == verb).expect("the verb");
        (argv[..at].to_vec(), argv[at + 1..].to_vec())
    };
    let (query_head, query_options) = split(&calls[0], "query");
    let fetch = calls
        .iter()
        .find(|argv| argv.contains(&"fetch".to_owned()))
        .expect("the unfetched user is fetched");
    let (fetch_head, fetch_options) = split(fetch, "fetch");
    assert_eq!(fetch_head, query_head);
    let mut want = vec!["--config=dx_build_dev".to_owned()];
    want.extend(run_options.iter().cloned());
    want.extend(crate::plan::shared_settings("fetch"));
    assert_eq!(fetch_options[..want.len()], want[..], "{fetch:?}");
    for option in query_options
        .iter()
        .take_while(|option| *option != "--")
        .filter(|option| {
            !rule_graph::QUERY_FLAGS.contains(&option.as_str())
                && !ON_DISK.contains(&option.as_str())
                && !option.starts_with("--query_file=")
        })
    {
        assert!(fetch_options.contains(option), "{option}: {fetch:?}");
    }
    assert!(query_options.contains(&"--repository_disable_download".to_owned()));
    assert!(!fetch.contains(&"--repository_disable_download".to_owned()));
}

#[test]
fn a_package_that_fails_to_load_is_kept_and_queried_again_on_the_next_change() {
    let scratch = workspace();
    let root = scratch.path();
    let fake = FakeQuery::new(vec![partial(
        &lines(&[("//pkg:a", &["//pkg:a.py"])]),
        &format!(
            "ERROR: {}/other/BUILD.bazel:1:1: name 'nope' is not defined\n",
            root.display()
        ),
    )]);
    let query = PersistentGraphQuery::new(&fake);
    drop(query.run_query(&graph_argv(), root).unwrap());
    let seed = query
        .served_graph()
        .expect("a partial graph is kept")
        .body
        .to_vec();
    let warm = FakeQuery::new(Vec::new());
    let graph = RuleGraph::load(root, &PersistentGraphQuery::new(&warm), &[]).expect("cached");
    assert_eq!(warm.calls(), []);
    assert_eq!(graph.unloaded_packages(), ["//other"]);
    write(root, "pkg/BUILD.bazel", "# edit\n").unwrap();
    let edited = FakeQuery::new(vec![FakeQuery::ok(&lines(&[
        ("//pkg:a", &["//pkg:a.py"]),
        ("//other:b", &["//other:b.py"]),
    ]))]);
    let got = seeded(root, seed, &edited);
    assert_eq!(
        edited.expressions(),
        [full(
            "siblings(\"//other:BUILD.bazel\") + siblings(\"//pkg:BUILD.bazel\")"
        )]
    );
    assert_eq!(got.code, Some(0i32));
    assert_eq!(got.stderr, b"");
}

fn stamp_graph() -> String {
    let mut text = lines(&[
        ("//pkg:a", &["@@stamp+//:lib", "//pkg:a.py"]),
        ("//other:b", &["//other:b.py"]),
        ("@@stamp+//:lib", &[]),
    ]);
    for line in [
        build_file("//pkg:BUILD.bazel", &["//pkg:defs.bzl"]),
        build_file("//other:BUILD.bazel", &[]),
        build_file("@@stamp+//:BUILD", &[]),
    ] {
        text.push_str(&line);
        text.push('\n');
    }
    text
}

fn housed(fake: FakeQuery, output_base: &Path) -> FakeQuery {
    fake.with_info(FakeQuery::ok(&format!("{}\n", output_base.display())))
}

#[test]
fn a_fresh_output_base_serves_the_kept_graph_until_a_file_its_repos_read_changes() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let held = dx_test_scratch::tempdir("dx-graph-seed-held-");
    write(
        held.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let run = |fake: &FakeQuery| {
        PersistentGraphQuery::new(fake)
            .run_query(&graph_argv(), root)
            .unwrap()
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        held.path(),
    );
    let kept = run(&first);
    assert_eq!(first.expressions(), [full("//...")]);
    let fresh = dx_test_scratch::tempdir("dx-graph-seed-fresh-");
    let ci = housed(FakeQuery::new(Vec::new()), fresh.path());
    assert_eq!(run(&ci).stdout, kept.stdout);
    write(root, "other/b.py", "y = 2\n").unwrap();
    assert_eq!(run(&ci).stdout, kept.stdout);
    assert!(
        ci.calls().is_empty(),
        "an empty output base serves the kept graph"
    );
    write(root, "VERSION", "2\n").unwrap();
    let edited = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        fresh.path(),
    );
    drop(run(&edited));
    assert_eq!(
        edited.expressions(),
        [full("\"@@stamp+//:lib\"")],
        "the kept graph's own table sees the edit"
    );
}

#[test]
fn a_kept_graph_refreshes_when_a_read_file_keeps_its_size_or_a_read_dir_gains_an_entry() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    write(root, ".bazelignore", "listed\n").unwrap();
    write(root, "listed/a.txt", "").unwrap();
    let settled = SystemTime::now() - core::time::Duration::from_secs(3600);
    let age = |path: &str, at: SystemTime| {
        fs::File::open(root.join(path))
            .and_then(|file| file.set_modified(at))
            .unwrap();
    };
    age("listed", settled);
    age("VERSION", settled);
    let held = dx_test_scratch::tempdir("dx-graph-seed-stamped-");
    write(
        held.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\nFILE:@@//listed DIR\nDIRENTS:@@//listed cdef\n",
    )
    .unwrap();
    let run = |answers: Vec<QueryResult>| {
        let fake = housed(FakeQuery::new(answers), held.path());
        drop(
            PersistentGraphQuery::new(&fake)
                .run_query(&graph_argv(), root)
                .unwrap(),
        );
        fake.expressions()
    };
    assert_eq!(run(vec![FakeQuery::ok(&stamp_graph())]), [full("//...")]);
    assert_eq!(run(Vec::new()), Vec::<String>::new());
    assert_eq!(run(Vec::new()), Vec::<String>::new(), "served twice");
    fs::write(root.join("VERSION"), "2\n").unwrap();
    age("VERSION", settled + core::time::Duration::from_secs(1));
    assert_eq!(
        run(vec![FakeQuery::ok(&stamp_graph())]),
        [full("\"@@stamp+//:lib\"")],
        "same size"
    );
    assert_eq!(run(Vec::new()), Vec::<String>::new());
    write(root, "listed/b.txt", "").unwrap();
    age("listed", settled);
    assert_eq!(
        run(vec![FakeQuery::ok(&stamp_graph())]),
        [full("\"@@stamp+//:lib\"")],
        "a new entry in a listed dir"
    );
}

#[test]
fn a_repo_whose_reads_are_unknown_is_queried_again_on_the_next_run() {
    let scratch = workspace();
    let root = scratch.path();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-opaque-");
    fs::create_dir_all(output_base.path().join("external/stamp+")).unwrap();
    let run = |fake: &FakeQuery| {
        PersistentGraphQuery::new(fake)
            .run_query(&graph_argv(), root)
            .unwrap()
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&first));
    let again = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&again));
    assert_eq!(again.expressions(), [full("\"@@stamp+//:lib\"")]);
    write(root, "VERSION", "1\n").unwrap();
    let copy = output_base.path().join("remote_repo_markers/stamp+");
    write(
        output_base.path(),
        "remote_repo_markers/stamp+",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let during_the_query = SystemTime::now() + core::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(&copy)
        .and_then(|file| file.set_modified(during_the_query))
        .unwrap();
    let marked = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&marked));
    let settled = housed(FakeQuery::new(Vec::new()), output_base.path());
    drop(run(&settled));
    assert!(
        settled.calls().is_empty(),
        "a marker copy makes the repo's reads known"
    );
}

#[test]
fn a_file_edited_while_the_query_runs_leaves_its_repos_unknown() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-racy-");
    write(
        output_base.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let known: WatchTable = serde_json::from_value(serde_json::json!({
        "live": ["stamp+"],
        "recorded": {"stamp+": [["VERSION", "File"]]},
    }))
    .unwrap();
    let fake = housed(FakeQuery::new(Vec::new()), output_base.path());
    let query = PersistentGraphQuery::new(&fake);
    let argv = graph_argv();
    let earlier = SystemTime::now() - core::time::Duration::from_secs(7200);
    assert_eq!(
        query
            .kept_table(&argv, root, None, earlier, &BTreeSet::new())
            .unwrap(),
        Some(
            known
                .clone()
                .touched(&BTreeSet::from(["stamp+".to_owned()]))
        )
    );
    let now = SystemTime::now();
    assert_eq!(
        query
            .kept_table(&argv, root, None, now, &BTreeSet::new())
            .unwrap(),
        Some(known)
    );
}

#[test]
fn a_repo_the_refresh_reads_is_known_again_once_bazel_checked_it_even_if_it_kept_its_marker() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-checked-");
    write(
        output_base.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let run = |fake: &FakeQuery| {
        PersistentGraphQuery::new(fake)
            .run_query(&graph_argv(), root)
            .unwrap()
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&first));
    write(root, "VERSION", "2\n").unwrap();
    let edited = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&edited));
    assert_eq!(edited.expressions(), [full("\"@@stamp+//:lib\"")]);
    let settled = housed(FakeQuery::new(Vec::new()), output_base.path());
    drop(run(&settled));
    assert!(
        settled.calls().is_empty(),
        "the refresh query made bazel check the repo against the edit"
    );
    write(root, "VERSION", "3\n").unwrap();
    let again = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&again));
    assert_eq!(again.expressions(), [full("\"@@stamp+//:lib\"")]);
}

#[test]
fn a_partial_refresh_checks_the_repos_it_loaded_without_an_error() {
    let refreshed = |broken: &str| {
        let scratch = workspace();
        let root = scratch.path();
        write(root, "VERSION", "1\n").unwrap();
        let output_base = dx_test_scratch::tempdir("dx-graph-seed-partial-");
        write(
            output_base.path(),
            "external/@stamp+.marker",
            "abc\nFILE:@@//VERSION 0123\n",
        )
        .unwrap();
        let run = |fake: &FakeQuery| {
            PersistentGraphQuery::new(fake)
                .run_query(&graph_argv(), root)
                .unwrap()
        };
        let first = housed(
            FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
            output_base.path(),
        );
        drop(run(&first));
        write(root, "VERSION", "2\n").unwrap();
        let stderr = format!(
            "ERROR: {}/external/{broken}/BUILD.bazel:3:1: name 'oops' is not defined\n",
            output_base.path().display()
        );
        let edited = housed(
            FakeQuery::new(vec![partial(&stamp_graph(), &stderr)]),
            output_base.path(),
        );
        drop(run(&edited));
        assert_eq!(edited.expressions(), [full("\"@@stamp+//:lib\"")]);
        let next = housed(
            FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
            output_base.path(),
        );
        drop(run(&next));
        next.expressions()
    };
    assert_eq!(
        refreshed("other+"),
        Vec::<String>::new(),
        "an error in another repo leaves the loaded repo checked"
    );
    assert_eq!(
        refreshed("stamp+"),
        [full("\"@@stamp+//:lib\"")],
        "an error in the repo leaves it unknown"
    );
}

#[test]
fn a_changed_repo_the_graph_never_reads_leaves_the_kept_graph_served() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-unread-");
    write(
        output_base.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let graph = {
        let mut text = lines(&[("//pkg:a", &["//pkg:a.py"])]);
        text.push_str(&build_file("//pkg:BUILD.bazel", &[]));
        text.push('\n');
        text
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&graph)]),
        output_base.path(),
    );
    drop(
        PersistentGraphQuery::new(&first)
            .run_query(&graph_argv(), root)
            .unwrap(),
    );
    write(root, "VERSION", "2\n").unwrap();
    let edited = housed(FakeQuery::new(Vec::new()), output_base.path());
    drop(
        PersistentGraphQuery::new(&edited)
            .run_query(&graph_argv(), root)
            .unwrap(),
    );
    assert_eq!(edited.calls(), []);
    let settled = housed(FakeQuery::new(Vec::new()), output_base.path());
    assert!(
        PersistentGraphQuery::new(&settled)
            .kept_graph_repos(&graph_argv(), root)
            .is_some(),
        "a repo outside the graph never keeps the graph from being served"
    );
}

#[test]
fn a_repo_the_graph_never_reads_stays_out_of_the_kept_graph_after_a_refresh() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-leftover-");
    write(
        output_base.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    fs::create_dir_all(output_base.path().join("external/leftover+")).unwrap();
    let run = |fake: &FakeQuery| {
        PersistentGraphQuery::new(fake)
            .run_query(&graph_argv(), root)
            .unwrap()
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&first));
    write(root, "VERSION", "2\n").unwrap();
    let edited = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&edited));
    assert_eq!(edited.expressions(), [full("\"@@stamp+//:lib\"")]);
    let settled = housed(FakeQuery::new(Vec::new()), output_base.path());
    assert!(
        PersistentGraphQuery::new(&settled)
            .kept_graph_repos(&graph_argv(), root)
            .is_some(),
        "a refresh leaves out a repo the graph never reads"
    );
    write(root, "VERSION", "3\n").unwrap();
    let again = housed(
        FakeQuery::new(vec![FakeQuery::ok(&stamp_graph())]),
        output_base.path(),
    );
    drop(run(&again));
    assert_eq!(
        again.expressions(),
        [full("\"@@stamp+//:lib\"")],
        "a repo the graph reads stays watched"
    );
}

#[test]
fn a_graph_with_a_package_that_failed_to_load_keeps_every_repo_watched() {
    let scratch = workspace();
    let root = scratch.path();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-failed-");
    fs::create_dir_all(output_base.path().join("external/leftover+")).unwrap();
    let stderr = format!(
        "ERROR: {}/other/BUILD.bazel:3:1: name 'oops' is not defined\n",
        root.display()
    );
    let first = housed(
        FakeQuery::new(vec![partial(&stamp_graph(), &stderr)]),
        output_base.path(),
    );
    drop(
        PersistentGraphQuery::new(&first)
            .run_query(&graph_argv(), root)
            .unwrap(),
    );
    let next = housed(FakeQuery::new(Vec::new()), output_base.path());
    assert_eq!(
        PersistentGraphQuery::new(&next).kept_graph_repos(&graph_argv(), root),
        None,
        "a package that failed to load may read any repo"
    );
}

#[test]
fn a_changed_repo_refreshes_only_the_packages_that_load_it_by_its_apparent_name() {
    let scratch = workspace();
    let root = scratch.path();
    write(root, "VERSION", "1\n").unwrap();
    let output_base = dx_test_scratch::tempdir("dx-graph-seed-apparent-");
    write(
        output_base.path(),
        "external/@stamp+.marker",
        "abc\nFILE:@@//VERSION 0123\n",
    )
    .unwrap();
    let graph = {
        let mut text = lines(&[
            ("//pkg:a", &["@stamp//:lib", "//pkg:a.py"]),
            ("//other:b", &["//other:b.py"]),
            ("@stamp//:lib", &[]),
        ]);
        for line in [
            build_file("//pkg:BUILD.bazel", &["//pkg:defs.bzl"]),
            build_file("//other:BUILD.bazel", &["@tools//:defs.bzl"]),
            build_file("@stamp//:BUILD", &[]),
        ] {
            text.push_str(&line);
            text.push('\n');
        }
        text
    };
    let first = housed(
        FakeQuery::new(vec![FakeQuery::ok(&graph)]),
        output_base.path(),
    );
    drop(
        PersistentGraphQuery::new(&first)
            .run_query(&graph_argv(), root)
            .unwrap(),
    );
    write(root, "VERSION", "2\n").unwrap();
    let edited = housed(
        FakeQuery::new(vec![FakeQuery::ok(&graph)]),
        output_base.path(),
    );
    let query = PersistentGraphQuery::new(&edited);
    query.offer_graph(
        loaded(Vec::new()),
        Some(SeedRepos {
            changed: BTreeSet::new(),
            mapping: [
                ("stamp".to_owned(), "stamp+".to_owned()),
                ("tools".to_owned(), "tools+".to_owned()),
            ]
            .into(),
        }),
    );
    drop(query.run_query(&graph_argv(), root).unwrap());
    assert_eq!(edited.expressions(), [full("\"@stamp//:lib\"")]);
}
