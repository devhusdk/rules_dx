use super::*;
use crate::resolve::rule_graph;
use crate::resolve::types::KEEP_GOING_PARTIAL;
use crate::resolve::{FakeQuery, RuleGraph};
use core::cell::RefCell;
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
    let download_disabled = |label: &str, repo: &str| {
        format!(
            "ERROR: Skipping '{label}': no such package '@@{repo}//': \
             java.io.IOException: Failed to download repository @@{repo}: download is disabled.\n"
        )
    };
    let left = format!(
        "{}{}",
        download_disabled("@m//:lib", "m+"),
        download_disabled("@x//:lib", "+ext+x")
    );
    let fake = FakeQuery::new(vec![
        FakeQuery::ok(""),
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
    assert_eq!(expressions.len(), 8, "{expressions:?}");
    assert_eq!(expressions[3], "");
    let fetch = &fake.calls()[4].0;
    assert!(fetch.contains(&"fetch".to_owned()), "{fetch:?}");
    assert!(!fetch.contains(&"--repository_disable_download".to_owned()));
    assert_eq!(expressions[5], full("set(\"@m//:lib\" \"@x//:lib\")"));
    assert_eq!(
        expressions[6],
        full("set(\"@@+ext+sib//:s\" \"@@y+//:dep\" \"@y//:dep\")")
    );
    for closure in [1, 5, 6] {
        let argv = &fake.calls()[closure].0;
        for flag in [
            "--repository_disable_download",
            "--experimental_repository_disable_download_cache_hits",
        ] {
            assert!(argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
        }
    }
    assert_eq!(expressions[7], "m+");
    graph.require_loaded(["//other:b"]).expect("loaded");
    let seeds = |label: &str| graph.reached_rules(&[label.to_owned()]);
    assert!(seeds("//other:b").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:b.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//other:s.py").contains(&"//pkg:a".to_owned()));
    assert!(seeds("//pkg:defs.bzl").contains(&"//pkg:a".to_owned()));
    assert!(seeds("@@y+//:BUILD").contains(&"//pkg:c".to_owned()));
    assert!(!seeds("//other:s.py").contains(&"//pkg:c".to_owned()));
}

struct OutputBase {
    defined: &'static str,
    fetched: RefCell<&'static str>,
}

impl QueryRunner for OutputBase {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        None
    }

    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Ok(FakeQuery::ok(""))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        if !argv.iter().any(|arg| arg == "--nofetch") {
            *self.fetched.borrow_mut() = self.defined;
        }
        let target = format!("@ext//:{}", self.fetched.borrow());
        Ok(FakeQuery::ok(&lines(&[
            ("//pkg:a", &["@ext//:lib", "//pkg:a.py"]),
            ("@ext//:lib", &[target.as_str()]),
            (target.as_str(), &[]),
        ])))
    }
}

#[test]
fn a_repo_redefined_under_the_same_name_yields_the_new_repos_targets() {
    let scratch = workspace();
    let root = scratch.path();
    let bazel = OutputBase {
        defined: "new_lib",
        fetched: RefCell::new("old_lib"),
    };
    let graph = RuleGraph::load(root, &LazyGraphQuery::new(&bazel), &[]).expect("graph loads");
    let reaches = |label: &str| {
        graph
            .reached_rules(&[label.to_owned()])
            .contains(&"//pkg:a".to_owned())
    };
    assert!(reaches("@ext//:new_lib"));
    assert!(!reaches("@ext//:old_lib"));
}

#[test]
fn a_package_whose_loads_cannot_be_downloaded_is_fetched_for_the_host() {
    let scratch = workspace();
    let root = scratch.path();
    let stderr = format!(
        "ERROR: {}/other/BUILD.bazel:1:1: error loading package 'other': \
         no such package '@@new+//': java.io.IOException: \
         Failed to download repository @@new+: download is disabled.\n",
        root.display()
    );
    let fake = FakeQuery::new(vec![
        FakeQuery::ok(""),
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
        calls[4].0.contains(&"fetch".to_owned()),
        "a package that failed to load is fetched with no user record: {calls:?}"
    );
    assert_eq!(fake.expressions()[5], full("set(\"//other:all\")"));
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
        let mut outputs = vec![FakeQuery::ok(""), partial(&listed, &stderr)];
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
        FakeQuery::ok(""),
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
        !expressions[2..].contains(&expressions[1]),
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
        FakeQuery::ok(""),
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
    let (query_head, query_options) = split(&calls[1], "query");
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
                && !NO_REMOTE_REPOS.contains(&option.as_str())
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
fn every_full_graph_query_loads_the_main_packages_and_asks_bazel_again() {
    let scratch = workspace();
    let outputs = || [FakeQuery::ok(""), FakeQuery::ok(&base_graph())];
    let fake = FakeQuery::new([outputs(), outputs()].into_iter().flatten().collect());
    for _ in 0..2 {
        drop(
            LazyGraphQuery::new(&fake)
                .run_query(&graph_argv(), scratch.path())
                .unwrap(),
        );
    }
    let main = "kind('rule', //...)".to_owned();
    assert_eq!(
        fake.expressions(),
        [main.clone(), full("//..."), main, full("//...")]
    );
    for (argv, _) in fake.calls().iter().step_by(2) {
        for flag in ["--repository_disable_download", "--noremote_accept_cached"] {
            assert!(!argv.contains(&flag.to_owned()), "{flag}: {argv:?}");
        }
    }
}
