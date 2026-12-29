use super::Machine;
use crate::rc::repository_caches;
use dx_path::host::Os;
use dx_testing::cli::strings;
use std::path::{Path, PathBuf};

fn repo_caches(machine: &Machine, startup: &[&str]) -> Vec<PathBuf> {
    repo_caches_with(machine, true, startup)
}

fn repo_caches_with(machine: &Machine, read_user_rc: bool, startup: &[&str]) -> Vec<PathBuf> {
    repository_caches(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        read_user_rc,
        &strings(startup),
        Os::Linux,
    )
}

fn user_default(base: &str) -> PathBuf {
    PathBuf::from(base).join("_bazel_me/cache/repos/v1")
}

#[test]
fn repository_cache_flags_come_first_in_read_order() {
    let machine = Machine::local()
        .file(
            "/ws/.bazelrc",
            "build --repository_cache=/a\ncommon:ci --repository_cache /b\nimport %workspace%/more.rc",
        )
        .file("/ws/more.rc", "fetch --repository_cache=%workspace%/c")
        .file("/home/u/.bazelrc", "common --repository_cache=~/d");
    assert_eq!(
        repo_caches(&machine, &[]),
        vec![
            PathBuf::from("/a"),
            PathBuf::from("/b"),
            PathBuf::from("/ws/c"),
            PathBuf::from("/home/u/d"),
        ]
    );
}

#[test]
fn a_run_without_the_user_rc_takes_only_the_caches_of_the_workspace() {
    let machine = Machine::local()
        .file("/ws/.bazelrc", "build --repository_cache=/a")
        .file("/home/u/.bazelrc", "common --repository_cache=/d");
    for (read_user_rc, expected) in [(true, vec!["/a", "/d"]), (false, vec!["/a"])] {
        let expected: Vec<_> = expected.into_iter().map(PathBuf::from).collect();
        assert_eq!(
            repo_caches_with(&machine, read_user_rc, &[]),
            expected,
            "read_user_rc={read_user_rc}"
        );
    }
}

#[test]
fn empty_and_negated_repository_caches_are_skipped_and_duplicates_removed() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "build --repository_cache=\nbuild --norepository_cache\nbuild --repository_cache=/a\ntest --repository_cache=/a\nbuild --repository_cache_urls_as_default_canonical_id",
    );
    assert_eq!(repo_caches(&machine, &[]), vec![PathBuf::from("/a")]);
}

#[test]
fn output_user_roots_follow_dx_startup_options_then_rc() {
    let machine = Machine::local().file(
        "/ws/.bazelrc",
        "startup --output_user_root=/rc\nstartup:linux --output_user_root /rc2\nbuild --output_user_root=/ignored",
    );
    let caches = repo_caches(&machine, &["--output_user_root=/dx"]);
    assert_eq!(
        caches[..3],
        [
            PathBuf::from("/dx/cache/repos/v1"),
            PathBuf::from("/rc/cache/repos/v1"),
            PathBuf::from("/rc2/cache/repos/v1"),
        ]
    );
    assert!(!caches.contains(&PathBuf::from("/ignored/cache/repos/v1")));
}

#[test]
fn default_user_roots_follow_test_tmpdir_then_xdg_then_home() {
    let machine = Machine::local().env("USER", "me").env("TEST_TMPDIR", "/tt");
    let caches = repo_caches(&machine, &[]);
    assert_eq!(
        caches[..5],
        [
            user_default("/tt"),
            user_default("/xdg/bazel"),
            user_default("/home/u/.cache/bazel"),
            user_default("/home/u/Library/Caches/bazel"),
            user_default("/private/var/tmp"),
        ]
    );
}

#[test]
fn no_user_name_means_no_default_user_roots() {
    let machine = Machine::local();
    assert_eq!(repo_caches(&machine, &[]), <[PathBuf; 0]>::default());
    let logname = Machine::local().env("LOGNAME", "me");
    assert_eq!(
        repo_caches(&logname, &[]).first(),
        Some(&user_default("/xdg/bazel"))
    );
}

#[test]
fn an_unset_user_name_comes_from_the_passwd_entry_for_home() {
    let machine = Machine::local().file(
        "/etc/passwd",
        "other:x:1:1::/home/other:/bin/sh\nme:x:2:2::/home/u:/bin/sh\n",
    );
    assert_eq!(
        repo_caches(&machine, &[]).first(),
        Some(&user_default("/xdg/bazel"))
    );
}
