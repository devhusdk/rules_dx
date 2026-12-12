use super::{Machine, SYSTEM_RC, cache_and_gc, local_cache};
use crate::rc::{BazelRcPolicy, MAX_IMPORT_DEPTH};
use dx_testing::cli::strings;

fn idle_delay(secs: u64) -> String {
    format!("--experimental_disk_cache_gc_idle_delay={secs}s")
}

#[test]
fn the_gc_pair_follows_only_build_verbs_and_never_hermetic_runs() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    for verb in ["query", "cquery", "info", "shutdown"] {
        assert!(policy.verb_options(verb, &[]).is_empty(), "{verb}");
    }
    let hermetic_policy = Machine::local()
        .env("BAZEL_TEST", "1")
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_eq!(hermetic_policy, BazelRcPolicy::hermetic());
    assert_eq!(
        hermetic_policy.verb_options("build", &[]),
        <[String; 0]>::default()
    );
    let ci = Machine::local()
        .env("CI", "true")
        .file("/ws/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_ne!(ci, BazelRcPolicy::hermetic());
    assert_eq!(ci.verb_options("build", &[]), <[String; 0]>::default());
}

#[test]
fn any_rc_gc_bound_drops_the_pair_and_keeps_the_cache() {
    let cases = [
        (
            "/ws/.bazelrc",
            "common --experimental_disk_cache_gc_max_size=40G\n",
        ),
        (
            "/ws/.bazelrc",
            "build:x --experimental_disk_cache_gc_max_age=3d\n",
        ),
        (
            "/ws/.bazelrc",
            "build \"--experimental_disk_cache_gc_max_age=3d\"\n",
        ),
        (
            "/ws/.bazelrc",
            "build --experimental_disk_cache_gc_max_size 40G\n",
        ),
        (
            "/home/u/.bazelrc",
            "common --experimental_disk_cache_gc_max_size=1G\n",
        ),
        (
            SYSTEM_RC,
            "common --experimental_disk_cache_gc_max_age=1d\n",
        ),
    ];
    for (path, text) in cases {
        let policy = Machine::local().file(path, text).policy();
        assert_eq!(policy.disk_cache, Some(local_cache()), "{path}: {text}");
        assert!(!policy.gc.disk, "{path}: {text}");
        assert_eq!(
            policy.verb_options("build", &[]),
            vec![format!("--disk_cache={}", local_cache())],
            "{path}: {text}"
        );
    }
    let imported = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file(
            "/ws/user.bazelrc",
            "common --experimental_disk_cache_gc_max_size=5G\n",
        )
        .policy();
    assert!(!imported.gc.disk);
}

#[test]
fn a_longer_flag_with_the_same_prefix_keeps_the_pair() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common --experimental_disk_cache_gc_max_size_extra=1\n# common --experimental_disk_cache_gc_max_age=1d\n",
        )
        .policy();
    assert!(policy.gc.disk);
}

#[test]
fn an_rc_disk_cache_drops_the_cache_and_the_pair() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "build --disk_cache=/d\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
    assert!(!policy.gc.disk);
    assert_eq!(policy.verb_options("build", &[]), <[String; 0]>::default());
}

#[test]
fn user_gc_or_cache_args_drop_the_pair() {
    let policy = Machine::local().policy();
    let cache = format!("--disk_cache={}", local_cache());
    for user in [
        &["--experimental_disk_cache_gc_max_size=40G"][..],
        &["--experimental_disk_cache_gc_max_age", "1d"],
        &["--disk_cache=/x"],
        &["--disk_cache", "/x"],
    ] {
        assert_eq!(
            policy.verb_options("build", &strings(user)),
            vec![cache.clone()],
            "{user:?}"
        );
    }
    assert_eq!(
        policy.verb_options("build", &strings(&["--config=dx"])),
        cache_and_gc()
    );
}

#[test]
fn a_short_max_idle_secs_adds_an_idle_delay_under_it() {
    let policy = Machine::local()
        .file("/home/u/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, Some(30));
    assert_eq!(
        policy.verb_options("build", &[]),
        [cache_and_gc(), vec![idle_delay(30)]].concat()
    );
    let own = Machine::local()
        .file(
            "/home/u/.bazelrc",
            "startup --max_idle_secs 90\ncommon --disk_cache=~/c\ncommon --experimental_disk_cache_gc_max_size=20G\n",
        )
        .policy();
    assert_eq!(own.disk_cache, None);
    assert_eq!(own.verb_options("test", &[]), vec![idle_delay(30)]);
    for (text, want) in [
        ("startup --max_idle_secs=900\n", None),
        ("startup --max_idle_secs=899\n", Some(299)),
        ("startup --max_idle_secs=0\n", None),
        ("startup --max_idle_secs=2\n", Some(1)),
        ("startup --max_idle_secs=x\n", None),
        ("# startup --max_idle_secs=90\n", None),
        ("build --max_idle_secs=90\n", None),
    ] {
        let text_policy = Machine::local().file("/ws/.bazelrc", text).policy();
        assert_eq!(text_policy.gc_idle_delay_secs, want, "{text}");
    }
}

#[test]
fn the_smallest_max_idle_secs_across_rc_files_wins() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "startup --max_idle_secs=300\nimport /ws/a.bazelrc\n",
        )
        .file("/ws/a.bazelrc", "startup --max_idle_secs=90\n")
        .file("/home/u/.bazelrc", "startup --max_idle_secs=600\n")
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, Some(30));
}

#[test]
fn a_set_idle_delay_drops_the_dx_delay() {
    let policy = Machine::local()
        .file(
            "/home/u/.bazelrc",
            "startup --max_idle_secs=90\ncommon --experimental_disk_cache_gc_idle_delay=10s\n",
        )
        .policy();
    assert_eq!(policy.gc_idle_delay_secs, None);
    let home_policy = Machine::local()
        .file("/home/u/.bazelrc", "startup --max_idle_secs=90\n")
        .policy();
    for user in [
        &["--experimental_disk_cache_gc_idle_delay=1m"][..],
        &["--experimental_disk_cache_gc_idle_delay", "1m"],
    ] {
        assert_eq!(
            home_policy.verb_options("build", &strings(user)),
            cache_and_gc(),
            "{user:?}"
        );
    }
}

#[test]
fn the_idle_scan_survives_cycles_and_the_depth_cap() {
    let cycle = Machine::local()
        .file(
            "/ws/.bazelrc",
            "import %workspace%/a.bazelrc\nstartup --max_idle_secs=60\n",
        )
        .file("/ws/a.bazelrc", "import /ws/.bazelrc\n")
        .policy();
    assert_eq!(cycle.gc_idle_delay_secs, Some(20));
    let mut machine = Machine::local().file("/ws/.bazelrc", "import /ws/0.bazelrc\n");
    for index in 0..=MAX_IMPORT_DEPTH {
        let path = format!("/ws/{index}.bazelrc");
        let next = format!("import /ws/{}.bazelrc\n", index + 1);
        machine = machine.file(&path, &next);
    }
    let last = format!("/ws/{}.bazelrc", MAX_IMPORT_DEPTH + 1);
    machine = machine.file(&last, "startup --max_idle_secs=90\n");
    assert_eq!(machine.policy().gc_idle_delay_secs, None);
}

#[test]
fn bazelrc_env_file_counts_for_the_gc_bound() {
    let policy = Machine::local()
        .env("BAZELRC", "/x/extra.bazelrc")
        .file(
            "/x/extra.bazelrc",
            "build --experimental_disk_cache_gc_max_size=50G\n",
        )
        .policy();
    assert!(!policy.gc.disk);
}

#[test]
fn continued_line_flag_is_seen() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "build --jobs=4 \\\n  --experimental_disk_cache_gc_max_age=3d\n",
        )
        .policy();
    assert!(!policy.gc.disk);
}
