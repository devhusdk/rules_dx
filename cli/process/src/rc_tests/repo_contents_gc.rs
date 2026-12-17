use super::{GIB, Machine};
use crate::DiskSpace;
use crate::rc::BazelRcPolicy;
use dx_path::host::Os;
use std::path::PathBuf;

const PRESET: &str = "common --repo_contents_cache_gc_max_size=80G\n\
common --repo_contents_cache_gc_min_free_space=50G\n\
common:ci --repo_contents_cache_gc_min_free_space=0\n";

fn workspace(user_rc: &str) -> Machine {
    Machine::local()
        .env("USER", "u")
        .env("USERPROFILE", "/home/u")
        .file("/ws/.dx/bazelrc", PRESET)
        .file(
            "/ws/.bazelrc",
            &format!("import %workspace%/.dx/bazelrc\n{user_rc}"),
        )
}

fn on_disk(machine: &Machine, free_gib: u64, total_gib: u64) -> BazelRcPolicy {
    let mut policy = machine.policy();
    policy.repo_contents_space = policy
        .repo_contents_cache
        .as_ref()
        .map(|_| DiskSpace::new(free_gib * GIB, total_gib * GIB));
    policy
}

fn cap(policy: &BazelRcPolicy, verb: &str, user_options: &[&str]) -> Option<String> {
    let user: Vec<String> = user_options
        .iter()
        .map(|&option| option.to_owned())
        .collect();
    let options = policy.verb_options(verb, &user);
    let mut caps = options
        .iter()
        .filter_map(|option| option.strip_prefix("--repo_contents_cache_gc_max_size="));
    let found = caps.next().map(str::to_owned);
    assert_eq!(caps.next(), None, "{options:?}");
    found
}

#[test]
fn a_dev_host_keeps_a_quarter_of_the_cache_filesystem() {
    let policy = on_disk(&workspace(""), 76, 457);
    for verb in ["build", "test", "fetch", "query", "info", "mod"] {
        assert_eq!(cap(&policy, verb, &[]).as_deref(), Some("114G"), "{verb}");
    }
}

#[test]
fn the_dev_cap_does_not_shrink_as_the_cache_fills_the_disk() {
    let workspace = workspace("");
    let caps: Vec<Option<String>> = [400, 76, 10, 0]
        .into_iter()
        .map(|free| cap(&on_disk(&workspace, free, 457), "build", &[]))
        .collect();
    assert_eq!(caps, vec![Some("114G".to_owned()); 4]);
}

#[test]
fn without_a_free_space_floor_the_cap_leaves_half_the_free_space() {
    for (machine, user_options) in [
        (workspace(""), vec!["--config=ci"]),
        (workspace("build --config=ci\n"), vec![]),
    ] {
        let small_runner = on_disk(&machine, 20, 72);
        assert_eq!(
            cap(&small_runner, "build", &user_options).as_deref(),
            Some("10G")
        );
        let roomy_runner = on_disk(&machine, 300, 400);
        assert_eq!(
            cap(&roomy_runner, "build", &user_options).as_deref(),
            Some("100G")
        );
    }
}

#[test]
fn a_full_disk_still_gets_a_nonzero_cap() {
    let full = on_disk(&workspace(""), 0, 72);
    assert_eq!(cap(&full, "build", &["--config=ci"]).as_deref(), Some("1G"));
}

#[test]
fn a_user_cap_wins() {
    let rc_cap = on_disk(
        &workspace("common --repo_contents_cache_gc_max_size=7G\n"),
        76,
        457,
    );
    assert_eq!(rc_cap.repo_contents_cache, None);
    assert_eq!(cap(&rc_cap, "build", &[]), None);
    let flag_cap = on_disk(&workspace(""), 76, 457);
    assert_eq!(
        cap(
            &flag_cap,
            "build",
            &["--repo_contents_cache_gc_max_size=7G"]
        ),
        None
    );
}

#[test]
fn the_cap_follows_the_filesystem_that_holds_the_contents() {
    let output_user_root = if Os::host() == Os::Windows {
        "/home/u/_bazel_u"
    } else if Os::host() == Os::Macos {
        "/private/var/tmp/_bazel_u"
    } else {
        "/xdg/bazel/_bazel_u"
    };
    let cases = [
        (
            "",
            Some(PathBuf::from(output_user_root).join("cache/repos/v1/contents")),
        ),
        (
            "startup --output_user_root=/big\n",
            Some(PathBuf::from("/big/cache/repos/v1/contents")),
        ),
        (
            "common --repository_cache=/repos\n",
            Some(PathBuf::from("/repos/contents")),
        ),
        (
            "common --repository_cache=/repos --repo_contents_cache=/contents\n",
            Some(PathBuf::from("/contents")),
        ),
        ("common --repo_contents_cache=\n", None),
    ];
    for (user_rc, want) in cases {
        let policy = on_disk(&workspace(user_rc), 76, 457);
        assert_eq!(policy.repo_contents_cache, want, "{user_rc}");
        assert_eq!(
            cap(&policy, "build", &[]).is_some(),
            want.is_some(),
            "{user_rc}"
        );
    }
}
