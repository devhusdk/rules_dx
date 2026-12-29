use crate::hook;
use crate::hook::Guard;
use crate::ops;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn an_add_writes_no_git_config_or_git_hook_into_the_main_checkout() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let config = fs::read(fixture.main.join(".git/config")).expect("config");
    let _unused252 = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    assert_eq!(
        fs::read(fixture.main.join(".git/config")).expect("config"),
        config
    );
    assert!(
        !fixture
            .main
            .join(".git/hooks/reference-transaction")
            .exists()
    );
}

#[test]
fn bazel_clean_is_refused_only_in_a_slot() {
    let fixture = Fixture::new();
    drop(dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["config", "dx.primary", "protected"],
    ));
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let words = |line: &str| {
        line.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for args in ["build //:all", "--output_base=/x build //...", "shutdown"] {
        assert_eq!(
            crate::bazel::refusal(&added.path, &words(args)),
            None,
            "{args}"
        );
        assert_eq!(
            crate::bazel::refusal(&fixture.main, &words(args)),
            None,
            "{args}"
        );
    }
    for args in [
        "clean",
        "--output_base=/x clean --async",
        "--output_base /x clean",
        "--host_jvm_args -Xmx1g clean",
    ] {
        assert_eq!(
            crate::bazel::refusal(&added.path, &words(args)),
            Some(crate::bazel::SLOT_CLEAN),
            "{args}"
        );
        assert_eq!(
            crate::bazel::refusal(&fixture.main, &words(args)),
            None,
            "{args}"
        );
    }
}

#[test]
fn the_guard_tips_but_never_blocks_in_the_main_checkout() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let input = |cwd: &Path, command: &str| {
        serde_json::json!({
            "cwd": cwd, "session_id": "s1",
            "tool_input": {"command": command},
        })
    };
    let specific =
        |request: &serde_json::Value| match hook::guard(request, &who("s1", 10), &|_| None) {
            Guard::Rewrite(output) => output.get("hookSpecificOutput").cloned(),
            Guard::Allow => None,
            Guard::Block(line) => Some(serde_json::json!({ "blocked": line })),
        };
    let tip = Some(serde_json::json!({
        "hookEventName": "PreToolUse",
        "additionalContext": hook::MAIN_CHECKOUT_TIP,
    }));
    for command in [
        "git commit -m x",
        "git checkout x",
        "bazel build //x",
        "tools/dx test //x",
    ] {
        assert_eq!(specific(&input(&fixture.main, command)), tip, "{command}");
        assert_eq!(specific(&input(&added.path, command)), None, "{command}");
    }
    for command in ["git status", "ls", "tools/dx worktree list"] {
        assert_eq!(specific(&input(&fixture.main, command)), None, "{command}");
    }
    let mut cursor = input(&fixture.main, "tools/dx test //x");
    cursor["cursor_version"] = serde_json::json!("1");
    let merged = specific(&cursor).expect("rewrite");
    assert_eq!(
        merged.get("additionalContext"),
        Some(&serde_json::json!(hook::MAIN_CHECKOUT_TIP))
    );
    assert!(
        merged
            .pointer("/updatedInput/command")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|command| command.ends_with("\ntools/dx test //x")),
        "{merged}"
    );
    let edit = serde_json::json!({
        "cwd": fixture.main,
        "tool_name": "Edit",
        "tool_input": {"file_path": "a.txt"},
    });
    assert_eq!(hook::guard(&edit, &who("s1", 1), &|_| None), Guard::Allow);
    let commit = input(&fixture.main, "git commit -m x");
    let cloud = |name: &str| (name == "CLAUDE_CODE_REMOTE").then(|| "true".to_owned());
    assert_eq!(
        hook::guard_with(&commit, &who("s1", 10), &|_| None, &cloud),
        Guard::Allow
    );
}

#[test]
fn prune_drops_bazel_versions_no_checkout_names() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "fork/9.4.0-dx14\n");
    let pinned = bazel_binary(&home, "fork", "9.4.0-dx14", "aa");
    let old = bazel_binary(&home, "fork", "9.4.0-dx13", "bb");
    let upstream = bazel_binary(&home, "bazelbuild", "8.1.0", "cc");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![old.clone(), upstream.clone()]);
    assert!(old.exists(), "a dry run deletes nothing");
    let _unused1 = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert!(pinned.join("bin/bazel").exists());
    assert!(!old.exists() && !upstream.exists());
    assert!(
        !home
            .join("downloads/metadata/bazelbuild/bazel-8.1.0-linux-x86_64")
            .exists(),
        "bazelisk downloads a dropped version again"
    );
    assert_eq!(
        bazel_rows(&ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan")),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn a_bazel_version_that_cannot_be_deleted_is_listed_again() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    host.stick(&old);
    let failed = ops::prune(&pool, &host, true, false, None).expect("apply");
    assert_eq!(failed.skipped_bases.len(), 1);
    assert_eq!(
        bazel_rows(&ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan")),
        vec![old.clone()]
    );
    host.unstick();
    let _unused = ops::prune(&pool, &host, true, false, None).expect("retry");
    assert!(!old.exists());
}

#[test]
fn every_checkout_of_every_pool_keeps_its_bazel_version() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let me = who("s1", 10);
    host.live(10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a")).expect("add");
    fs::write(slot.path.join(".bazelversion"), "9.2.0\n").expect("slot pin");
    let main_pin = bazel_binary(&home, "bazelbuild", "9.1.0", "aa");
    let slot_pin = bazel_binary(&home, "bazelbuild", "9.2.0", "bb");
    let unnamed = bazel_binary(&home, "bazelbuild", "9.3.0", "cc");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![unnamed]);
    assert!(main_pin.exists() && slot_pin.exists());
    fs::remove_file(slot.path.join(".bazelversion")).expect("unpin");
    let latest = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(
        bazel_rows(&latest),
        vec![slot_pin],
        "no .bazelversion keeps the newest release"
    );
    fs::write(slot.path.join(".bazelversion"), "last_green\n").expect("unknown pin");
    let unknown = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(
        bazel_rows(&unknown).is_empty(),
        "a version dx cannot resolve keeps every binary"
    );
}

#[test]
fn prune_apply_keeps_a_bazel_version_pinned_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![old.clone()]);
    fs::write(fixture.main.join(".bazelversion"), "9.0.0\n").expect("repin");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_bases.len(), 1);
    assert_eq!(applied.skipped_bases[0].reason, "pinned");
    assert!(old.join("bin/bazel").exists());
}

#[test]
fn reclaim_drops_unpinned_bazel_versions_while_the_disk_is_low() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let pinned = bazel_binary(&home, "bazelbuild", "9.1.0", "aa");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    host.script_space(&[OK]);
    assert!(
        ops::reclaim_if_low(&pool, &host, None)
            .expect("reclaim")
            .is_none()
    );
    assert!(old.exists());
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low");
    assert!(!old.exists());
    assert!(pinned.exists());
    assert!(
        reclaimed
            .message
            .contains("removed 1 Bazel version(s) no checkout names"),
        "{}",
        reclaimed.message
    );
}

#[test]
fn an_unreadable_bazelisk_download_keeps_every_version_and_is_named() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
    let old = bazel_binary(&home, "bazelbuild", "9.0.0", "bb");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&plan), vec![old.clone()]);
    let unread = bazel_metadata(&home, "bazelbuild", "8.0.0");
    fs::write(&unread, b"\xff").expect("not UTF-8");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    assert_eq!(applied.skipped_bases.len(), 1);
    assert_eq!(applied.skipped_bases[0].reason, "unreadable");
    let latest = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(bazel_rows(&latest), Vec::<PathBuf>::new());
    let kept: Vec<(&Path, &str)> = latest
        .kept_bases
        .iter()
        .map(|base| (base.dir.as_path(), base.reason.as_ref()))
        .collect();
    assert_eq!(kept, [(unread.as_path(), "unreadable")]);
    let named = format!(
        "kept every Bazel version, because dx cannot read {}",
        unread.display()
    );
    let swept = ops::sweep(&pool, &host).expect("a sweep message");
    assert!(swept.message.contains(&named), "{}", swept.message);
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low");
    assert!(reclaimed.message.contains(&named), "{}", reclaimed.message);
    assert!(old.exists());
}
