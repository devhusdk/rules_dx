use crate::hook;
use crate::ops;
use crate::pool::Record;
use dx_error::code::ErrorCode;
use std::path::PathBuf;

use super::*;

#[test]
fn list_disk_stops_at_the_next_measure_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused235 = two_stale_slots(&pool, &host);
    host.stop_after(1, 15);
    let error = ops::list(&pool, &host, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.code, ErrorCode::Cancelled);
    assert_eq!(error.exit(), 143i32);
    assert_eq!(host.disk_paths().len(), 1);
}

#[test]
fn list_disk_measures_nothing_when_a_signal_came_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused236 = two_stale_slots(&pool, &host);
    host.stop_after(0, 15);
    let error = ops::list(&pool, &host, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(host.disk_paths(), Vec::<PathBuf>::new());
}

#[test]
fn prune_plan_stops_measuring_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let _unused237 = two_stale_slots(&pool, &host);
    host.stop_after(1, 15);
    let error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
    assert_eq!(host.disk_paths().len(), 1);
    host.disk_calls.lock().expect("disk").clear();
    host.stop_after(0, 2);
    let plan_error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(plan_error.signal, Some(2i32));
    assert_eq!(host.disk_paths(), Vec::<PathBuf>::new());
}

#[test]
fn prune_apply_deletes_nothing_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let paths = two_stale_slots(&pool, &host);
    let roots = fixture.cache.join("bazel-root");
    let base = output_base(&roots, "slot-base", &paths[0]);
    host.roots.lock().expect("roots").push(roots);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(plan.slots.len(), 2);
    host.stop_after(0, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert!(paths.iter().all(|path| path.exists()));
    assert!(!emptied(&base));
    drop(pool.lock().expect("lock is free again"));
}

#[test]
fn prune_apply_keeps_a_slot_whose_shutdown_was_interrupted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let paths = two_stale_slots(&pool, &host);
    host.serve(80, &paths[0]);
    host.stubborn(80);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    host.stop_after_shutdowns(1, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
    assert!(paths.iter().all(|path| path.exists()));
    assert!(pool.records().iter().all(|record| !record.health.broken));
    assert_eq!(pool.records().len(), 2);
    assert!(listed(&fixture.main, &paths[0]).is_some());
}

#[test]
fn release_keeps_the_lease_when_the_shutdown_was_interrupted() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.serve(80, &left_value.path);
    host.stubborn(80);
    host.stop_after_shutdowns(1, 15);
    let error = ops::release(&pool, &host, &me, &left_value.path, true).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert!(pool.records().iter().all(|record| record.held));
    assert_eq!(
        dx_test_git::git_ok(
            &left_value.path,
            &left_value.path,
            &["branch", "--show-current"]
        ),
        "feature/a"
    );
    let listed = dx_test_git::git_ok(
        &fixture.main,
        &fixture.main,
        &["worktree", "list", "--porcelain"],
    );
    assert!(!listed.contains("dx: free"));
}

#[test]
fn add_stops_before_fetching_when_a_signal_came_first() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.stop_after(0, 2);
    let error = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect_err("stopped");
    assert_eq!(error.signal, Some(2i32));
    assert_eq!(pool.records(), Vec::<Record>::new());
}

#[test]
fn plain_list_stops_while_classifying_a_gone_holder() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let _unused238 = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.kill(10);
    host.stop_after(0, 15);
    let error = ops::list(&pool, &host, false).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    assert_eq!(error.exit(), 143i32);
}

#[test]
fn hook_create_exits_with_the_signal_when_stopped() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.stop_after(0, 15);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let error = hook::create(&pool, &host, &who("s1", 10), &input).expect_err("stopped");
    assert_eq!(error.exit(), 143i32);
}

#[test]
fn prune_apply_deletes_no_downloads_after_a_signal() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, roots) = download_host(&fixture);
    let old = download(&roots, "old", &[("file", STALE)]);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(entry_dirs(&plan), vec![old.clone()]);
    host.stop_after(0, 15);
    let error =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect_err("stopped");
    assert_eq!(error.signal, Some(15i32));
    let plan_error = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect_err("stopped");
    assert_eq!(plan_error.signal, Some(15i32));
    assert!(old.exists());
}
