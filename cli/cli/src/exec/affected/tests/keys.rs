use super::super::baseline_key_with;
use dx_plan::args;
use dx_process::rc::{BazelRcPolicy, current, sections};
use dx_testing::cli;
use std::path::Path;

const RC: &str = "\
common:ci --remote_cache=grpcs://cache.example
common:ci --remote_download_toplevel
common:ci --bes_backend=grpcs://cache.example
common:ci --//config:cross_tests
common:ci-pr --noremote_upload_local_results
common:ci-pr --remote_accept_cached
";

fn policy() -> BazelRcPolicy {
    let mut policy = current().clone();
    policy.rc_lines = sections::load_rc(
        &|_| None,
        Path::new("/ws"),
        &|path| (path == Path::new("/ws/.bazelrc")).then(|| RC.to_owned()),
        false,
        &[],
    );
    policy
}

fn key(options: &[&str]) -> String {
    let mut words = vec!["check", "--affected", "--"];
    words.extend(options);
    let invocation = args::parse(&cli::strings(&words)).expect("parses");
    baseline_key_with(&invocation, &policy(), &|_| None)
}

#[test]
fn a_pull_request_config_reads_the_key_main_writes() {
    let main = key(&["--config=ci"]);
    assert_eq!(key(&["--config=ci", "--config=ci-pr"]), main);
    assert_eq!(
        key(&["--config=ci", "--noremote_upload_local_results"]),
        main
    );
    assert_eq!(
        key(&["--config=ci", "--disk_cache=/tmp/d", "--remote_timeout=9"]),
        main
    );
}

#[test]
fn uploading_to_the_cache_keeps_the_key() {
    let main = key(&["--config=ci"]);
    assert_eq!(key(&["--config=ci", "--remote_upload_local_results"]), main);
    assert_eq!(
        key(&["--config=ci", "--remote_upload_local_results=true"]),
        main
    );
    assert_eq!(
        key(&["--config=ci", "--remote_upload_local_results=false"]),
        main
    );
}

#[test]
fn the_carried_quality_set_keeps_the_key() {
    let main = key(&["--config=ci"]);
    assert_eq!(
        key(&["--repo_env=DX_QUALITY_SET=core,rust", "--config=ci"]),
        main
    );
    assert_ne!(key(&["--repo_env=OTHER=1", "--config=ci"]), main);
}

#[test]
fn a_flag_that_changes_outputs_changes_the_key() {
    let main = key(&["--config=ci"]);
    assert_ne!(key(&["--config=ci", "--compilation_mode=opt"]), main);
    assert_ne!(key(&["--config=ci", "--test_tag_filters=-slow"]), main);
    assert_ne!(
        key(&[
            "--config=ci",
            "--config=ci-pr",
            "--//config:cross_tests=false"
        ]),
        main
    );
}
