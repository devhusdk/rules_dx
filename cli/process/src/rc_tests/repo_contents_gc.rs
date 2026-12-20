use super::{GIB, Machine};
use crate::DiskSpace;
use crate::rc::BazelRcPolicy;
use dx_path::host::Os;
use std::path::PathBuf;

const PRESET: &str = "common --repo_contents_cache_gc_max_size=80G\n";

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
    let mut values = options
        .iter()
        .filter_map(|option| option.strip_prefix("--repo_contents_cache_gc_max_size="));
    let found = values.next().map(str::to_owned);
    assert_eq!(values.next(), None, "{options:?}");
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
fn the_cap_does_not_follow_free_space() {
    for (machine, user_options) in [
        (workspace(""), vec![]),
        (workspace(""), vec!["--config=ci"]),
        (workspace("build --config=ci\n"), vec![]),
    ] {
        let caps: Vec<Option<String>> = [400, 76, 10, 0]
            .into_iter()
            .map(|free| cap(&on_disk(&machine, free, 72), "build", &user_options))
            .collect();
        assert_eq!(caps, vec![Some("18G".to_owned()); 4], "{user_options:?}");
    }
}

#[test]
fn a_full_disk_still_gets_a_nonzero_cap() {
    let full = on_disk(&workspace(""), 0, 2);
    assert_eq!(cap(&full, "build", &["--config=ci"]).as_deref(), Some("1G"));
}

#[test]
fn a_user_cap_wins() {
    let rc_cap = on_disk(
        &workspace("common --repo_contents_cache_gc_max_size=7G\n"),
        76,
        457,
    );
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
fn a_user_cap_skips_the_disk_probe() {
    let policy = workspace("common --repo_contents_cache_gc_max_size=7G\n").policy();
    assert_eq!(policy.repo_contents_cache, None);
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
