use super::{GIB, Machine};
use crate::DiskSpace;
use crate::rc::{BazelRcPolicy, UnknownDisk};
use dx_path::host::Os;
use std::path::PathBuf;

const PRESET: &str = "common --repo_contents_cache_gc_max_size=80G\n\
common --repo_contents_cache_gc_min_free_space=20G\n\
build --disk_cache_gc_max_size=40G\n\
common --experimental_repository_cache_gc_max_size=30G\n";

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
    policy.probe_cache_disks(&|_| Some(DiskSpace::new(free_gib * GIB, total_gib * GIB)));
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
fn every_command_gets_the_sizes_of_a_small_disk() {
    let policy = on_disk(&workspace(""), 10, 72);
    for verb in ["build", "test", "fetch", "query", "info", "mod"] {
        assert_eq!(cap(&policy, verb, &[]).as_deref(), Some("18G"), "{verb}");
        assert_eq!(floor(&policy, verb, &[]).as_deref(), Some("3G"), "{verb}");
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
            vec![(Some("18G".to_owned()), Some("3G".to_owned())); 4],
            "{user_options:?}"
        );
    }
}

#[test]
fn the_preset_sizes_only_go_down_with_the_disk() {
    let workspace = workspace("");
    for (total, want_cap, want_floor) in [
        (72, Some("18G"), Some("3G")),
        (256, Some("64G"), Some("12G")),
        (320, None, Some("16G")),
        (400, None, None),
        (2000, None, None),
    ] {
        let policy = on_disk(&workspace, 10, total);
        assert_eq!(cap(&policy, "build", &[]).as_deref(), want_cap, "{total}");
        assert_eq!(
            floor(&policy, "build", &[]).as_deref(),
            want_floor,
            "{total}"
        );
    }
}

#[test]
fn without_a_preset_floor_there_is_none() {
    let workspace = Machine::local()
        .env("USER", "u")
        .env("USERPROFILE", "/home/u")
        .file("/ws/.bazelrc", "");
    let policy = on_disk(&workspace, 10, 72);
    assert_eq!(cap(&policy, "build", &[]).as_deref(), Some("18G"));
    assert_eq!(floor(&policy, "build", &[]), None);
}

#[test]
fn the_floor_follows_the_smallest_disk_of_the_enabled_caches() {
    let both = "common --repository_cache=/downloads --repo_contents_cache=/contents\n";
    let no_contents = "common --repository_cache=/downloads --repo_contents_cache=\n";
    let no_downloads = "common --repository_cache= --repo_contents_cache=/contents\n";
    let neither = "common --repository_cache=\n";
    for (user_rc, contents, downloads, want) in [
        (both, Some(2000), Some(72), Some("3G")),
        (both, Some(72), Some(2000), Some("3G")),
        (both, Some(2000), Some(2000), None),
        (both, Some(72), None, None),
        (both, None, Some(72), None),
        (no_contents, Some(2000), Some(72), Some("3G")),
        (no_contents, Some(72), Some(2000), None),
        (no_contents, None, Some(72), Some("3G")),
        (no_downloads, Some(72), Some(2000), Some("3G")),
        (no_downloads, Some(2000), Some(72), None),
        (no_downloads, Some(72), None, Some("3G")),
        (neither, Some(72), Some(72), None),
    ] {
        let mut policy = workspace(user_rc).policy();
        policy.probe_cache_disks(&|dir| {
            let total = if dir.starts_with("/downloads") {
                downloads
            } else {
                contents
            };
            total.map(|gib: u64| DiskSpace::new(10 * GIB, gib * GIB))
        });
        assert_eq!(
            floor(&policy, "build", &[]).as_deref(),
            want,
            "{user_rc} {contents:?} {downloads:?}"
        );
    }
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
        &workspace("common --repo_contents_cache_gc_min_free_space=5G\n"),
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
            &["--repo_contents_cache_gc_min_free_space=5G"]
        ),
        None
    );
}

#[test]
fn a_user_cap_wins() {
    let rc_cap = on_disk(
        &workspace("common --repo_contents_cache_gc_max_size=7G\n"),
        10,
        72,
    );
    assert_eq!(cap(&rc_cap, "build", &[]), None);
    let flag_cap = on_disk(&workspace(""), 10, 72);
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
    assert_eq!(floor(&policy, "build", &[]).as_deref(), Some("3G"));
}

#[test]
fn a_user_cap_and_floor_skip_the_disk_probe() {
    let policy = workspace(
        "common --repo_contents_cache_gc_max_size=7G\n\
         common --repo_contents_cache_gc_min_free_space=20G\n",
    )
    .policy();
    assert_eq!(policy.repo_contents_cache, Err(UnknownDisk));
    assert_eq!(policy.download_cache, Err(UnknownDisk));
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
        let policy = on_disk(&workspace(user_rc), 10, 72);
        assert_eq!(
            cap(&policy, "build", &[]).is_some(),
            want.is_some(),
            "{user_rc}"
        );
        assert_eq!(policy.repo_contents_cache, Ok(want), "{user_rc}");
    }
}

#[test]
fn a_small_disk_shrinks_the_preset_disk_cache_and_downloads() {
    for (total, disk_cache, downloads) in [
        (72, Some("18G"), Some("9G")),
        (200, None, Some("25G")),
        (400, None, None),
    ] {
        let policy = on_disk(&workspace(""), 10, total);
        assert_eq!(
            gc_option(&policy, "build", &[], "--disk_cache_gc_max_size").as_deref(),
            disk_cache,
            "{total}"
        );
        assert_eq!(
            gc_option(
                &policy,
                "build",
                &[],
                "--experimental_repository_cache_gc_max_size"
            )
            .as_deref(),
            downloads,
            "{total}"
        );
    }
}

#[test]
fn the_free_floor_is_the_one_bazel_gets_and_covers_both_cache_dirs() {
    let cases: [(&str, &[&str], Option<u64>); 5] = [
        ("", &["bazel", "build"], Some(20)),
        (
            "common --repo_contents_cache_gc_min_free_space=5G\n",
            &["bazel", "--output_base=/ob", "test"],
            Some(5),
        ),
        (
            "",
            &[
                "bazel",
                "build",
                "--repo_contents_cache_gc_min_free_space=7G",
            ],
            Some(7),
        ),
        (
            "",
            &[
                "bazel",
                "run",
                "--",
                "--repo_contents_cache_gc_min_free_space=7G",
            ],
            Some(20),
        ),
        ("", &["bazel", "version"], None),
    ];
    for (user_rc, argv, gib) in cases {
        let policy = workspace(&format!("common --repository_cache=/repos\n{user_rc}")).policy();
        let argv: Vec<String> = argv.iter().map(|&word| word.to_owned()).collect();
        let floor = policy.free_floor(&argv);
        assert_eq!(
            floor.as_ref().map(|floor| floor.bytes),
            gib.map(|gib| gib * GIB),
            "{user_rc} {argv:?}"
        );
        if let Some(floor) = floor {
            assert_eq!(
                floor.dirs,
                [
                    PathBuf::from("/repos/contents"),
                    PathBuf::from("/repos/content_addressable")
                ],
                "{user_rc}"
            );
        }
    }
}

#[test]
fn an_output_user_root_for_another_os_does_not_move_the_caches() {
    let other = if cfg!(windows) { "linux" } else { "windows" };
    let policy = workspace(&format!(
        "startup --output_user_root=/root\nstartup:{other} --output_user_root=/other\n"
    ))
    .policy();
    let argv = ["bazel".to_owned(), "build".to_owned()];
    let floor = policy.free_floor(&argv).expect("floor");
    assert_eq!(
        floor.dirs,
        [
            PathBuf::from("/root/cache/repos/v1/contents"),
            PathBuf::from("/root/cache/repos/v1/content_addressable")
        ]
    );
}
