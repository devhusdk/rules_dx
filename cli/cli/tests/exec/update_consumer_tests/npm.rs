use super::harness::consumer_harness;
use super::harness::read_bytes;
use super::harness::run_with;
use super::harness::uv_call;
use crate::test_support::Harness;
use crate::update_live::Launch;
use crate::update_live::ScriptRunner;
use dx_plan::plan;
use std::fs;

pub(super) const MIXED_MODULE: &str = "uv = use_extension(\"@rules_py//uv:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"deps\", pyproject = \"//apps/frontend:pyproject.toml\", lock = \"//apps/frontend:uv.lock\")\nnpm = use_extension(\"@aspect_rules_js//npm:extensions.bzl\", \"npm\")\nnpm.npm_translate_lock(name = \"jobs\", pnpm_lock = \"//consumer-npm/jobs:pnpm-lock.yaml\")\nnpm.npm_translate_lock(name = \"web\", pnpm_lock = \"//consumer-npm/web:pnpm-lock.yaml\")\n";
pub(super) const PACKAGE_JSON: &str = "{\n  \"name\": \"app\",\n  \"version\": \"1.0.0\"\n}\n";
pub(super) const PNPM_LOCK: &str = "lockfileVersion: '9.0'\n\nimporters:\n\n  .: {}\n";

fn mixed_harness(name: &str) -> Harness {
    let harness = consumer_harness(name, MIXED_MODULE, true);
    for dir in ["consumer-npm/jobs", "consumer-npm/web"] {
        harness.write_source(&format!("{dir}/package.json"), PACKAGE_JSON);
        harness.write_source(&format!("{dir}/pnpm-lock.yaml"), PNPM_LOCK);
    }
    harness
}

pub(super) fn npm_env() -> Vec<(String, String)> {
    let null = dx_test_scratch::null_device();
    vec![
        ("npm_config_globalconfig".to_owned(), null.to_owned()),
        ("npm_config_userconfig".to_owned(), null.to_owned()),
    ]
}

fn npm_call(
    harness: &Harness,
    startup: &[String],
    offline: bool,
    dir: &str,
    command: &[&str],
) -> Vec<String> {
    let mut argv = dx_process::BazelHead::new(
        vec!["--config=dx_build_dev".to_owned()],
        plan::shared_settings("run"),
        startup.to_vec(),
    )
    .argv("run");
    if offline {
        argv.push("--repository_disable_download".to_owned());
    }
    for word in ["@pnpm//:pnpm", "--", "--dir"] {
        argv.push(word.to_owned());
    }
    argv.push(harness.workspace.join(dir).to_string_lossy().into_owned());
    argv.extend(command.iter().map(|word| (*word).to_owned()));
    argv
}

pub(super) fn npm_check(harness: &Harness, dir: &str) -> Vec<String> {
    npm_call(
        harness,
        &[],
        false,
        dir,
        &["install", "--lockfile-only", "--frozen-lockfile"],
    )
}

#[test]
fn consumer_mixed_check_runs_uv_hermetic_and_npm_through_bazel() {
    let harness = mixed_harness("mixed-check");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("jobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)"),
        "{out}"
    );
    assert!(
        out.contains("web lockfile current (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    let launches = runner.launches.borrow();
    assert_eq!(launches.len(), 3);
    assert_eq!(launches[0].argv, uv_call(true, "apps/frontend"));
    assert!(launches[0].hermetic);
    assert_eq!(
        launches[1..],
        [
            Launch {
                argv: npm_check(&harness, "consumer-npm/jobs"),
                cwd: harness.workspace.clone(),
                env: npm_env(),
                hermetic: false,
            },
            Launch {
                argv: npm_check(&harness, "consumer-npm/web"),
                cwd: harness.workspace.clone(),
                env: npm_env(),
                hermetic: false,
            },
        ]
    );
    drop(launches);
    for rel in [
        "consumer-npm/jobs/pnpm-lock.yaml",
        "consumer-npm/web/pnpm-lock.yaml",
    ] {
        assert_eq!(read_bytes(&harness, rel), PNPM_LOCK.as_bytes(), "{rel}");
    }
    assert!(
        !harness
            .workspace
            .join("consumer-npm/web/node_modules")
            .exists()
    );
}

#[test]
fn consumer_npm_apply_runs_one_set_and_leaves_the_others() {
    let harness = mixed_harness("npm-apply");
    let before: Vec<Vec<u8>> = [
        "consumer-npm/jobs/package.json",
        "consumer-npm/jobs/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ]
    .iter()
    .map(|rel| read_bytes(&harness, rel))
    .collect();
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "web"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert!(
        out.contains("updated web (consumer-npm/web/pnpm-lock.yaml)"),
        "{out}"
    );
    assert_eq!(
        *runner.launches.borrow(),
        vec![Launch {
            argv: npm_call(
                &harness,
                &[],
                false,
                "consumer-npm/web",
                &["install", "--lockfile-only"]
            ),
            cwd: harness.workspace.clone(),
            env: npm_env(),
            hermetic: false,
        }]
    );
    let after: Vec<Vec<u8>> = [
        "consumer-npm/jobs/package.json",
        "consumer-npm/jobs/pnpm-lock.yaml",
        "apps/frontend/uv.lock",
    ]
    .iter()
    .map(|rel| read_bytes(&harness, rel))
    .collect();
    assert_eq!(before, after);
    harness.write_source(
        "consumer-npm/web/package.json",
        "{\n  \"name\": \"app\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"@types/node\": \"^20.0.0\",\n    \"react\": \"^18.0.0\"\n  }\n}\n",
    );
    let runner_4 = ScriptRunner::new(&[]);
    let (code_20, out_4, err_20) = run_with(
        &["update", "--apply", "web:@types/node", "web:react"],
        &runner_4,
        &harness,
    );
    assert_eq!(code_20, 0i32, "{out_4}{err_20}");
    assert!(
        out_4.contains("updated web:@types/node, web:react (consumer-npm/web/pnpm-lock.yaml)"),
        "{out_4}"
    );
    assert_eq!(
        *runner_4.calls.borrow(),
        vec![npm_call(
            &harness,
            &[],
            false,
            "consumer-npm/web",
            &["update", "@types/node", "react", "--lockfile-only"]
        )]
    );
}

#[test]
fn consumer_npm_startup_options_and_offline_check_reach_the_bazel_run() {
    let harness = mixed_harness("npm-startup");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(
        &[
            "update",
            "--offline",
            "--bazel-startup-option=--output_base=/tmp/npm-ob",
            "web",
        ],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![npm_call(
            &harness,
            &["--output_base=/tmp/npm-ob".to_owned()],
            true,
            "consumer-npm/web",
            &[
                "install",
                "--lockfile-only",
                "--frozen-lockfile",
                "--offline"
            ]
        )]
    );
}

#[test]
fn consumer_npm_failures_stay_with_their_own_set() {
    let harness = mixed_harness("npm-fail");
    let runner = ScriptRunner::new(&[("consumer-npm:web", Some(1i32))]);
    let (code, out, err) = run_with(&["update"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(
        err.contains("failed to check web: updater exited 1"),
        "{err}"
    );
    assert!(!out.contains("web lockfile current"), "{out}");
    assert!(
        out.contains("jobs lockfile current (consumer-npm/jobs/pnpm-lock.yaml)"),
        "{out}"
    );
    assert!(
        out.contains("deps-frontend lockfile current (apps/frontend/uv.lock)"),
        "{out}"
    );
    assert_eq!(runner.calls.borrow().len(), 3);
}

#[test]
fn consumer_npm_refusals_never_launch_pnpm() {
    let harness = mixed_harness("npm-refuse");
    let runner = ScriptRunner::new(&[]);
    let (code, _, err) = run_with(&["update", "--apply", "--frozen", "web"], &runner, &harness);
    assert_eq!(code, 1i32, "{err}");
    assert!(err.contains("frozen_locked"), "{err}");
    let (code_19, _, err_19) = run_with(
        &["update", "--apply", "--offline", "web"],
        &runner,
        &harness,
    );
    assert_eq!(code_19, 1i32, "{err_19}");
    assert!(err_19.contains("offline_required"), "{err_19}");
    let (code_18, _, err_18) = run_with(&["update", "web:react"], &runner, &harness);
    assert_eq!(code_18, 1i32, "{err_18}");
    assert!(err_18.contains("update_set_unsupported"), "{err_18}");
    let (code_17, _, err_17) = run_with(&["update", "--apply", "web:React"], &runner, &harness);
    assert_eq!(code_17, 2i32, "{err_17}");
    assert!(
        err_17.contains("invalid package \"React\" for set web"),
        "{err_17}"
    );
    assert!(runner.calls.borrow().is_empty());
    fs::remove_file(harness.workspace.join("consumer-npm/web/pnpm-lock.yaml")).expect("drop lock");
    let (code_16, out, err_16) = run_with(&["update"], &runner, &harness);
    assert_eq!(code_16, 1i32, "{out}{err_16}");
    assert!(
        err_16.contains("consumer-npm/web/pnpm-lock.yaml"),
        "{err_16}"
    );
    assert!(err_16.contains("is missing"), "{err_16}");
    assert_eq!(
        *runner.calls.borrow(),
        vec![
            uv_call(true, "apps/frontend"),
            npm_check(&harness, "consumer-npm/jobs")
        ]
    );
}

#[test]
fn consumer_npm_parent_pnpm_workspace_is_unsupported() {
    let harness = mixed_harness("npm-parent");
    harness.write_source("consumer-npm/pnpm-workspace.yaml", "packages: [\"*\"]\n");
    let runner = ScriptRunner::new(&[]);
    let (code, out, err) = run_with(&["update", "--apply", "web"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert!(err.contains("update_set_unsupported"), "{err}");
    assert!(
        err.contains("consumer-npm/pnpm-workspace.yaml makes pnpm write the parent workspace lock"),
        "{err}"
    );
    assert!(runner.calls.borrow().is_empty());
}
