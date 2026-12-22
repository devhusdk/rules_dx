use super::harness::UV_MODULE;
use super::harness::consumer_harness;
use super::harness::outcomes;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::set_outcomes;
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
use dx_error::code::ErrorCode;
use dx_plan::args::help::usage_banner;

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
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            0i32,
            "Running update --check for crates, deps-frontend, jobs, tool_crates, web\ncrates lockfile current (consumer-rs/crates/Cargo.lock)\ndeps-frontend lockfile current (apps/frontend/uv.lock)\njobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)\ntool_crates lockfile current (consumer-rs/tools/Cargo.lock)\nweb lockfile current (consumer-npm/web/pnpm-lock.yaml)\ndx update: 5 current\n",
            ""
        )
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
fn consumer_update_reports_a_broken_cargo_manifest_and_runs_the_other_sets() {
    for (argv, done) in [
        (["update", "--output=json"].as_slice(), "update_set_current"),
        (
            ["update", "--apply", "--output=json"].as_slice(),
            "update_set_success",
        ),
    ] {
        let harness = cargo_harness("cargo-broken-manifest");
        harness.write_source("consumer-rs/crates/Cargo.toml", "[workspace\n");
        let runner = ScriptRunner::new(&[]);
        let (code, out, err) = run_with(argv, &runner, &harness);
        assert_eq!(code, 1i32, "{argv:?}: {out}{err}");
        assert_eq!(
            set_outcomes(&out),
            outcomes(&[
                ("update_failed", "crates"),
                (done, "deps-frontend"),
                (done, "jobs"),
                (done, "tool_crates"),
                (done, "web"),
                ("update_recovery", "crates"),
            ]),
            "{argv:?}: {out}"
        );
        assert!(
            out.contains("consumer-rs/crates/Cargo.toml"),
            "{argv:?}: {out}"
        );
        let (web_code, web_out, web_err) =
            run_with(&["update", "--output=json", "web"], &runner, &harness);
        assert_eq!(web_code, 0i32, "{web_out}{web_err}");
        assert_eq!(
            set_outcomes(&web_out),
            outcomes(&[("update_set_current", "web")])
        );
    }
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
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            0i32,
            "Running update for crates\nupdated crates (consumer-rs/crates/Cargo.lock)\ndx update: 1 updated\n",
            ""
        )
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
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            0i32,
            "Running update for crates:serde\nupdated crates:serde (consumer-rs/crates/Cargo.lock)\ndx update: 1 updated\n",
            ""
        )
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
    runner.writes.borrow_mut().push((
        harness.workspace.join("consumer-rs/tools/Cargo.lock"),
        b"refreshed\n".to_vec(),
    ));
    let (code, out, err) = run_with(
        &["update", "--apply", "crates:serde", "tool_crates"],
        &runner,
        &harness,
    );
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1i32,
            "Running update for crates:serde, tool_crates\nupdated tool_crates (consumer-rs/tools/Cargo.lock)\ndx update: 1 updated, 1 failed\n",
            "dx: update_failed: failed to update crates: `cargo update` exited 1\ndx: update_recovery: recovery: rerun `dx update --apply crates:serde` for 1 not-updated set(s) (1 succeeded, 1 failed); retry is idempotent; to discard kept successes run `git checkout -- consumer-rs/tools/Cargo.lock`\n"
        )
    );
    assert_eq!(runner.calls.borrow().len(), 2);
}

#[test]
fn consumer_cargo_failure_stays_with_its_own_set() {
    let harness = cargo_harness("cargo-fail");
    let runner = ScriptRunner::new(&[("consumer-cargo:tool_crates", Some(1i32))]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1i32,
            "Running update --check for crates, deps-frontend, jobs, tool_crates, web\ncrates lockfile current (consumer-rs/crates/Cargo.lock)\ndeps-frontend lockfile current (apps/frontend/uv.lock)\njobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)\nweb lockfile current (consumer-npm/web/pnpm-lock.yaml)\ndx update: 4 current, 1 failed\n",
            "dx: update_failed: failed to check tool_crates: `bazel fetch` exited 1; if the lock is stale, refresh it with `dx update --apply tool_crates`\ndx: update_recovery: recovery: rerun `dx update tool_crates` for 1 not-updated set(s) (4 succeeded, 1 failed); retry is idempotent; nothing to roll back\n"
        )
    );
    assert_eq!(runner.calls.borrow().len(), 5);
}

#[test]
fn consumer_cargo_refusals_never_launch_bazel() {
    let harness = cargo_harness("cargo-refuse");
    let before = cargo_bytes(&harness);
    let runner = ScriptRunner::new(&[]);
    let refused = [
        vec!["update", "--apply", "--frozen", "crates"],
        vec!["update", "--apply", "--offline", "crates"],
        vec!["update", "crates:serde"],
        vec!["update", "--apply", "--frozen", "crates:serde"],
        vec!["update", "--apply", "--offline", "crates:serde"],
    ]
    .map(|args| run_with(&args, &runner, &harness));
    assert_eq!(
        refused,
        [
            (
                1i32,
                "Running update for crates (frozen, no resolution changes)\ndx update: 1 failed\n".to_owned(),
                "dx: frozen_locked: failed to update crates: cannot change crates resolution while frozen (re-run without --frozen to allow resolver changes)\ndx: update_recovery: recovery: rerun `dx update --apply crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n".to_owned()
            ),
            (
                1i32,
                "Running update for crates (offline, cache-only)\ndx update: 1 failed\n".to_owned(),
                "dx: offline_required: failed to update crates: cannot update crates without network (re-run without --offline once connected)\ndx: update_recovery: recovery: rerun `dx update --apply crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n".to_owned()
            ),
            (
                1i32,
                "Running update --check for crates:serde\ndx update: 1 unsupported\n".to_owned(),
                "dx: update_set_unsupported: cannot check crates: unsupported selective update for crates: the crate extension checks the whole lock file; select the set without a package\ndx: update_recovery: recovery: rerun `dx update crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n".to_owned()
            ),
            (
                1i32,
                "Running update for crates:serde (frozen, no resolution changes)\ndx update: 1 failed\n".to_owned(),
                "dx: frozen_locked: failed to update crates: cannot change crates resolution while frozen (re-run without --frozen to allow resolver changes)\ndx: update_recovery: recovery: rerun `dx update --apply crates:serde` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n".to_owned()
            ),
            (
                1i32,
                "Running update for crates:serde (offline, cache-only)\ndx update: 1 failed\n".to_owned(),
                "dx: offline_required: failed to update crates: cannot update crates without network (re-run without --offline once connected)\ndx: update_recovery: recovery: rerun `dx update --apply crates:serde` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n".to_owned()
            ),
        ]
    );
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
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (
            1i32,
            "Running update --check for crates\ndx update: 1 failed\n",
            "dx: check_wrote: failed to check crates: consumer-rs/crates/Cargo.lock (restored); refresh Cargo.lock with `dx update --apply crates` instead\ndx: update_recovery: recovery: rerun `dx update crates` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n"
        )
    );
    assert_eq!(cargo_bytes(&harness), before);
    let runner_3 = ScriptRunner::new(&[]);
    runner_3.writes.borrow_mut().push((
        harness.workspace.join("consumer-npm/web/pnpm-lock.yaml"),
        b"rewritten\n".to_vec(),
    ));
    let (code_8, out_3, err_8) = run_with(&["update", "web"], &runner_3, &harness);
    assert_eq!(
        (code_8, out_3.as_str(), err_8.as_str()),
        (
            1i32,
            "Running update --check for web\ndx update: 1 failed\n",
            "dx: check_wrote: failed to check web: consumer-npm/web/pnpm-lock.yaml (restored)\ndx: update_recovery: recovery: rerun `dx update web` for 1 not-updated set(s) (0 succeeded, 1 failed); retry is idempotent; nothing to roll back\n"
        )
    );
    assert_eq!(
        read_bytes(&harness, "consumer-npm/web/pnpm-lock.yaml"),
        PNPM_LOCK.as_bytes()
    );
}

#[test]
fn module_config_errors_skip_the_usage_banner_that_selector_errors_print() {
    let wrong_manifest = "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:cargo.toml\")\n";
    let cases = [
        (
            "cargo-manifest",
            wrong_manifest,
            "update",
            format!(
                "dx: invalid_config: invalid MODULE.bazel: dependency set \"crates\" manifest \"rs/cargo.toml\" must be named Cargo.toml for ecosystem cargo\n{}\n",
                ErrorCode::InvalidConfig.next()
            ),
        ),
        (
            "unknown-selector",
            UV_MODULE,
            "nope",
            format!(
                "dx: unknown dependency set or scope \"nope\"; expected deps-frontend, deps-worker, set:package, or a workspace path\n{}\n",
                usage_banner()
            ),
        ),
    ];
    for (name, module, selector, stderr) in cases {
        let harness = consumer_harness(name, module, true);
        let runner = ScriptRunner::new(&[]);
        let args: &[&str] = if selector == "update" {
            &["update"]
        } else {
            &["update", selector]
        };
        let (code, out, err) = run_with(args, &runner, &harness);
        assert_eq!(
            (code, out.as_str(), err.as_str()),
            (2i32, "", stderr.as_str()),
            "{name}"
        );
        assert!(runner.calls.borrow().is_empty(), "{name}");
    }
}
