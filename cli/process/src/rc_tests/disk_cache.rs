use super::{Machine, SYSTEM_RC, cache_and_gc, local_cache, ws_policy};
use crate::rc::{BazelRcPolicy, MAX_IMPORT_DEPTH, default_disk_cache, user_cache_dir};
use std::env::consts::OS;
use std::path::{Path, PathBuf};

#[test]
fn ci_reads_user_rc_but_adds_no_cache() {
    let policy = Machine::local().env("CI", "true").policy();
    assert!(policy.read_user_rc);
    assert_eq!(policy.startup_opts(), <[&str; 0]>::default());
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, None);
    assert!(!policy.gc.disk);
    assert_eq!(policy.gc_idle_delay_secs, None);
}

#[test]
fn ci_reads_the_setup_bazel_rc_without_adding_a_cache_flag() {
    let policy = Machine::local()
        .env("CI", "true")
        .file(
            "/home/u/.bazelrc",
            "startup --output_base=/h/.bazel\nbuild --disk_cache=/c\n",
        )
        .policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/c")));
    assert_eq!(policy.verb_options("build", &[]), <[String; 0]>::default());
}

#[test]
fn bazel_test_keeps_bazel_hermetic() {
    let policy = Machine::local().env("BAZEL_TEST", "1").policy();
    assert_eq!(policy, BazelRcPolicy::hermetic());
}

#[test]
fn ci_spellings_add_no_cache() {
    for ci in ["1", "yes", "TRUE"] {
        let policy = Machine::local()
            .env("CI", ci)
            .env("BAZEL_TEST", "")
            .policy();
        assert!(policy.read_user_rc, "CI={ci}");
        assert_eq!(policy.disk_cache, None, "CI={ci}");
    }
}

#[test]
fn ci_false_and_zero_stay_local() {
    for ci in ["0", "false", ""] {
        let policy = Machine::local()
            .env("CI", ci)
            .env("BAZEL_TEST", "")
            .policy();
        assert!(policy.read_user_rc, "CI={ci:?}");
        assert_eq!(policy.disk_cache, Some(local_cache()), "CI={ci:?}");
    }
}

#[test]
fn local_reads_user_rc_and_shares_the_disk_cache() {
    let policy = Machine::local().policy();
    assert!(policy.read_user_rc);
    assert_eq!(policy.startup_opts(), <[&str; 0]>::default());
    assert_eq!(policy.disk_cache, Some(local_cache()));
    assert!(policy.gc.disk);
    assert_eq!(policy.gc_idle_delay_secs, None);
    assert_eq!(policy.verb_options("test", &[]), cache_and_gc());
}

#[test]
fn disk_cache_only_follows_build_verbs() {
    let policy = Machine::local().policy();
    for verb in ["build", "test", "coverage", "run"] {
        assert_eq!(policy.verb_options(verb, &[]), cache_and_gc(), "{verb}");
    }
    for verb in ["query", "cquery", "aquery", "info", "shutdown"] {
        assert!(policy.verb_options(verb, &[]).is_empty(), "{verb}");
    }
}

#[test]
fn any_rc_disk_cache_setting_skips_the_default() {
    let cases = [
        ("/ws/.bazelrc", "build --disk_cache=/d\n", Some("/d")),
        ("/ws/.bazelrc", "common --nodisk_cache\n", None),
        (
            "/ws/.bazelrc",
            "build \"--disk_cache=/d d\"\n",
            Some("/d d"),
        ),
        (
            "/home/u/.bazelrc",
            "common --disk_cache=~/c\n",
            Some("/home/u/c"),
        ),
        (SYSTEM_RC, "build --disk_cache=/c\n", Some("/c")),
        ("/ws/.bazelrc", "test --disk_cache=/t\n", None),
    ];
    for (path, text, resolved) in cases {
        let policy = Machine::local().file(path, text).policy();
        assert!(policy.read_user_rc, "{path}: {text}");
        assert_eq!(policy.disk_cache, None, "{path}: {text}");
        assert_eq!(
            policy.bazel_disk_cache,
            resolved.map(PathBuf::from),
            "{path}: {text}"
        );
    }
}

#[test]
fn disk_cache_in_a_config_skips_the_default_only_when_enabled() {
    let preset = "common:ci --disk_cache=\n";
    let off = Machine::local().file("/ws/.dx/bazelrc", preset);
    let policy = off
        .file("/ws/.bazelrc", "import %workspace%/.dx/bazelrc\n")
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from(local_cache())));
    assert_eq!(policy.verb_options("build", &[]), cache_and_gc());
    let enabled = ["--config=ci".to_owned()];
    assert_eq!(
        policy.verb_options("build", &enabled),
        <[String; 0]>::default()
    );
    let ci = Machine::local()
        .env("CI", "true")
        .file("/ws/.bazelrc", preset)
        .policy();
    assert_eq!(ci.disk_cache, None);
    assert_eq!(ci.verb_options("build", &enabled), <[String; 0]>::default());
    let via_rc = Machine::local()
        .file("/ws/.dx/bazelrc", preset)
        .file(
            "/ws/.bazelrc",
            "import %workspace%/.dx/bazelrc\nbuild --config=ci\n",
        )
        .policy();
    assert_eq!(via_rc.disk_cache, None);
    assert_eq!(via_rc.bazel_disk_cache, None);
}

#[test]
fn user_disk_cache_beats_the_default_in_bazel_order() {
    let workspace = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "common --disk_cache=/u\n")
        .file("/ws/.dx/bazelrc", "common:ci --disk_cache=\n");
    let policy = workspace.policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/u")));
    assert_eq!(policy.verb_options("build", &[]), <[String; 0]>::default());
    let home = workspace.file("/home/u/.bazelrc", "build --disk_cache=/h\n");
    assert_eq!(resolved(&home), Some(PathBuf::from("/h")));
}

fn resolved(machine: &Machine) -> Option<PathBuf> {
    machine.policy().bazel_disk_cache
}

#[test]
fn disk_cache_precedence_follows_bazel_read_order() {
    let all = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/ws/.bazelrc", "build --disk_cache=/ws-cache\n")
        .file("/home/u/.bazelrc", "build --disk_cache=/home\n");
    assert_eq!(resolved(&all), Some(PathBuf::from("/home")));
    let ws = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/ws/.bazelrc", "build --disk_cache=/ws-cache\n");
    assert_eq!(resolved(&ws), Some(PathBuf::from("/ws-cache")));
    let build_over_common = Machine::local()
        .file(SYSTEM_RC, "build --disk_cache=/sys\n")
        .file("/home/u/.bazelrc", "common --disk_cache=/home\n");
    assert_eq!(resolved(&build_over_common), Some(PathBuf::from("/sys")));
    let last_line = Machine::local().file(
        "/ws/.bazelrc",
        "build --disk_cache=/one\nbuild --disk_cache=/two\n",
    );
    assert_eq!(resolved(&last_line), Some(PathBuf::from("/two")));
}

#[test]
fn disk_cache_forms_and_config_groups_resolve() {
    let split = Machine::local().file("/ws/.bazelrc", "build --disk_cache /x\n");
    assert_eq!(resolved(&split), Some(PathBuf::from("/x")));
    for value in ["c", "%workspace%/c"] {
        let machine =
            Machine::local().file("/ws/.bazelrc", &format!("build --disk_cache={value}\n"));
        assert_eq!(resolved(&machine), Some(PathBuf::from("/ws/c")), "{value}");
    }
    let config = Machine::local().file(
        "/ws/.bazelrc",
        "build:ci --disk_cache=/x\ncommon --disk_cache=/y\n",
    );
    assert_eq!(resolved(&config), Some(PathBuf::from("/y")));
}

#[test]
fn no_rc_setting_reports_the_dx_default() {
    let policy = Machine::local().policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from(local_cache())));
    assert_eq!(BazelRcPolicy::hermetic().bazel_disk_cache, None);
}

#[test]
fn imported_rc_disk_cache_skips_the_default() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "try-import %workspace%/user.bazelrc\n")
        .file("/ws/user.bazelrc", "import /home/u/shared.bazelrc\n")
        .file("/home/u/shared.bazelrc", "build --disk_cache=/shared\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/shared")));
}

#[test]
fn relative_import_resolves_under_the_workspace() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "import \"tools/ci.bazelrc\"\n")
        .file("/ws/tools/ci.bazelrc", "build --disk_cache=/c\n")
        .policy();
    assert_eq!(policy.disk_cache, None);
}

#[test]
fn comments_and_other_flags_keep_the_default() {
    let policy = Machine::local()
        .file(
            "/ws/.bazelrc",
            "# build --disk_cache=/old\nbuild --remote_cache=grpc://c\ntry-import %workspace%/missing.bazelrc\n",
        )
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}

#[test]
fn import_cycle_terminates() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "import %workspace%/a.bazelrc\n")
        .file("/ws/a.bazelrc", "import %workspace%/b.bazelrc\n")
        .file(
            "/ws/b.bazelrc",
            "import %workspace%/a.bazelrc\nimport /ws/.bazelrc\n",
        )
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}

#[test]
fn deep_import_chain_stops_at_the_depth_cap() {
    let mut machine = Machine::local().file("/ws/.bazelrc", "import /ws/0.bazelrc\n");
    for index in 0..=MAX_IMPORT_DEPTH {
        let path = format!("/ws/{index}.bazelrc");
        let next = format!("import /ws/{}.bazelrc\n", index + 1);
        machine = machine.file(&path, &next);
    }
    let last = format!("/ws/{}.bazelrc", MAX_IMPORT_DEPTH + 1);
    machine = machine.file(&last, "build --disk_cache=/deep\n");
    assert_eq!(machine.policy().disk_cache, Some(local_cache()));
}

#[test]
fn user_cache_dir_prefers_xdg_then_home_then_localappdata() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        }
    };
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", "/x"), ("HOME", "/h")])),
        Some(PathBuf::from("/x"))
    );
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", ""), ("HOME", "/h")])),
        Some(PathBuf::from("/h").join(".cache"))
    );
    assert_eq!(
        user_cache_dir(&env(&[("LOCALAPPDATA", "C:/L")])),
        Some(PathBuf::from("C:/L"))
    );
    assert_eq!(user_cache_dir(&env(&[])), None);
    assert_eq!(
        default_disk_cache(Path::new("/c")),
        PathBuf::from("/c").join("dx").join("disk-cache")
    );
}

#[test]
fn user_cache_dir_ignores_relative_xdg() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|entry| entry.0 == name)
                .map(|entry| (*entry.1).to_owned())
        }
    };
    let relative: [&'static [(&'static str, &'static str)]; 3] = [
        &[("XDG_CACHE_HOME", "rel"), ("HOME", "/h")],
        &[("XDG_CACHE_HOME", ".cache"), ("HOME", "/h")],
        &[("XDG_CACHE_HOME", "./x"), ("HOME", "/h")],
    ];
    for pairs in relative {
        assert_eq!(
            user_cache_dir(&env(pairs)),
            Some(PathBuf::from("/h").join(".cache")),
            "{pairs:?}"
        );
    }
    assert_eq!(
        user_cache_dir(&env(&[("XDG_CACHE_HOME", "rel"), ("LOCALAPPDATA", "C:/L")])),
        Some(PathBuf::from("C:/L"))
    );
}

#[test]
fn no_cache_dir_means_no_disk_cache() {
    let policy = BazelRcPolicy::from_env(&|_| None, Path::new("/ws"), &|_| None);
    assert!(policy.read_user_rc);
    assert_eq!(policy.disk_cache, None);
}

#[test]
fn disk_cache_follows_config_expansion() {
    let policy = ws_policy("build --config=cache\nbuild:cache --disk_cache=/x\n");
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
    let text = format!("common --enable_platform_specific_config\nbuild:{OS} --disk_cache=/p\n");
    assert_eq!(ws_policy(&text).bazel_disk_cache, Some(PathBuf::from("/p")));
    let nodisk_policy = ws_policy("build --disk_cache=/x\nbuild --nodisk_cache\n");
    assert_eq!(
        (nodisk_policy.disk_cache, nodisk_policy.bazel_disk_cache),
        (None, None)
    );
    let off_policy =
        ws_policy("common --disk_cache=/c\nbuild --config=off\nbuild:off --nodisk_cache\n");
    assert_eq!(off_policy.bazel_disk_cache, None);
    let cycle_policy =
        ws_policy("build --config=a\nbuild:a --config=b --disk_cache=/a\nbuild:b --config=a\n");
    assert_eq!(cycle_policy.bazel_disk_cache, Some(PathBuf::from("/a")));
}

#[test]
fn mid_line_comment_does_not_set_a_flag() {
    let policy = Machine::local()
        .file("/ws/.bazelrc", "build --jobs=4 # --disk_cache=/x\n")
        .policy();
    assert_eq!(policy.disk_cache, Some(local_cache()));
}
