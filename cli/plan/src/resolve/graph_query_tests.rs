use super::*;
use crate::resolve::rule_graph;
use crate::resolve::{FakeQuery, RuleGraph};
use dx_test_scratch::write_settled as write;
use dx_testing::cli::{graph_rule, graph_stdout, strings};

fn graph_argv() -> Vec<String> {
    rule_graph::query_argv(Path::new("/w"), &[])
}

fn workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-resolve-graph-query-");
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
    let query = LazyGraphQuery::new(&fake);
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
    graph.require_loaded(["//other:b"]).expect("loaded");
    let seeds = |label: &str| graph.reached_rules(&[label.to_owned()]);
    assert!(seeds("//other:b").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:b.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:s.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//pkg:defs.bzl").contains(&"//pkg:a".to_owned()));
    assert!(seeds("@@y+//:BUILD").contains(&"//pkg:c".to_owned()));
    assert!(!seeds("//other:s.py").contains(&"//pkg:c".to_owned()));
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
    let got = LazyGraphQuery::new(&fake)
        .run_query(&graph_argv(), scratch.path())
        .unwrap();
    assert_eq!(got.stdout, base_graph().into_bytes());
    assert_eq!(fake.expressions(), [full("//...")]);
    assert!(on_disk(&fake.calls()[0].0), "{:?}", fake.calls()[0].0);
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
    let got = LazyGraphQuery::new(&fake)
        .run_query(&graph_argv(), scratch.path())
        .unwrap();
    assert_eq!(got.stdout, base_graph().into_bytes());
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
    let query = LazyGraphQuery::new(&fake);
    let graph = RuleGraph::load(root, &query, &[]).expect("graph loads");
    let calls = fake.calls();
    assert!(
        calls[3].0.contains(&"fetch".to_owned()),
        "a package that failed to load is fetched with no user record: {calls:?}"
    );
    assert_eq!(fake.expressions()[4], full("set(\"//other:all\")"));
    assert!(on_disk(&calls[4].0), "{:?}", calls[4].0);
    graph.require_loaded(["//other:b"]).expect("loaded");
    assert!(
        graph
            .reached_rules(&["//other:b.py".to_owned()])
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
        let query = LazyGraphQuery::new(&fake);
        let answer = query
            .run_query(&rule_graph::query_argv(root, &[]), root)
            .unwrap();
        let graph =
            RuleGraph::load(root, &FakeQuery::new(vec![answer.clone()]), &[]).expect("graph loads");
        assert!(
            graph
                .reached_rules(&["@@y+//:BUILD".to_owned()])
                .contains(&"//pkg:c".to_owned())
        );
        let mut records: Vec<String> = String::from_utf8_lossy(&answer.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        records.sort();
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
    assert_ne!(alone, Vec::<String>::new());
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
    let query = LazyGraphQuery::new(&fake);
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
    assert!(graph.require_loaded(["//other:b"]).is_err());
    assert!(
        graph
            .reached_rules(&["//pkg:x.txt".to_owned()])
            .contains(&"//pkg:a".to_owned())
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

fn main_argv() -> Vec<String> {
    let mut argv = graph_argv();
    if let Some(last) = argv.last_mut() {
        "kind('rule', //...)".clone_into(last);
    }
    argv
}

#[test]
fn every_main_graph_query_asks_bazel_and_may_fetch() {
    let scratch = workspace();
    let root = scratch.path();
    let lines = [graph_rule("//pkg:lib", &["//pkg:a.py"], &[])];
    let fake = FakeQuery::new(vec![FakeQuery::graph(&lines), FakeQuery::graph(&lines)]);
    let argv = main_argv();
    let run = || LazyGraphQuery::new(&fake).run_query(&argv, root).unwrap();
    assert_eq!(run().stdout, graph_stdout(&lines).into_bytes());
    assert_eq!(run().stdout, graph_stdout(&lines).into_bytes());
    let fetching: Vec<String> = argv
        .iter()
        .filter(|arg| *arg != "--repository_disable_download")
        .cloned()
        .collect();
    assert_eq!(
        fake.calls()
            .into_iter()
            .map(|(call, _)| call)
            .collect::<Vec<_>>(),
        [fetching.clone(), fetching],
        "one query per run with no deps() closure"
    );
}

#[test]
fn every_full_graph_query_asks_bazel_again() {
    let scratch = workspace();
    let fake = FakeQuery::new(vec![
        FakeQuery::ok(&base_graph()),
        FakeQuery::ok(&base_graph()),
    ]);
    for _ in 0..2 {
        drop(
            LazyGraphQuery::new(&fake)
                .run_query(&graph_argv(), scratch.path())
                .unwrap(),
        );
    }
    assert_eq!(fake.expressions(), [full("//..."), full("//...")]);
}
