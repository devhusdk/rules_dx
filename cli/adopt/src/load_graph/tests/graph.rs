use super::support::{compared, global, impact, packages};
use crate::load_graph::graph::{LoadGraph, Parsed};
use crate::load_graph::impact::bzl_impact;
use crate::load_graph::labels::{is_main_label, label_path, repo_matches};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_test_scratch::write;
use std::path::Path;

#[test]
fn a_graph_parses_each_file_once_however_often_it_is_asked() {
    let scratch = dx_test_scratch::tempdir("dx-load-graph-parse-once-");
    let root = scratch.path();
    write(
        root,
        "a.bzl",
        "load(\"//:b.bzl\", \"helper\")\ndef run():\n    helper()\n",
    )
    .unwrap();
    write(root, "b.bzl", "def helper():\n    pass\n").unwrap();
    let graph = graph_over(root);
    let first = graph.symbol_closure("a.bzl", "", "run").unwrap();
    assert_eq!(
        first,
        BTreeSet::from(["a.bzl".to_owned(), "b.bzl".to_owned()])
    );
    let first_function = graph.function_of("a.bzl", "run").unwrap().unwrap();
    let first_bindings = graph.bindings_of("a.bzl").unwrap();
    write(
        root,
        "a.bzl",
        "def run():\n    pass\ndef other():\n    pass\n",
    )
    .unwrap();
    assert_eq!(graph.symbol_closure("a.bzl", "", "run").unwrap(), first);
    assert_eq!(
        *graph.function_of("a.bzl", "run").unwrap().unwrap(),
        *first_function
    );
    assert_eq!(graph.bindings_of("a.bzl").unwrap(), first_bindings);
    assert_eq!(
        graph_over(root).symbol_closure("a.bzl", "", "run").unwrap(),
        BTreeSet::from(["a.bzl".to_owned()])
    );
}

#[test]
fn every_view_of_a_file_in_one_graph_reads_the_same_text() {
    let scratch = dx_test_scratch::tempdir("dx-load-graph-one-text-");
    let root = scratch.path();
    write(root, "a.bzl", "def run():\n    pass\n").unwrap();
    let graph = graph_over(root);
    assert!(graph.function_of("a.bzl", "run").unwrap().is_some());
    write(
        root,
        "a.bzl",
        "def other():\n    pass\nNAME = \"@late//:x\"\n",
    )
    .unwrap();
    assert!(graph.function_of("a.bzl", "other").unwrap().is_none());
    assert!(graph.literals_in("a.bzl").unwrap().is_empty());
    assert!(graph.globals_of("a.bzl").unwrap().is_some());
    assert!(
        graph_over(root)
            .function_of("a.bzl", "other")
            .unwrap()
            .is_some()
    );
}

#[test]
fn adding_a_file_reads_the_text_its_later_views_parse() {
    let scratch = dx_test_scratch::tempdir("dx-load-graph-add-text-");
    let root = scratch.path();
    write(
        root,
        "a.bzl",
        "load(\"//:b.bzl\", \"helper\")\ndef run():\n    helper()\n",
    )
    .unwrap();
    write(root, "b.bzl", "def helper():\n    pass\n").unwrap();
    let mut graph = graph_over(root);
    graph.add("a.bzl", "").unwrap();
    assert_eq!(graph.loads["a.bzl"], ["b.bzl"]);
    write(root, "a.bzl", "def other():\n    pass\n").unwrap();
    assert!(graph.function_of("a.bzl", "run").unwrap().is_some());
    assert!(graph.function_of("a.bzl", "other").unwrap().is_none());
}

#[test]
fn build_parse_errors_fail() {
    let scratch = dx_test_scratch::tempdir("dx-load-build-error-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "app/BUILD.bazel", "load(\"//:defs.bzl\"\n").unwrap();
    let error = bzl_impact(root, &["defs.bzl".to_owned()], &[]).expect_err("parse error");
    assert!(error.message().starts_with("app/BUILD.bazel: "), "{error}");
}

#[test]
fn deleted_bzl_still_matches_its_loaders() {
    let scratch = dx_test_scratch::tempdir("dx-load-deleted-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//tools:gone.bzl\", \"g\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(root, &["tools/gone.bzl"], &[]),
        [packages("tools/gone.bzl", &["//app:all"])]
    );
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nregister_toolchains(\"//tc:all\")\n",
    )
    .unwrap();
    write(
        root,
        "tc/BUILD.bazel",
        "load(\"//tools:tc_gone.bzl\", \"t\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(root, &["tools/gone.bzl", "tools/tc_gone.bzl"], &[]),
        [
            packages("tools/gone.bzl", &["//app:all"]),
            global("tools/tc_gone.bzl", "toolchain input"),
        ]
    );
    assert_eq!(
        compared(root, &["tools/gone.bzl", "tools/tc_gone.bzl"]),
        [
            packages("tools/gone.bzl", &["//app:all"]),
            packages("tools/tc_gone.bzl", &["//tc:all"]),
        ]
    );
    write(
        root,
        "MODULE.bazel",
        "module(name = \"demo\")\nregister_execution_platforms(\"//tc:all\")\n",
    )
    .unwrap();
    assert_eq!(
        compared(root, &["tools/tc_gone.bzl"]),
        [global("tools/tc_gone.bzl", "platform input")]
    );
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, ".bazelrc", "build --platforms=//tc:host\n").unwrap();
    assert_eq!(
        compared(root, &["tools/tc_gone.bzl"]),
        [global("tools/tc_gone.bzl", "platform input")]
    );
    write(root, ".bazelrc", "build --extra_toolchains=//tc:host\n").unwrap();
    assert_eq!(
        compared(root, &["tools/tc_gone.bzl"]),
        [packages("tools/tc_gone.bzl", &["//tc:all"])]
    );
}

fn graph_over(workspace: &Path) -> LoadGraph<'_> {
    LoadGraph {
        workspace,
        names: Vec::new(),
        loads: BTreeMap::new(),
        external: BTreeMap::new(),
        parsed: Parsed::default(),
    }
}

#[test]
fn label_path_reads_every_label_form() {
    let names = vec!["self".to_owned()];
    let path = |label| label_path(label, "pkg", &names);
    let at = |file: &str, package: &str| Some((file.to_owned(), package.to_owned()));
    assert_eq!(path("//p:n.bzl"), at("p/n.bzl", "p"));
    assert_eq!(path("//p"), at("p/p", "p"));
    assert_eq!(path("//:n.bzl"), at("n.bzl", ""));
    assert_eq!(path(":n.bzl"), at("pkg/n.bzl", "pkg"));
    assert_eq!(path("n.bzl"), at("pkg/n.bzl", "pkg"));
    assert_eq!(path("@//p:n.bzl"), at("p/n.bzl", "p"));
    assert_eq!(path("@self//p:n.bzl"), at("p/n.bzl", "p"));
    assert_eq!(path("@@self//p:n.bzl"), at("p/n.bzl", "p"));
    assert_eq!(path("@self"), at("self", ""));
    for other in [
        "@r//p:n.bzl",
        "@@r+//p:n.bzl",
        "@r",
        "//p:",
        "@r:n",
        ":",
        "",
        "//p:../n",
    ] {
        assert_eq!(path(other), None, "{other}");
    }
}

#[test]
fn load_graph_selects_direct_and_transitive_loaders() {
    let scratch = dx_test_scratch::tempdir("dx-load-transitive-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "tools/BUILD.bazel", "").unwrap();
    write(root, "tools/a.bzl", "load(\":b.bzl\", \"b\")\n").unwrap();
    write(root, "tools/b.bzl", "B = 1\n").unwrap();
    write(root, "app/BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
    write(root, "lib/BUILD", "load(\"//tools:b.bzl\", \"b\")\n").unwrap();
    write(root, "BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
    assert_eq!(
        impact(root, &["tools/a.bzl", "tools/b.bzl"], &[]),
        [
            packages("tools/a.bzl", &["//:all", "//app:all"]),
            packages("tools/b.bzl", &["//:all", "//app:all", "//lib:all"]),
        ]
    );
}

#[test]
fn load_graph_selects_loaders_of_scl_files() {
    let scratch = dx_test_scratch::tempdir("dx-load-scl-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "tools/BUILD.bazel", "").unwrap();
    write(root, "tools/a.bzl", "load(\":x.scl\", \"x\")\n").unwrap();
    write(root, "tools/x.scl", "X = 1\n").unwrap();
    write(root, "app/BUILD.bazel", "load(\"//tools:a.bzl\", \"a\")\n").unwrap();
    write(root, "lib/BUILD", "load(\"//tools:x.scl\", \"x\")\n").unwrap();
    assert_eq!(
        impact(root, &["tools/x.scl"], &[]),
        [packages("tools/x.scl", &["//app:all", "//lib:all"])]
    );
}

#[test]
fn main_labels_name_this_module() {
    let names = vec!["self".to_owned()];
    for main in ["//p:n", ":n", "@//p:n", "@self//p", "@@self//p:n", "@self"] {
        assert!(is_main_label(main, &names), "{main}");
    }
    for other in ["@r//p:n", "@@r+//p:n", "@r", "n", "@self//p:"] {
        assert!(!is_main_label(other, &names), "{other}");
    }
}

#[test]
fn relative_loads_in_a_bzl_resolve_against_its_label_package() {
    let scratch = dx_test_scratch::tempdir("dx-load-relative-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "tools/BUILD.bazel", "").unwrap();
    write(root, "tools/sub/a.bzl", "load(\":helper.bzl\", \"h\")\n").unwrap();
    write(root, "tools/helper.bzl", "H = 1\n").unwrap();
    write(root, "tools/sub/helper.bzl", "H = 2\n").unwrap();
    write(
        root,
        "app/BUILD.bazel",
        "load(\"//tools:sub/a.bzl\", \"a\")\n",
    )
    .unwrap();
    assert_eq!(
        impact(root, &["tools/helper.bzl", "tools/sub/helper.bzl"], &[]),
        [
            packages("tools/helper.bzl", &["//app:all"]),
            packages("tools/sub/helper.bzl", &[]),
        ]
    );
}

#[test]
fn repo_matches_only_plus_separated_names() {
    assert!(repo_matches("foo+bar", "foo+"));
    assert!(!repo_matches("foo~bar", "foo~"));
}
