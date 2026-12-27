use super::support::SHARED_BUILD_LAUNCHES;
use super::support::fix_apply_with_staged_verify;
use super::support::launched_phases;
use crate::test_support::Harness;
use dx_cli_testing::graph_rule;
use dx_cli_testing::intended_witness;
use dx_cli_testing::plan_summaries;
use dx_plan::resolve::rule_graph::query_flags;
use std::path::PathBuf;

fn graph_calls(harness: &Harness) -> usize {
    harness
        .query
        .calls
        .borrow()
        .iter()
        .filter(|argv| {
            argv.windows(query_flags().len())
                .any(|flags| flags.iter().eq(query_flags().iter()))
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
fn check_loads_the_rule_graph_once_across_phases() {
    let harness = pkg_harness("umbrella-graph-once-check");
    harness.query.stand_checks(&["//pkg:extra", "//pkg:lib"]);
    harness.query.script_graph(&[
        graph_rule("//pkg:lib", &["//pkg:a.py"], &[]),
        graph_rule("//pkg:extra", &["//pkg:a.py"], &[]),
    ]);
    let (code, out, err) = harness.run(&["check", "--output=text", "pkg/a.py"]);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        launched_phases(&harness),
        SHARED_BUILD_LAUNCHES,
        "generate and the shared build"
    );
    assert_eq!(
        plan_summaries(&out),
        [
            ("generate", "//pkg:all"),
            ("format analysis", "//pkg:extra //pkg:lib"),
            ("lint analysis", "//pkg:extra //pkg:lib"),
            ("typecheck analysis", "//pkg:extra //pkg:lib"),
        ],
        "every analysis phase plans the same owners: {out}"
    );
    assert_eq!(graph_calls(&harness), 1, "one graph load for the run");
}

#[test]
fn fix_apply_reloads_the_rule_graph_after_a_write() {
    let mut harness = pkg_harness("umbrella-graph-reload");
    drop(harness.results.insert(
        "//test:corpus".to_owned(),
        harness.valid_result(vec![], vec![harness.replacement_in("pkg/a.py", b"y")]),
    ));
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
