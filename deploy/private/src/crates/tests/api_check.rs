use super::nested_crate;
use crate::api_compat::{ApiCheckMode, Baseline, Outcome};
use crate::crates::CratesError;
use crate::crates::api_check::{crates_api_check, crates_api_report, semver_changes};
use crate::crates::cargo::{Cargo, cargo_toolchain_env};
use crate::crates::manifest_name;
use crate::crates::vendor::crates_package_paths;
use crate::run::DeployRun;
use crate::test_support::{fake_env, runfiles_env, scratch_dir, stub_tool};
use std::env;
use std::fs;
use std::io;
use std::io::Write as _;

#[test]
fn api_check_fails_on_breaking_change_unless_major() {
    let scratch = scratch_dir();
    let repo = scratch.path().join("repo");
    fs::create_dir_all(&repo).expect("repo dir");
    let _unused6 = dx_testing::write_at(
        &repo,
        &format!("pkg/{}", manifest_name()),
        "[package]\nname = \"pkg\"\n",
    );
    let _unused5 = dx_testing::write_at(&repo, "pkg/src/lib.rs", "pub fn hello() {}\n");
    dx_test_git::init_main(&repo, &repo);
    dx_test_git::commit_all(&repo, &repo, "x");
    dx_test_git::tag(&repo, &repo, "v1.2.0");
    let files = nested_crate(&scratch.path().join("in/pkg"));
    let mapped = crates_package_paths(&files).expect("paths");
    let args_log = scratch.path().join("args");
    let exported = scratch.path().join("exported");
    let fake = stub_tool(scratch.path(), "semver-checks");
    let repo_dir = repo.display().to_string();
    let run_in = |dir: &str, version: &str, mode: ApiCheckMode| {
        let env = fake_env(&[("BUILD_WORKSPACE_DIRECTORY", Some(&repo_dir))]);
        crates_api_report(
            &env,
            Some(&fake),
            &[],
            &mapped,
            ("pkg", version),
            (mode, Baseline::Git),
            dir,
        )
    };
    let run = |version: &str, mode: ApiCheckMode| run_in("pkg", version, mode);
    let refused = run("1.2.1", ApiCheckMode::Fail).expect_err("patch bump refused");
    assert!(matches!(refused, CratesError::ApiCheck(_)));
    assert!(refused.to_string().contains("1.2.0 -> 1.2.1"), "{refused}");
    let logged = fs::read_to_string(&args_log).expect("args");
    assert!(logged.contains("--baseline-root"), "{logged}");
    assert!(!logged.contains("--baseline-rev"), "{logged}");
    assert_eq!(
        fs::read_to_string(&exported).expect("exported manifest"),
        "[package]\nname = \"pkg\"\n"
    );
    run("2.0.0", ApiCheckMode::Fail).expect("expected success");
    run("1.2.1", ApiCheckMode::Warn).expect("expected success");
    fs::remove_file(&args_log).expect("clear log");
    run("1.2.1", ApiCheckMode::Off).expect("expected success");
    assert!(!args_log.exists(), "off must not run the tool");
    run_in("moved", "2.0.0", ApiCheckMode::Fail).expect("expected success");
    assert!(
        !args_log.exists(),
        "a crate missing at the tag skips the tool"
    );
}

#[test]
fn api_check_with_the_pinned_semver_checks_binary() {
    let pinned = env::var("CARGO_SEMVER_CHECKS").unwrap_or_default();
    let cargo = env::var("DX_TEST_CARGO").unwrap_or_default();
    if pinned.is_empty() || cargo.is_empty() {
        drop(writeln!(
            io::stdout(),
            "skipped: run under Bazel for the pinned cargo-semver-checks and toolchain"
        ));
        return;
    }
    let rloc = |key: &str| env::var(key).expect("toolchain file");
    let scratch = scratch_dir();
    let repo = scratch.path().join("repo");
    let repo_dir = repo.display().to_string();
    let cargo_home = scratch.path().join("cargo-home").display().to_string();
    let run = DeployRun::new(
        runfiles_env(&[
            ("BUILD_WORKSPACE_DIRECTORY", Some(&repo_dir)),
            ("CARGO_HOME", Some(&cargo_home)),
            ("PATH", env::var("PATH").ok().as_deref()),
        ]),
        "crates_deploy",
        scratch.path().join("out"),
    );
    let tool = run.resolve(&pinned).expect("pinned tool");
    let (_, mut toolchain) = cargo_toolchain_env(
        &run,
        &cargo,
        &rloc("DX_TEST_RUSTC"),
        &rloc("DX_TEST_RUSTDOC"),
    )
    .expect("toolchain");
    toolchain.push(("CARGO_NET_OFFLINE".to_owned(), "true".to_owned()));
    let manifest = |version: &str| {
        format!("[package]\nname = \"pkg\"\nversion = \"{version}\"\nedition = \"2021\"\n")
    };
    let library = "pub fn hello() {}\n";
    let _unused3 = dx_testing::write_at(
        &repo,
        &format!("pkg/{}", manifest_name()),
        manifest("1.2.0"),
    );
    let _unused2 = dx_testing::write_at(&repo, "pkg/src/lib.rs", library);
    dx_test_git::init_main(&repo, &repo);
    dx_test_git::commit_all(&repo, &repo, "x");
    dx_test_git::tag(&repo, &repo, "v1.2.0");
    let removed = "function_missing: pub fn removed or renamed";
    for (version, source, changes) in [
        ("1.2.1", library, Some(vec![])),
        ("1.2.1", "\n", Some(vec![removed.to_owned()])),
        ("2.0.0", "\n", Some(vec![])),
        ("1.2.1", "not rust\n", None),
    ] {
        let current = scratch.path().join("in/pkg");
        let files = [
            dx_testing::write_at(&current, manifest_name(), manifest(version)),
            dx_testing::write_at(&current, "src/lib.rs", source),
        ];
        let outcome = crates_api_check(
            &Cargo {
                env: run.env(),
                program: &tool,
                toolchain: &toolchain,
            },
            &crates_package_paths(&files).expect("paths"),
            version,
            "pkg",
            Baseline::Git,
            "pkg",
        )
        .expect("ran");
        match changes {
            Some(changes) => assert_eq!(
                outcome,
                Outcome::Compared {
                    previous: "1.2.0".to_owned(),
                    changes,
                },
                "{version} {source}"
            ),
            None => assert!(
                matches!(outcome, Outcome::ToolFailed { ref lines, .. } if lines.iter().any(|line| line.starts_with("error"))),
                "{outcome:?}"
            ),
        }
    }
}

#[test]
fn semver_changes_lists_failed_lints() {
    let out = "--- failure pub_fn_missing: pub fn removed ---\nnote\n  --- failure enum_variant_added: variant added ---\n";
    assert_eq!(
        semver_changes(out),
        vec![
            "pub_fn_missing: pub fn removed",
            "enum_variant_added: variant added"
        ]
    );
}
