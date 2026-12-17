use super::{GIB, Machine};
use crate::DiskSpace;
use crate::rc::BazelRcPolicy;
use dx_path::host::Os;
use std::path::PathBuf;

const PRESET: &str = "common --repo_contents_cache_gc_max_size=80G\n\
common --repo_contents_cache_gc_min_free_space=50G\n\
common:ci --repo_contents_cache_gc_keep_recent=0\n";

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

fn gc_option(
    policy: &BazelRcPolicy,
    verb: &str,
    user_options: &[&str],
    flag: &str,
) -> Option<String> {
    let user: Vec<String> = user_options
        .iter()
        .map(|&option| option.to_owned())
        .collect();
    let options = policy.verb_options(verb, &user);
    let prefix = format!("{flag}=");
    let mut values = options
        .iter()
        .filter_map(|option| option.strip_prefix(prefix.as_str()));
    let found = values.next().map(str::to_owned);
    assert_eq!(values.next(), None, "{options:?}");
    found
}

fn cap(policy: &BazelRcPolicy, verb: &str, user_options: &[&str]) -> Option<String> {
    gc_option(
        policy,
        verb,
        user_options,
        "--repo_contents_cache_gc_max_size",
    )
}

fn floor(policy: &BazelRcPolicy, verb: &str, user_options: &[&str]) -> Option<String> {
    gc_option(
        policy,
        verb,
        user_options,
        "--repo_contents_cache_gc_min_free_space",
    )
}

#[test]
fn a_dev_host_keeps_a_quarter_of_the_cache_filesystem() {
    let policy = on_disk(&workspace(""), 76, 457);
    for verb in ["build", "test", "fetch", "query", "info", "mod"] {
        assert_eq!(cap(&policy, verb, &[]).as_deref(), Some("114G"), "{verb}");
    }
}

#[test]
fn the_cap_and_floor_do_not_follow_free_space() {
    for (machine, user_options) in [
        (workspace(""), vec![]),
        (workspace(""), vec!["--config=ci"]),
        (workspace("build --config=ci\n"), vec![]),
    ] {
        let options: Vec<(Option<String>, Option<String>)> = [400, 76, 10, 0]
            .into_iter()
            .map(|free| {
                let policy = on_disk(&machine, free, 72);
                (
                    cap(&policy, "build", &user_options),
                    floor(&policy, "build", &user_options),
                )
            })
            .collect();
        assert_eq!(
            options,
            vec![(Some("18G".to_owned()), Some("9G".to_owned())); 4],
            "{user_options:?}"
        );
    }
}

#[test]
fn the_floor_is_an_eighth_of_the_disk_when_that_is_below_the_rc_floor() {
    let workspace = workspace("");
    let floors: Vec<Option<String>> = [72, 256, 400, 457, 2048]
        .into_iter()
        .map(|total| floor(&on_disk(&workspace, 10, total), "build", &["--config=ci"]))
        .collect();
    assert_eq!(
        floors,
        [Some("9G"), Some("32G"), None, None, None].map(|floor| floor.map(str::to_owned))
    );
}

#[test]
fn without_an_rc_floor_the_floor_is_an_eighth_of_the_disk() {
    let workspace = Machine::local()
        .env("USER", "u")
        .env("USERPROFILE", "/home/u")
        .file("/ws/.bazelrc", "");
    let policy = on_disk(&workspace, 76, 457);
    assert_eq!(floor(&policy, "build", &[]).as_deref(), Some("57G"));
}

#[test]
fn a_full_disk_still_gets_a_nonzero_cap_and_floor() {
    let full = on_disk(&workspace(""), 0, 2);
    assert_eq!(cap(&full, "build", &["--config=ci"]).as_deref(), Some("1G"));
    assert_eq!(
        floor(&full, "build", &["--config=ci"]).as_deref(),
        Some("1G")
    );
}

#[test]
fn a_user_floor_wins() {
    let rc_floor = on_disk(
        &workspace("common --repo_contents_cache_gc_min_free_space=2G\n"),
        10,
        72,
    );
    assert_eq!(floor(&rc_floor, "build", &[]), None);
    assert_eq!(cap(&rc_floor, "build", &[]).as_deref(), Some("18G"));
    let flag_floor = on_disk(&workspace(""), 10, 72);
    assert_eq!(
        floor(
            &flag_floor,
            "build",
            &["--repo_contents_cache_gc_min_free_space=0"]
        ),
        None
    );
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
fn a_user_cap_still_lowers_the_floor_on_a_small_disk() {
    let policy = on_disk(
        &workspace("common --repo_contents_cache_gc_max_size=7G\n"),
        10,
        72,
    );
    assert_eq!(cap(&policy, "build", &[]), None);
    assert_eq!(floor(&policy, "build", &[]).as_deref(), Some("9G"));
}

#[test]
fn a_user_cap_and_floor_skip_the_disk_probe() {
    let policy = workspace(
        "common --repo_contents_cache_gc_max_size=7G\n\
         common --repo_contents_cache_gc_min_free_space=2G\n",
    )
    .policy();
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
