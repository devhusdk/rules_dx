use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::uv_call;
use super::npm::MIXED_MODULE;
use super::npm::PACKAGE_JSON;
use super::npm::PNPM_LOCK;
use super::npm::npm_check;
use super::npm::npm_env;
use crate::test_support::Harness;
use crate::update_live::Launch;
use crate::update_live::ScriptRunner;
use crate::update_live::fake_pinned;

const CARGO_MANIFEST: &str =
    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nserde = \"1\"\n";
const CARGO_LOCK: &str = "version = 4\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
const CARGO_FILES: [&str; 4] = [
    "consumer-rs/crates/Cargo.toml",
    "consumer-rs/crates/Cargo.lock",
    "consumer-rs/tools/Cargo.toml",
    "consumer-rs/tools/Cargo.lock",
];
const CARGO_MODULE: &str = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//consumer-rs/crates:Cargo.lock\", cargo_toml = \"//consumer-rs/crates:Cargo.toml\")\ncrate.from_cargo(name = \"tool_crates\", cargo_lock = \"//consumer-rs/tools:Cargo.lock\", cargo_toml = \"//consumer-rs/tools:Cargo.toml\")\nuse_repo(crate, \"crates\", \"tool_crates\")\n";

pub(super) fn cargo_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, &format!("{MIXED_MODULE}{CARGO_MODULE}"), true);
    for dir in ["consumer-npm/jobs", "consumer-npm/web"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), PNPM_LOCK);
    }
    for dir in ["consumer-rs/crates", "consumer-rs/tools"] {
        harness.write_source(&format!("{dir}/Cargo.toml"), CARGO_MANIFEST);
        harness.write_source(&format!("{dir}/Cargo.lock"), CARGO_LOCK);
    }
    harness
}

pub(super) fn bazel_verb(startup: &[String], verb: &str) -> Vec<String> {
    dx_process::BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        Vec::new(),
        startup.to_vec(),
    )
    .argv(verb)
}

pub(super) fn cargo_call(startup: &[String], offline: bool, repository: &str) -> Vec<String> {
    let mut argv = bazel_verb(startup, "fetch");
    if offline {
        argv.push("--repository_disable_download".to_owned());
    }
    argv.push(format!("--repo=@{repository}"));
    argv
}

fn cargo_update(harness: &Harness, dir: &str, packages: &[&str]) -> Vec<String> {
    let mut argv = vec![fake_pinned("cargo"), "update".to_owned()];
    for package in packages {
        argv.extend(["-p".to_owned(), (*package).to_owned()]);
    }
    argv.extend([
        "--manifest-path".to_owned(),
        format!("{}/Cargo.toml", harness.workspace.join(dir).display()),
    ]);
    argv
}

fn cargo_update_env() -> Vec<(String, String)> {
    let cache = dx_process::rc::user_cache_dir(&|var| std::env::var(var).ok()).expect("cache");
    let home = cache.join("dx").join("update").join("cargo").join("home");
    let mut env = vec![
        ("CARGO_HOME".to_owned(), home.to_string_lossy().into_owned()),
        ("RUSTC".to_owned(), fake_pinned("rustc")),
        (
            "CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS".to_owned(),
            "fallback".to_owned(),
        ),
    ];
    env.extend(
        dx_exec_core::common::windows_env()
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
    );
    env
}

fn cargo_bytes(harness: &Harness) -> Vec<Vec<u8>> {
    CARGO_FILES
        .iter()
        .map(|rel| read_bytes(harness, rel))
        .collect()
}

#[test]
fn consumer_mixed_check_runs_uv_npm_and_cargo_each_their_own_way() {
    let harness = cargo_harness("cargo-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("crates lockfile current (consumer-rs/crates/Cargo.lock)"),
        "{out}"
    );
    assert!(
        out.contains("web lockfile current (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 5, "{launches:?}");
    assert_eq!(launches[1].argv, uv_call(true, "apps/frontend"));
    assert!(launches[1].hermetic);
    assert_eq!(
        launches[0],
        Launch {
            argv: cargo_call(&[], false, "crates"),
            cwd: harness.workspace.clone(),
            env: Vec::new(),
            hermetic: false,
        }
    );
    assert_eq!(launches[2].argv, npm_check(&harness, "consumer-npm/jobs"));
    assert_eq!(launches[2].env, npm_env());
    assert_eq!(
        launches[3],
        Launch {
            argv: cargo_call(&[], false, "tool_crates"),
            cwd: harness.workspace.clone(),
            env: Vec::new(),
            hermetic: false,
        }
    );
    assert_eq!(launches[4].argv, npm_check(&harness, "consumer-npm/web"));
}

#[test]
fn consumer_cargo_apply_updates_one_set_and_leaves_the_others() {
    let harness = cargo_harness("cargo-apply");
    let others = [
        "consumer-rs/tools/Cargo.lock",
        "consumer-npm/web/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ];
    let before: Vec<Vec<u8>> = others.iter().map(|rel| read_bytes(&harness, rel)).collect();
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "crates"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("updated crates (consumer-rs/crates/Cargo.lock)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: cargo_update(&harness, "consumer-rs/crates", &[]),
            cwd: harness.workspace.clone(),
            env: cargo_update_env(),
            hermetic: true,
        }]
    );
    let after: Vec<Vec<u8>> = others.iter().map(|rel| read_bytes(&harness, rel)).collect();
    assert_eq!(before, after);
}

#[test]
fn consumer_cargo_apply_package_updates_one_crate() {
    let harness = cargo_harness("cargo-apply-package");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "crates:serde"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("updated crates:serde (consumer-rs/crates/Cargo.lock)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: cargo_update(&harness, "consumer-rs/crates", &["serde"]),
            cwd: harness.workspace,
            env: cargo_update_env(),
            hermetic: true,
        }]
    );
}

#[test]
fn consumer_cargo_package_and_full_sets_in_one_run() {
    let harness = cargo_harness("cargo-package-and-full");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &["update", "--apply", "crates:serde", "tool_crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 2);
    assert_eq!(
        launches[0].argv,
        cargo_update(&harness, "consumer-rs/crates", &["serde"])
    );
    assert_eq!(launches[0].env, cargo_update_env());
    assert_eq!(
        launches[1].argv,
        cargo_update(&harness, "consumer-rs/tools", &[])
    );
    assert_eq!(launches[1].env, cargo_update_env());
}

#[test]
fn consumer_cargo_package_failure_stays_with_its_own_set() {
    let harness = cargo_harness("cargo-package-fail");
    let runner = ScriptRunner::new(&[("consumer-cargo:crates", Some(1i32))]);
    let (code, out, err) = run_with(
        &["update", "--apply", "crates:serde", "tool_crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("updater exited 1"), "{err}");
    assert!(out.contains("updated tool_crates"), "{out}");
    assert_eq!(runner.calls.borrow().len(), 2);
}

#[test]
fn consumer_cargo_failure_stays_with_its_own_set() {
    let harness = cargo_harness("cargo-fail");
    let runner = ScriptRunner::new(&[("consumer-cargo:tool_crates", Some(1i32))]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("failed to check tool_crates: updater exited 1"),
        "{err}"
    );
    assert!(!out.contains("tool_crates lockfile current"), "{out}");
    assert!(out.contains("crates lockfile current"), "{out}");
    assert!(out.contains("web lockfile current"), "{out}");
    assert_eq!(runner.calls.borrow().len(), 5);
}

#[test]
fn consumer_cargo_refusals_never_launch_bazel() {
    let harness = cargo_harness("cargo-refuse");
    let before = cargo_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(
        &["update", "--apply", "--frozen", "crates"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    let (code_14, _, err_14) = run_with(
        &["update", "--apply", "--offline", "crates"],
        &runner,
        &harness,
    );
    assert_eq!(code_14, 1i32, "{err_14}");
    assert!(err_14.contains("offline_required"), "{err_14}");
    let (code_13, out, err_13) = run_with(&["update", "crates:serde"], &runner, &harness);
    assert_eq!(code_13, 1i32, "{out}{err_13}");
    assert!(err_13.contains("update_set_unsupported"), "{err_13}");
    assert!(
        err_13.contains("select the set without a package"),
        "{err_13}"
    );
    let (code_12, _, err_12) = run_with(
        &["update", "--apply", "--frozen", "crates:serde"],
        &runner,
        &harness,
    );
    assert_eq!(code_12, 1i32, "{err_12}");
    assert!(err_12.contains("frozen_locked"), "{err_12}");
    let (code_11, _, err_11) = run_with(
        &["update", "--apply", "--offline", "crates:serde"],
        &runner,
        &harness,
    );
    assert_eq!(code_11, 1i32, "{err_11}");
    assert!(err_11.contains("offline_required"), "{err_11}");
    assert!(runner.calls.borrow().is_empty());
    assert_eq!(cargo_bytes(&harness), before);
}

#[test]
fn consumer_cargo_offline_check_disables_downloads() {
    let harness = cargo_harness("cargo-offline");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--offline",
            "--bazel-startup-option=--output_base=/tmp/cargo-ob",
            "crates",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![cargo_call(
            &["--output_base=/tmp/cargo-ob".to_owned()],
            true,
            "crates"
        )]
    );
}

#[test]
fn consumer_bazel_check_that_writes_fails_and_is_restored() {
    let harness = cargo_harness("cargo-guard");
    let before = cargo_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    runner.writes.borrow_mut().push((
        harness.workspace.join("consumer-rs/crates/Cargo.lock"),
        b"rewritten\n".to_vec(),
    ));
    let (code, out, err) = run_with(&["update", "crates"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        dx_testing::cli::stderr_diagnostics(&err),
        [
            (
                "check_wrote",
                "failed to check crates: consumer-rs/crates/Cargo.lock (restored); refresh Cargo.lock with `dx update <set> --apply` instead"
            ),
            (
                "update_recovery",
                "recovery: rerun `dx update crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back"
            )
        ],
        "{err}"
    );
    assert!(!out.contains("crates lockfile current"), "{out}");
    assert_eq!(cargo_bytes(&harness), before);
    let runner_3 = ScriptRunner::new(&[]);
    runner_3.writes.borrow_mut().push((
        harness.workspace.join("consumer-npm/web/pnpm-lock.yaml"),
        b"rewritten\n".to_vec(),
    ));
    let (code_8, out_3, err_8) = run_with(&["update", "web"], &runner_3, &harness);
    assert_eq!(code_8, 1i32, "{out_3}{err_8}");
    assert_eq!(
        dx_testing::cli::stderr_diagnostics(&err_8),
        [
            (
                "check_wrote",
                "failed to check web: consumer-npm/web/pnpm-lock.yaml (restored)"
            ),
            (
                "update_recovery",
                "recovery: rerun `dx update web` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back"
            )
        ],
        "{err_8}"
    );
    assert!(!err_8.contains("crate.from_cargo"), "{err_8}");
    assert_eq!(
        read_bytes(&harness, "consumer-npm/web/pnpm-lock.yaml"),
        PNPM_LOCK.as_bytes()
    );
}

#[test]
fn consumer_cargo_wrong_manifest_name_exits_two() {
    let harness = consumer_harness(
        "cargo-manifest",
        "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:cargo.toml\")\n",
        true,
    );
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 2i32, "{err}");
    assert!(err.contains("must be named Cargo.toml"), "{err}");
    assert!(runner.calls.borrow().is_empty());
}
