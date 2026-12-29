use std::path::PathBuf;

use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_worktree::host::Download;
use dx_worktree::ops::{self, PrunePlan};

use super::support::{built, parsed};
use crate::prune::{
    kept_base_line, prune_events, prune_exit, prune_lines, prune_output, skipped_lines,
};

type PruneRow<'a> = (
    &'a str,
    Option<u64>,
    Option<&'a str>,
    Option<u64>,
    Option<&'a str>,
);

#[test]
fn a_listed_slot_says_which_work_prune_deletes_with_it() {
    for (reason, line) in [
        (None, "slot 3 idle 40 days, 100 B: /cache/slots/3"),
        (
            Some("dirty"),
            "slot 3 idle 40 days, 100 B, with work that `release --force` gave up (dirty): /cache/slots/3",
        ),
    ] {
        let mut pruned = ops::Pruned::default();
        pruned.plan.slots.push(ops::PruneSlot::new(
            100,
            40,
            PathBuf::from("/cache/slots/3"),
            reason,
            3,
        ));
        assert_eq!(prune_lines(&pruned.plan), [line]);
        let events = prune_events(&pruned);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["state"], "free");
        assert_eq!(
            events[0].get("reason").and_then(|value| value.as_str()),
            reason
        );
    }
}

#[test]
fn prune_lines_name_free_slot_and_orphaned_output_bases() {
    let plan = built(|item0: &mut PrunePlan| {
        item0.bases = vec![
            ops::PruneBase::new(
                2048,
                PathBuf::from("/bazel/aaa"),
                ops::BaseOwner::Orphan,
                PathBuf::from("/gone"),
            ),
            ops::PruneBase::new(
                1024,
                PathBuf::from("/bazel/bbb"),
                ops::BaseOwner::Slot(2),
                PathBuf::from("/cache/slots/2"),
            ),
        ];
    });
    assert_eq!(
        prune_lines(&plan),
        [
            "output base of removed /gone, 2.0 KiB: /bazel/aaa",
            "output base of free slot 2, 1.0 KiB: /bazel/bbb",
        ]
    );
}

#[test]
fn prune_lines_name_unpinned_bazel_versions() {
    let plan = built(|item0: &mut PrunePlan| {
        item0.bases = vec![ops::PruneBase::new(
            1024,
            PathBuf::from("/bazelisk/downloads/sha256/abc"),
            ops::BaseOwner::Bazel,
            PathBuf::from("/bazelisk/downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64"),
        )];
    });
    assert_eq!(
        prune_lines(&plan),
        [
            "Bazel bazel-8.1.0-linux-x86_64 named by no checkout, 1.0 KiB: /bazelisk/downloads/sha256/abc"
        ]
    );
    let skipped = [ops::PruneKeptBase::new(
        PathBuf::from("/bazelisk/downloads/sha256/abc"),
        ops::BaseOwner::Bazel,
        "pinned".into(),
        PathBuf::from("/bazelisk/downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64"),
    )];
    assert_eq!(
        skipped_lines(&[], &skipped, &[]),
        ["skipped Bazel bazel-8.1.0-linux-x86_64 (pinned): /bazelisk/downloads/sha256/abc"]
    );
}

#[test]
fn stale_configs_print_slot_size_and_skip_reason() {
    let config = PathBuf::from("/bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1");
    let plan = built(|item0: &mut PrunePlan| {
        item0.bases = vec![ops::PruneBase::new(
            1024,
            config.clone(),
            ops::BaseOwner::Config(2),
            PathBuf::from("/cache/slots/2"),
        )];
    });
    assert_eq!(
        prune_lines(&plan),
        ["stale config of slot 2, 1.0 KiB: /bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1"]
    );
    let skipped = [ops::PruneKeptBase::new(
        config,
        ops::BaseOwner::Config(2),
        "server".into(),
        PathBuf::from("/cache/slots/2"),
    )];
    assert_eq!(
        skipped_lines(&[], &skipped, &[]),
        [
            "skipped stale config of slot 2 (server): /bazel/bbb/execroot/_main/bazel-out/k8-fastbuild-ST-1"
        ]
    );
}

#[test]
fn caches_print_slot_size_and_skip_reason() {
    let plan = built(|item0: &mut PrunePlan| {
        item0.caches = vec![ops::PruneCache::new(
            1024,
            PathBuf::from("/cache/slots/2/.dx/c"),
            2,
        )];
    });
    assert_eq!(
        prune_lines(&plan),
        ["cache of free slot 2, 1.0 KiB: /cache/slots/2/.dx/c"]
    );
    let skipped = [ops::PruneSkippedCache::new(
        PathBuf::from("/cache/slots/2/.dx/c"),
        "held".into(),
        2,
    )];
    assert_eq!(
        skipped_lines(&[], &[], &skipped),
        ["skipped cache of free slot 2 (held): /cache/slots/2/.dx/c"]
    );
}

#[test]
fn skipped_bases_print_slot_and_reason() {
    let skipped = [ops::PruneKeptBase::new(
        PathBuf::from("/bazel/bbb"),
        ops::BaseOwner::Slot(2),
        "server".into(),
        PathBuf::from("/cache/slots/2"),
    )];
    assert_eq!(
        skipped_lines(&[], &skipped, &[]),
        ["skipped output base of free slot 2 (server): /bazel/bbb",]
    );
}

#[test]
fn a_kept_base_of_a_free_slot_names_the_slot() {
    let base = ops::PruneKeptBase::new(
        PathBuf::from("/mnt/big/out"),
        ops::BaseOwner::Slot(2),
        "custom path".into(),
        PathBuf::from("/cache/slots/2"),
    );
    assert_eq!(
        kept_base_line(&base),
        "kept output base of free slot 2 (custom path): /mnt/big/out"
    );
    let mut kept = pruned();
    kept.plan.kept_bases = vec![base];
    let events = prune_events(&kept);
    let event = events
        .iter()
        .find(|event| event["path"] == "/mnt/big/out")
        .expect("an event for the kept base");
    assert_eq!(event["slot"], 2);
}

#[test]
fn an_unreadable_bazelisk_download_prints_why_every_version_stays() {
    let file = PathBuf::from("/bazelisk/downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64");
    let base = ops::PruneKeptBase::new(
        file.clone(),
        ops::BaseOwner::Bazel,
        "unreadable".into(),
        file.clone(),
    );
    assert_eq!(
        kept_base_line(&base),
        format!("kept every Bazel version (unreadable): {}", file.display())
    );
}

#[test]
fn skipped_slots_and_orphaned_bases_print_reason() {
    let slots = [ops::PruneSkippedSlot::new(
        PathBuf::from("/cache/slots/4"),
        "busy".into(),
        4,
    )];
    let bases = [ops::PruneKeptBase::new(
        PathBuf::from("/bazel/ooo"),
        ops::BaseOwner::Orphan,
        "busy".into(),
        PathBuf::from("/gone"),
    )];
    assert_eq!(
        skipped_lines(&slots, &bases, &[]),
        [
            "skipped slot 4 (busy): /cache/slots/4",
            "skipped output base of removed /gone (busy): /bazel/ooo"
        ]
    );
}

pub(super) fn pruned() -> ops::Pruned {
    ops::Pruned::new(
        vec![ops::PruneKept::new(
            Some("k".to_owned()),
            PathBuf::from("/kept"),
            "server".into(),
        )],
        built(|item1: &mut PrunePlan| {
            item1.slots = vec![ops::PruneSlot::new(
                100,
                40,
                PathBuf::from("/cache/slots/3"),
                None,
                3,
            )];
            item1.caches = Vec::new();
            item1.releases = Vec::new();
            item1.externals = vec![ops::PruneExternal::new(
                Some("e".to_owned()),
                200,
                PathBuf::from("/ext"),
            )];
            item1.bases = vec![
                ops::PruneBase::new(
                    1024,
                    PathBuf::from("/bazel/bbb"),
                    ops::BaseOwner::Slot(2),
                    PathBuf::from("/cache/slots/2"),
                ),
                ops::PruneBase::new(
                    2048,
                    PathBuf::from("/bazel/aaa"),
                    ops::BaseOwner::Orphan,
                    PathBuf::from("/gone"),
                ),
            ];
            item1.kept_bases = vec![ops::PruneKeptBase::new(
                PathBuf::from("/bazel/kkk"),
                ops::BaseOwner::Orphan,
                "locked".into(),
                PathBuf::from("/moved"),
            )];
            item1.kept_externals = vec![
                ops::PruneKept::new(None, PathBuf::from("/agent"), "recent".into()),
                ops::PruneKept::new(
                    Some("o".to_owned()),
                    PathBuf::from("/open"),
                    "unmerged".into(),
                ),
            ];
            item1.downloads = vec![ops::PruneDownloads::new(
                30,
                1024,
                PathBuf::from("/bazel/cache/repos/v1/content_addressable"),
                ["aaa", "bbb"]
                    .iter()
                    .map(|key| {
                        Download::new(
                            512,
                            PathBuf::from("/bazel/cache/repos/v1/content_addressable"),
                            PathBuf::from(format!(
                                "/bazel/cache/repos/v1/content_addressable/sha256/{key}"
                            )),
                            0,
                        )
                    })
                    .collect(),
            )];
        }),
        vec![ops::PruneKeptBase::new(
            PathBuf::from("/bazel/sss"),
            ops::BaseOwner::Slot(2),
            "server".into(),
            PathBuf::from("/cache/slots/2"),
        )],
        Vec::new(),
        Vec::new(),
        vec![ops::PruneSkippedSlot::new(
            PathBuf::from("/cache/slots/4"),
            "busy".into(),
            4,
        )],
        Vec::new(),
    )
}

#[test]
fn prune_prints_its_warnings_also_when_there_is_nothing_to_prune() {
    let mut pruned = ops::Pruned::default();
    pruned.warnings.push(ops::Warning::new(
        NoticeCode::Error(ErrorCode::RecordUnreadable),
        "slot 2 has a broken record".to_owned(),
    ));
    let (code, text) = run_prune_output(&["clean", "--disk"], &pruned);
    assert_eq!(code, 0i32);
    assert_eq!(
        text,
        "dx clean: slot 2 has a broken record\ndx clean: nothing to prune\n"
    );
    let (_, json) = run_prune_output(&["clean", "--disk", "--output=json"], &pruned);
    assert!(json.contains("\"code\":\"record_unreadable\""), "{json}");
}

#[test]
fn prune_exit_is_1_only_for_pending_work_without_apply() {
    let full = pruned().plan;
    let empty = PrunePlan::default();
    assert_eq!(prune_exit(false, &full), 1i32);
    assert_eq!(prune_exit(false, &empty), 0i32);
    assert_eq!(prune_exit(true, &full), 0i32);
    assert_eq!(prune_exit(true, &empty), 0i32);
    let only_kept = built(|item0: &mut PrunePlan| {
        item0.kept_bases = full.kept_bases.clone();
        item0.kept_externals = full.kept_externals.clone();
    });
    assert_eq!(prune_exit(false, &only_kept), 0i32);
    let only_downloads = built(|item0: &mut PrunePlan| {
        item0.downloads = full.downloads;
    });
    assert_eq!(prune_exit(false, &only_downloads), 1i32);
    assert_eq!(prune_exit(true, &only_downloads), 0i32);
}

#[test]
fn cache_events_carry_slot_state_and_bytes() {
    let mut pruned = ops::Pruned::default();
    pruned.plan.caches.push(ops::PruneCache::new(
        7,
        PathBuf::from("/cache/slots/2/.dx/c"),
        2,
    ));
    pruned.skipped_caches.push(ops::PruneSkippedCache::new(
        PathBuf::from("/cache/slots/3/.dx/c"),
        "busy".into(),
        3,
    ));
    let events = prune_events(&pruned);
    assert_eq!(events[0]["action"], "prune_cache");
    assert_eq!(events[0]["state"], "skipped");
    assert_eq!(events[0]["reason"], "busy");
    assert_eq!(events[1]["state"], "free");
    assert_eq!(events[1]["disk_bytes"], 7u64);
    assert_eq!(events[1]["slot"], 2u64);
}

#[test]
fn prune_events_carry_action_state_reason_and_disk_bytes() {
    let events = prune_events(&pruned());
    let pairs: Vec<(&str, &str)> = events
        .iter()
        .map(|event| {
            (
                event["action"].as_str().expect("action"),
                event["state"].as_str().expect("state"),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        [
            ("prune", "free"),
            ("prune", "skipped"),
            ("prune", "external"),
            ("prune", "kept"),
            ("prune", "kept"),
            ("prune", "kept"),
            ("prune_base", "kept"),
            ("prune_base", "skipped"),
            ("prune_base", "free"),
            ("prune_base", "orphaned"),
            ("prune_downloads", "stale"),
        ]
    );
    assert_eq!(events[10]["entries"], 2u64);
    let expected: [PruneRow<'_>; 11] = [
        ("/cache/slots/3", Some(3), None, Some(100), None),
        ("/cache/slots/4", Some(4), None, None, Some("busy")),
        ("/ext", None, Some("e"), Some(200), None),
        ("/agent", None, None, None, Some("recent")),
        ("/open", None, Some("o"), None, Some("unmerged")),
        ("/kept", None, Some("k"), None, Some("server")),
        ("/bazel/kkk", None, None, None, Some("locked")),
        ("/bazel/sss", Some(2), None, None, Some("server")),
        ("/bazel/bbb", Some(2), None, Some(1024), None),
        ("/bazel/aaa", None, None, Some(2048), None),
        (
            "/bazel/cache/repos/v1/content_addressable",
            None,
            None,
            Some(1024),
            None,
        ),
    ];
    for (event, (path, slot, branch, bytes, reason)) in events.iter().zip(expected) {
        let object = event.as_object().expect("object");
        assert_eq!(event["event"], "slot", "{event}");
        assert_eq!(event["path"], path, "{event}");
        assert_eq!(
            object.get("slot").and_then(serde_json::Value::as_u64),
            slot,
            "{event}"
        );
        assert_eq!(
            object.get("branch").and_then(|value| value.as_str()),
            branch,
            "{event}"
        );
        assert_eq!(
            object.get("disk_bytes").and_then(serde_json::Value::as_u64),
            bytes,
            "{event}"
        );
        assert_eq!(
            object.get("reason").and_then(|value| value.as_str()),
            reason,
            "{event}"
        );
        assert_eq!(object.contains_key("slot"), slot.is_some(), "{event}");
        assert_eq!(object.contains_key("branch"), branch.is_some(), "{event}");
        assert_eq!(
            object.contains_key("disk_bytes"),
            bytes.is_some(),
            "{event}"
        );
        assert_eq!(object.contains_key("reason"), reason.is_some(), "{event}");
    }
}

pub(super) fn run_prune_output(words: &[&str], pruned: &ops::Pruned) -> (i32, String) {
    let mut out = Vec::new();
    let code = prune_output(&mut out, &parsed(words), pruned).expect("written");
    (code, String::from_utf8(out).expect("utf8"))
}

#[test]
fn prune_output_exit_follows_apply_in_text_and_json() {
    let full = pruned();
    for (flags, code) in [
        (&[][..], 1i32),
        (&["--apply"], 0i32),
        (&["--output=json"], 1i32),
        (&["--output=json", "--apply"], 0i32),
    ] {
        let words: Vec<&str> = ["clean", "--disk"].iter().chain(flags).copied().collect();
        assert_eq!(run_prune_output(&words, &full).0, code, "{flags:?}");
    }
    let (code, text) = run_prune_output(&["clean", "--disk"], &full);
    assert_eq!(code, 1i32);
    assert_eq!(
        text,
        "kept output base of removed /moved (locked): /bazel/kkk\n\
         kept external worktree (detached) (recent): /agent\n\
         kept external worktree o (unmerged): /open\n\
         skipped slot 4 (busy): /cache/slots/4\n\
         skipped output base of free slot 2 (server): /bazel/sss\n\
         kept external worktree k (server): /kept\n\
         slot 3 idle 40 days, 100 B: /cache/slots/3\n\
         external worktree e, 200 B: /ext\n\
         output base of free slot 2, 1.0 KiB: /bazel/bbb\n\
         output base of removed /gone, 2.0 KiB: /bazel/aaa\n\
         repository cache downloads unused for 30 days, 2 entries, 1.0 KiB: /bazel/cache/repos/v1/content_addressable\n\
         dx clean: 4.3 KiB to reclaim; run `dx clean --disk --apply`\n"
    );
    let (applied_code, applied_text) = run_prune_output(&["clean", "--disk", "--apply"], &full);
    assert_eq!(applied_code, 0i32);
    assert!(
        applied_text.ends_with("dx clean: pruned 4.3 KiB\n"),
        "{applied_text}"
    );
    for words in [&["clean", "--disk"][..], &["clean", "--disk", "--apply"]] {
        let (empty_code, empty_text) = run_prune_output(words, &ops::Pruned::default());
        assert_eq!(empty_code, 0i32, "{words:?}");
        assert_eq!(empty_text, "dx clean: nothing to prune\n", "{words:?}");
    }
    for (words, mode) in [
        (&["clean", "--disk", "--output=json"][..], "check"),
        (&["clean", "--disk", "--output=json", "--apply"], "default"),
    ] {
        let (_, json) = run_prune_output(words, &full);
        let lines: Vec<serde_json::Value> = json
            .lines()
            .map(|line| serde_json::from_str(line).expect("json line"))
            .collect();
        assert_eq!(lines[0]["event"], "command_started", "{json}");
        assert_eq!(lines[0]["command"], "clean", "{json}");
        assert_eq!(lines[0]["mode"], mode, "{json}");
        assert_eq!(lines[1..], prune_events(&full)[..], "{json}");
    }
}

#[test]
fn old_downloads_name_the_age_that_selected_them() {
    let cache = PathBuf::from("/bazel/cache");
    let plan = built(|item0: &mut PrunePlan| {
        item0.downloads = vec![ops::PruneDownloads::new(7, 10, cache, Vec::new())];
    });
    assert_eq!(
        prune_lines(&plan),
        ["repository cache downloads unused for 7 days, 0 entries, 10 B: /bazel/cache"]
    );
}

#[test]
fn downloads_that_could_not_be_deleted_print_as_skipped() {
    let mut pruned = ops::Pruned::default();
    pruned
        .skipped_downloads
        .push(ops::PruneSkippedDownloads::new(
            PathBuf::from("/bazel/cache"),
            2,
            "cannot delete".into(),
        ));
    let (_, text) = run_prune_output(&["clean", "--disk", "--apply"], &pruned);
    assert_eq!(
        text,
        "skipped repository cache downloads (cannot delete), 2 entries: /bazel/cache\n\
         dx clean: pruned 0 B\n"
    );
    let events = prune_events(&pruned);
    assert_eq!(events[0]["action"], "prune_downloads");
    assert_eq!(events[0]["state"], "skipped");
    assert_eq!(events[0]["reason"], "cannot delete");
    assert_eq!(events[0]["entries"], 2u64);
}

#[test]
fn a_failed_delete_under_apply_exits_36_in_every_output() {
    let mut pruned = ops::Pruned::default();
    pruned
        .skipped_downloads
        .push(ops::PruneSkippedDownloads::new(
            PathBuf::from("/bazel/cache"),
            1,
            "cannot delete: permission denied".into(),
        ));
    for flags in [&[][..], &["--output=json"], &["-q"]] {
        let words: Vec<&str> = ["clean", "--disk", "--apply"]
            .iter()
            .chain(flags)
            .copied()
            .collect();
        assert_eq!(
            run_prune_output(&words, &pruned).0,
            dx_error::EXIT_INFRA,
            "{words:?}"
        );
    }
}
