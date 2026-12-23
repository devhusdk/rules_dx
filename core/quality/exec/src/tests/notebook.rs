use super::{fix, plan, run_plan, stage, temp};
use crate::engine::ExecError;
use crate::execute;
use crate::schema::{Capture, Convergence};
use alloc::collections::BTreeMap;

const DIRTY_NOTEBOOK: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": 3,\n   \"metadata\": {},\n   \"outputs\": [{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\"]}],\n   \"source\": [\"x=1\"]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";

#[test]
fn a_cell_source_fix_keeps_the_notebook_and_takes_the_cells() {
    let root = temp("cells");
    let original = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": null,\n   \"metadata\": {},\n   \"outputs\": [],\n   \"source\": [\"x=1\"]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";
    let raw = original.replace("x=1", "x = 1").replace('\n', "");
    let mut cells = fix("nbfix", 24_000);
    cells.cell_sources = true;
    let mut only = stage(&["n.ipynb"], Some(cells));
    only.checks = Vec::new();
    let capture = run_plan(&root, &plan(&root, &[("n.ipynb", original)], vec![only]));
    let spliced = quality_notebook::splice_sources(original, &raw).expect("splice");
    assert_ne!(spliced, raw);
    assert_eq!(
        capture.changed,
        BTreeMap::from([("n.ipynb".to_owned(), spliced)])
    );
    assert_eq!(capture.convergence, Convergence::Stable);
}

fn outputs_only_run(mode: &str) -> Result<Capture, ExecError> {
    let root = temp(mode);
    let mut strip = fix(mode, 24_000);
    strip.outputs_only = true;
    let mut only = stage(&["n.ipynb"], Some(strip));
    only.checks = Vec::new();
    let planned = plan(&root, &[("n.ipynb", DIRTY_NOTEBOOK)], vec![only]);
    execute(&planned, &root, &root, dx_test_wait::time_left(), None)
}

#[test]
fn an_outputs_only_fix_takes_the_stripped_notebook() {
    let capture = outputs_only_run("nbstrip").expect("stripped");
    assert_eq!(
        capture.changed,
        BTreeMap::from([(
            "n.ipynb".to_owned(),
            quality_notebook::strip_outputs(DIRTY_NOTEBOOK).expect("strip")
        )])
    );
}

#[test]
fn an_outputs_only_fix_keeps_the_sources_an_earlier_stage_fixed() {
    let root = temp("nbchain");
    let mut cells = fix("nbfix", 24_000);
    cells.cell_sources = true;
    let mut strip = fix("nbstrip", 24_000);
    strip.outputs_only = true;
    let stages = [cells, strip]
        .map(|fixer| {
            let mut only = stage(&["n.ipynb"], Some(fixer));
            only.checks = Vec::new();
            only
        })
        .to_vec();
    let capture = run_plan(&root, &plan(&root, &[("n.ipynb", DIRTY_NOTEBOOK)], stages));
    let spliced =
        quality_notebook::splice_sources(DIRTY_NOTEBOOK, &DIRTY_NOTEBOOK.replace("x=1", "x = 1"))
            .expect("splice");
    let both = quality_notebook::strip_outputs(&spliced).expect("strip");
    assert!(both.contains("x = 1"));
    assert_eq!(
        capture.changed,
        BTreeMap::from([("n.ipynb".to_owned(), both)])
    );
}

#[test]
fn an_outputs_only_fix_that_touches_a_source_fails() {
    let err = outputs_only_run("nbfix").expect_err("source rewrite");
    assert_eq!(
        err.0,
        "fake: n.ipynb: rewrite changed more than outputs and execution counts"
    );
}

#[test]
fn an_outputs_only_fix_that_exits_rejected_fails() {
    let err = outputs_only_run("crash").expect_err("rejected exit");
    assert!(err.0.starts_with("fake: fixer exited 1: "), "{}", err.0);
}
