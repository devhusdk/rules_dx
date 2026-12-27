use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::stage;
use crate::test_support::Harness;
use crate::update_live::ScriptRunner;
use std::fs;
use std::path::Path;

const HEX_MODULE: &str = "hex = use_extension(\"//elixir:extensions.bzl\", \"hex\")\nhex.lock(name = \"deps\", lock = \"//third_party/elixir:hex.lock.json\")\n";
const OPAM_MODULE: &str = "opam = use_extension(\"//ocaml:extensions.bzl\", \"opam\")\nopam.lock(name = \"ocaml_app\", lock = \"//ocaml/app:opam.lock.json\")\n";
const OPAM_FILE: &str = "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {>= \"0.8.5\"}\n  \"ocaml\" {>= \"5.5\"}\n]\n";

pub(super) fn hex_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, HEX_MODULE, false);
    harness.write_source("third_party/elixir/mix.exs", "defmodule App do\nend\n");
    harness.write_source("third_party/elixir/mix.lock", "%{}\n");
    harness.write_source("third_party/elixir/hex.lock.json", "{}\n");
    harness
}

#[test]
fn consumer_hex_check_reports_drift_and_apply_writes_mix_lock_then_the_hub_lock() {
    let harness = hex_harness("hex-apply");
    let runner = ScriptRunner::new(&[]);
    stage(&runner, &[("mix.lock", "%{\"jason\" => 1}\n")]);
    let (code, out, err) = run_with(&["update", "deps"], &runner, &harness);
    assert_ne!(code, 0i32, "{out}{err}");
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/mix.lock"),
        b"%{}\n"
    );

    let runner_2 = ScriptRunner::new(&[]);
    stage(&runner_2, &[("mix.lock", "%{\"jason\" => 1}\n")]);
    let (code_7, out_2, err_7) = run_with(&["update", "--apply", "deps"], &runner_2, &harness);
    assert_eq!(code_7, 0i32, "{out_2}{err_7}");
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/mix.lock"),
        b"%{\"jason\" => 1}\n"
    );
    assert_eq!(
        read_bytes(&harness, "third_party/elixir/mix.exs"),
        b"defmodule App do\nend\n"
    );
    let launches = runner_2.launches.borrow();
    let mix = launches
        .iter()
        .position(|run| run.argv.iter().any(|arg| arg == "deps.update"))
        .expect("mix deps.update");
    let hub = launches
        .iter()
        .position(|run| {
            run.argv
                .iter()
                .any(|arg| arg == "@rules_dx//elixir/private/tools/lock")
        })
        .expect("hub lock refresh");
    assert!(mix < hub, "{launches:?}");
}

pub(super) fn opam_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, OPAM_MODULE, false);
    harness.write_source("ocaml/app/ocaml_app.opam", OPAM_FILE);
    harness.write_source(
        "ocaml/app/opam.lock.json",
        r#"{"ecosystem": "opam", "inputs": {"ocaml_app.opam": "00", "ocaml_app.opam.locked": "11"}, "packages": []}"#,
    );
    harness.write_source(
        "ocaml/app/ocaml_app.opam.locked",
        "opam-version: \"2.0\"\ndepends: [\n  \"astring\" {= \"0.8.5\"}\n]\n",
    );
    harness
}

#[test]
fn consumer_opam_edits_the_constraint_and_upgrades_only_that_package() {
    let harness = opam_harness("opam-edit");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "ocaml_app:astring", "0.9.0"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        read_bytes(&harness, "ocaml/app/ocaml_app.opam"),
        OPAM_FILE.replace("0.8.5", "0.9.0").as_bytes()
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    assert!(
        launches[0].argv.ends_with(&[
            "--dir".to_owned(),
            harness
                .workspace
                .join("ocaml/app")
                .to_string_lossy()
                .into_owned(),
            "--upgrade".to_owned(),
            "astring".to_owned(),
        ]),
        "{launches:?}"
    );
}

#[test]
fn consumer_opam_apply_creates_a_missing_lock_beside_its_manifest() {
    let harness = opam_harness("opam-first-lock");
    fs::remove_file(harness.workspace.join("ocaml/app/opam.lock.json")).expect("remove lock");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "ocaml_app"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 1, "{launches:?}");
    let dir = harness.workspace.join("ocaml/app");
    assert!(
        launches[0].argv.iter().any(|arg| Path::new(arg) == dir),
        "{launches:?}"
    );
}

#[test]
fn consumer_opam_refuses_an_undeclared_package_and_writes_nothing() {
    let harness = opam_harness("opam-undeclared");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "ocaml_app:lwt", "5.7.0"],
        &runner,
        &harness,
    );
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(runner.launches.borrow().is_empty());
    assert_eq!(
        read_bytes(&harness, "ocaml/app/ocaml_app.opam"),
        OPAM_FILE.as_bytes()
    );
}

#[test]
fn consumer_hex_offline_needs_network_and_launches_nothing() {
    let harness = hex_harness("hex-offline");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--offline", "deps"], &runner, &harness);
    assert_ne!(code, 0i32, "{out}{err}");
    assert!(runner.launches.borrow().is_empty());
}
