use super::nested_crate;
use crate::Env;
use crate::api_compat::{ApiCheckMode, Baseline};
use crate::crates::CratesError;
use crate::crates::api_check::{crates_api_report, semver_changes};
use crate::crates::manifest_name;
use crate::crates::vendor::crates_package_paths;
use crate::stage::resolve_runfile;
use crate::test_support::{fake_env, runfiles_env, scratch_dir, stub_tool};
use std::env;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::PathBuf;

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
    dx_test_scratch::init_main(&repo, &repo);
    dx_test_scratch::commit_all(&repo, &repo, "x");
    dx_test_scratch::tag(&repo, &repo, "v1.2.0");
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
    let tool = resolve_runfile(&runfiles_env(&[]), &pinned).expect("pinned tool");
    let cargo_checked = resolve_runfile(&runfiles_env(&[]), &cargo).expect("cargo");
    let rustc = resolve_runfile(
        &runfiles_env(&[]),
        &env::var("DX_TEST_RUSTC").expect("rustc"),
    )
    .expect("rustc");
    let rustdoc = resolve_runfile(
        &runfiles_env(&[]),
        &env::var("DX_TEST_RUSTDOC").expect("rustdoc"),
    )
    .expect("rustdoc");
    let mut dirs: Vec<PathBuf> = Vec::new();
    for bin in [&cargo_checked, &rustc, &rustdoc] {
        let dir = bin.parent().expect("tool dir").to_path_buf();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if let Some(old) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&old));
    }
    let path = env::join_paths(dirs).expect("PATH");
    let path_owned = path.to_str().expect("PATH is UTF-8").to_owned();
    let scratch = scratch_dir();
    let repo = scratch.path().join("repo");
    let manifest = "[package]\nname = \"pkg\"\nversion = \"1.2.0\"\nedition = \"2021\"\n";
    let _unused3 = dx_testing::write_at(&repo, &format!("pkg/{}", manifest_name()), manifest);
    let _unused2 = dx_testing::write_at(&repo, "pkg/src/lib.rs", "pub fn hello() {}\n");
    dx_test_scratch::init_main(&repo, &repo);
    dx_test_scratch::commit_all(&repo, &repo, "x");
    dx_test_scratch::tag(&repo, &repo, "v1.2.0");
    let current = scratch.path().join("in/pkg");
    let files = vec![
        dx_testing::write_at(&current, manifest_name(), manifest),
        dx_testing::write_at(&current, "src/lib.rs", "\n"),
    ];
    let mapped = crates_package_paths(&files).expect("paths");
    let repo_dir = repo.display().to_string();
    let cargo_home = scratch.path().join("cargo-home").display().to_string();
    let cargo_owned = cargo_checked.display().to_string();
    let rustc_owned = rustc.display().to_string();
    let rustdoc_owned = rustdoc.display().to_string();
    let env = Env::from([
        ("BUILD_WORKSPACE_DIRECTORY", repo_dir.as_str()),
        ("PATH", path_owned.as_str()),
        ("CARGO", cargo_owned.as_str()),
        ("RUSTC", rustc_owned.as_str()),
        ("RUSTDOC", rustdoc_owned.as_str()),
        ("CARGO_HOME", cargo_home.as_str()),
        ("CARGO_NET_OFFLINE", "true"),
    ]);
    let run = |version: &str| {
        crates_api_report(
            &env,
            Some(&tool),
            &[],
            &mapped,
            ("pkg", version),
            (ApiCheckMode::Fail, Baseline::Git),
            "pkg",
        )
    };
    let refused = run("1.2.1").expect_err("patch bump refused");
    assert!(matches!(refused, CratesError::ApiCheck(_)));
    assert!(refused.to_string().contains("1.2.0 -> 1.2.1"), "{refused}");
    run("2.0.0").expect("expected success");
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
