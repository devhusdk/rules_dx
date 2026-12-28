use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use std::fs;

const CABAL_MODULE: &str = "cabal = use_extension(\"//haskell:extensions.bzl\", \"cabal\")\ncabal.lock(name = \"hackage\", lock = \"//hs:cabal.lock.json\")\n";
const APP_CABAL: &str = "cabal-version: 3.0\nname: app\nversion: 0.1.0.0\nbuild-type: Simple\n\nlibrary\n  build-depends: base, safe ==0.3.21\n";
const CABAL_FILES: [&str; 4] = [
    "hs/cabal.project",
    "hs/cabal.project.freeze",
    "hs/cabal.lock.json",
    "hs/app.cabal",
];

fn cabal_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, CABAL_MODULE, true);
    harness.write_source("hs/cabal.project", "packages: .\n");
    harness.write_source(
        "hs/cabal.project.freeze",
        "constraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
    );
    harness.write_source(
        "hs/cabal.lock.json",
        "{\"packages\":[{\"name\":\"base\",\"version\":\"4.20.2.0\"},{\"name\":\"safe\",\"version\":\"0.3.21\"}]}\n",
    );
    harness.write_source("hs/app.cabal", APP_CABAL);
    harness
}

fn cabal_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    CABAL_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

#[test]
fn consumer_cabal_check_runs_the_lock_step_in_check_mode() {
    let harness = cabal_harness("cabal-check");
    let before = cabal_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "hackage"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(launches[0].argv.last().map(String::as_str), Some("--check"));
    assert_eq!(cabal_bytes(&harness), before);
}

#[test]
fn consumer_cabal_apply_runs_the_lock_step() {
    let harness = cabal_harness("cabal-apply");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "hackage"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        launches[0].argv.iter().nth_back(4).map(String::as_str),
        Some("@rules_dx//haskell/private/tools/lock")
    );
    assert_eq!(
        launches[0].argv.last().map(String::as_str),
        Some("--upgrade-all")
    );
}

#[test]
fn consumer_cabal_apply_refreshes_a_stale_or_missing_lock() {
    let stale = cabal_harness("cabal-stale");
    stale.write_source(
        "hs/cabal.lock.json",
        "{\"packages\":[{\"name\":\"safe\",\"version\":\"0.3.20\"}]}\n",
    );
    let first = cabal_harness("cabal-first");
    for rel in ["hs/cabal.project.freeze", "hs/cabal.lock.json"] {
        fs::remove_file(first.workspace.join(rel)).expect("remove lock");
    }
    for harness in [stale, first] {
        let check = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(&["update", "hackage"], &check, &harness);
        assert_eq!(code, 1i32, "{out}{err}");
        assert!(err.contains("`dx update --apply hackage`"), "{err}");
        assert!(check.launches.borrow().is_empty());
        let apply = ScriptRunner::new(&[]);
        let (code_2, out_2, err_2) = run_with(&["update", "--apply", "hackage"], &apply, &harness);
        assert_eq!(code_2, 0i32, "{out_2}{err_2}");
        assert_eq!(apply.launches.borrow().len(), 1);
    }
}

#[test]
fn consumer_cabal_apply_package_rewrites_the_bound_and_moves_only_that_package() {
    let harness = cabal_harness("cabal-bound");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "hackage:safe", "0.3.22"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        String::from_utf8(read_bytes(&harness, "hs/app.cabal")).expect("utf8"),
        APP_CABAL.replace("safe ==0.3.21", "safe ==0.3.22")
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert_eq!(
        launches[0].argv.iter().nth_back(5).map(String::as_str),
        Some("@rules_dx//haskell/private/tools/lock")
    );
    assert!(
        launches[0]
            .argv
            .ends_with(&["--upgrade", "safe"].map(str::to_owned)),
        "{:?}",
        launches[0]
    );
}

#[test]
fn consumer_cabal_refusals_launch_nothing() {
    let harness = cabal_harness("cabal-refuse");
    let before = cabal_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--offline", "hackage"], &runner, &harness);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("offline_required"), "{err}");
    let (code_2, _, err_2) = run_with(
        &["update", "--apply", "hackage:missing", "1.0"],
        &runner,
        &harness,
    );
    assert_ne!(code_2, 0i32, "{err_2}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(cabal_bytes(&harness), before);
}
