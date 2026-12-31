use super::harness::Outcomes;
use super::harness::consumer_harness;
use super::harness::outcomes;
use super::harness::read_bytes;
use super::harness::rewrite_lock;
use super::harness::run_with;
use super::harness::set_outcomes;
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
        ("NODE_USE_SYSTEM_CA".to_owned(), "1".to_owned()),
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
    for word in [
        "@rules_dx//javascript/private/tools/pnpm:pnpm",
        "--",
        "--node_options=--use-system-ca",
        "--dir",
    ] {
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
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_current", "deps-frontend"),
            ("update_set_current", "jobs"),
            ("update_set_current", "web"),
        ])
    );
    let launches = runner.launches.borrow();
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
    rewrite_lock(&runner, &harness, "consumer-npm/web/pnpm-lock.yaml");
    let (code, out, err) = run_with(
        &["update", "--apply", "web", "--output=json"],
        &runner,
        &harness,
    );
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[("update_set_success", "web")])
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
    rewrite_lock(&runner_4, &harness, "consumer-npm/web/pnpm-lock.yaml");
    let (code_20, out_4, err_20) = run_with(
        &[
            "update",
            "--apply",
            "web:@types/node",
            "web:react",
            "--output=json",
        ],
        &runner_4,
        &harness,
    );
    assert_eq!(code_20, 0i32, "{out_4}{err_20}");
    assert_eq!(
        set_outcomes(&out_4),
        outcomes(&[("update_set_success", "web")])
    );
    assert_eq!(
        *runner_4.calls.borrow(),
        vec![npm_call(
            &harness,
            &[],
            false,
            "consumer-npm/web",
            &[
                "update",
                "@types/node",
                "react",
                "--lockfile-only",
                "--no-save"
            ]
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
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_current", "deps-frontend"),
            ("update_set_current", "jobs"),
            ("update_failed", "web"),
            ("update_recovery", "web"),
        ])
    );
    assert_eq!(
        *runner.calls.borrow(),
        vec![
            uv_call(true, "apps/frontend"),
            npm_check(&harness, "consumer-npm/jobs"),
            npm_check(&harness, "consumer-npm/web"),
        ]
    );
}

#[test]
fn consumer_npm_refusals_never_launch_pnpm() {
    let harness = mixed_harness("npm-refuse");
    let runner = ScriptRunner::new(&[]);
    let refused = |code: &str| outcomes(&[(code, "web"), ("update_recovery", "web")]);
    let refusals: [(&[&str], i32, Outcomes); 3] = [
        (
            &["update", "--apply", "--offline", "web"],
            1i32,
            refused("offline_required"),
        ),
        (
            &["update", "web:react"],
            1i32,
            refused("update_set_unsupported"),
        ),
        (
            &["update", "--apply", "web:React"],
            2i32,
            outcomes(&[("invalid_arguments", "")]),
        ),
    ];
    for (argv, want_code, want) in refusals {
        let mut words = argv.to_vec();
        words.push("--output=json");
        let (code, out, err) = run_with(&words, &runner, &harness);
        assert_eq!(code, want_code, "{argv:?}: {out}{err}");
        assert_eq!(set_outcomes(&out), want, "{argv:?}");
    }
    assert!(runner.calls.borrow().is_empty());
    fs::remove_file(harness.workspace.join("consumer-npm/web/pnpm-lock.yaml")).expect("drop lock");
    let (code, out, err) = run_with(&["update", "--output=json"], &runner, &harness);
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_current", "deps-frontend"),
            ("update_set_current", "jobs"),
            ("update_failed", "web"),
            ("update_recovery", "web"),
        ])
    );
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
    let (code, out, err) = run_with(
        &["update", "--apply", "web", "--output=json"],
        &runner,
        &harness,
    );
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(
        set_outcomes(&out),
        outcomes(&[
            ("update_set_unsupported", "web"),
            ("update_recovery", "web"),
        ])
    );
    assert!(runner.calls.borrow().is_empty());
}
