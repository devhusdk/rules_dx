use super::support::fix_apply_with_staged_verify;
use crate::exec::test_support::Harness;
use crate::exec::test_support::graph_rule;
use crate::exec::test_support::intended_modify;
use crate::exec::test_support::intended_witness;
use std::fs;
use std::path::PathBuf;

fn graph_calls(harness: &Harness) -> usize {
    harness
        .query
        .calls
        .borrow()
        .iter()
        .filter(|argv| {
            matches!(
                argv.last().map(String::as_str),
                Some("kind('rule', deps(//...))" | "kind('rule', //...)")
            )
        })
        .count()
}

fn pkg_harness(name: &str) -> Harness {
    let harness = Harness::umbrella_clean(name);
    harness.write_source("pkg/BUILD.bazel", "");
    harness.write_source("pkg/a.py", "x = 1\n");
    harness
}

#[test]
fn fix_apply_on_a_file_writes_no_other_file() {
    let mut harness = pkg_harness("umbrella-apply-file-scope");
    harness.write_source("other/BUILD.bazel", "abc\n");
    let files = [
        intended_modify("other/BUILD.bazel", b"abc\n", b"xyz\n"),
        intended_modify("pkg/BUILD.bazel", b"", b"py_library()\n"),
    ];
    harness.intended = Some(intended_witness("check", true, &files.join(","), ""));
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
    let (code, out, err) = harness.run(&["check", "--apply", "--output=text", "pkg/a.py"]);
    let read = |path: &str| fs::read_to_string(harness.workspace.join(path)).expect("read");
    assert_eq!(read("other/BUILD.bazel"), "abc\n", "{out}{err}");
    assert_eq!(read("pkg/BUILD.bazel"), "py_library()\n", "{out}{err}");
    assert_eq!(read("pkg/a.py"), "x = 1\n", "{out}{err}");
    assert_ne!(code, 0i32, "the unwritten change is reported: {out}{err}");
    assert!(
        format!("{out}{err}").contains("other/BUILD.bazel"),
        "{out}{err}"
    );
}

#[test]
fn check_loads_the_rule_graph_once_across_phases() {
    let harness = pkg_harness("umbrella-graph-once-check");
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
    ]);
    let (code, out, err) = harness.run(&["check", "--output=text", "pkg/a.py"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        harness.seen_env.borrow().len(),
        2,
        "generate and the shared build"
    );
    assert_eq!(
        out.matches("for //pkg:extra //pkg:lib").count(),
        3,
        "every analysis phase plans the same owners: {out}"
    );
    assert!(out.contains("Running generate for //pkg:all"), "{out}");
    assert_eq!(graph_calls(&harness), 1, "one graph load for the run");
}

#[test]
fn fix_apply_reloads_the_rule_graph_after_a_write() {
    let mut harness = pkg_harness("umbrella-graph-reload");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement_in("pkg/a.py", b"y")]),
    ));
    harness.intended = Some(intended_witness("default", true, "", ""));
    harness
        .query
        .script_graph(&[graph_rule("//pkg:lib", &["//pkg:a.py"], &[])]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:new", &["//pkg:a.py"], &[]),
    ]);
    let staged = harness.staged_artifacts();
    let clean = Harness::result_full(vec![], vec![], vec![], vec![]);
    let verify_files: Vec<(PathBuf, Vec<u8>)> = staged
        .iter()
        .map(|entry| {
            let path = &entry.0;
            (path.clone(), clean.clone())
        })
        .collect();
    let (_, out, err) = fix_apply_with_staged_verify(
        &harness,
        verify_files,
        Some(intended_witness("check", true, "", "")),
        5,
        &["check", "--apply", "--output=text", "pkg/a.py"],
    );
    assert!(
        graph_calls(&harness) >= 2,
        "a phase that applied edits invalidates the graph: {out}{err}"
    );
    assert!(
        out.contains("//pkg:new"),
        "later plans see the new owner: {out}"
    );
}
