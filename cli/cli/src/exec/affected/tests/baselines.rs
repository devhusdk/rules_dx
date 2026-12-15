use super::super::baselines::{Baselines, publishes};
use dx_plan::args;
use dx_plan::resolve::{BaselineStore as _, LocalBaselineStore};
use dx_testing::cli;

fn store(root: &std::path::Path, bazel: &[&str]) -> Baselines {
    let mut words = vec!["test", "--affected", "--"];
    words.extend(bazel);
    Baselines::new(root, &args::parse(&cli::strings(&words)).expect("parses"))
}

#[test]
fn the_local_baseline_wins_and_a_broken_remote_only_matters_on_a_miss() {
    let dir = dx_test_scratch::tempdir("dx-baselines-");
    let root = dir.path();
    let broken = store(root, &["--remote_cache=unix:///cache.sock"]);
    let rejected = broken
        .save("key", b"green")
        .expect_err("remote setting is rejected");
    assert!(
        rejected.message().starts_with("remote baseline: "),
        "{}",
        rejected.message()
    );
    assert_eq!(
        LocalBaselineStore::new(root).load("key").expect("local"),
        Some(b"green".to_vec())
    );
    assert_eq!(
        broken.load("key").expect("local hit"),
        Some(b"green".to_vec())
    );
    let error = broken.load("other").expect_err("miss asks the remote");
    assert!(
        error.message().starts_with("remote baseline: "),
        "{}",
        error.message()
    );
}

#[test]
fn a_read_only_or_absent_remote_saves_locally_only() {
    let dir = dx_test_scratch::tempdir("dx-baselines-");
    let root = dir.path();
    let read_only = store(
        root,
        &[
            "--remote_cache=grpc://127.0.0.1:9",
            "--noremote_upload_local_results",
        ],
    );
    read_only
        .save("key", b"green")
        .expect("read-only skips the upload");
    let absent = store(root, &[]);
    assert_eq!(absent.load("key").expect("local"), Some(b"green".to_vec()));
    assert_eq!(absent.load("other").expect("no remote"), None);
}

#[test]
fn only_an_explicit_false_stops_the_remote_publish() {
    let with = |value: Option<&'static str>| publishes(&|_| value.map(str::to_owned));
    assert!(with(None));
    assert!(with(Some("true")));
    assert!(with(Some("")));
    assert!(!with(Some("false")));
    assert!(!with(Some(" false ")));
}

#[test]
fn one_run_keys_every_remote_baseline_by_the_module_and_bazel_version_it_started_with() {
    let dir = dx_test_scratch::tempdir("dx-baselines-");
    let root = dir.path();
    dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"first\")\n").expect("module");
    dx_test_scratch::write(root, ".bazelversion", "8.0.0\n").expect("version");
    let run = store(root, &[]);
    let started = run.key("key");
    dx_test_scratch::write(root, "MODULE.bazel", "module(name = \"second\")\n").expect("module");
    dx_test_scratch::write(root, ".bazelversion", "9.0.0\n").expect("version");
    assert_eq!(run.key("key"), started);
    assert_ne!(store(root, &[]).key("key"), started);
}
