use crate::host::Host as _;
use crate::host::Server;
use crate::ops;
use dx_error::code::ErrorCode;
use dx_path::state;
use std::fs;

use super::*;

#[test]
fn a_symlinked_cache_stops_the_server_of_a_released_slot() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    host.serve(82, &physical(&left_value.path));
    let _unused100 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release");
    assert_eq!(host.shutdown_paths().len(), 1);
    assert_eq!(host.servers(), Vec::<Server>::new());
}

#[test]
fn prune_ignores_untagged_and_symlinked_dirs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, path) = cache_fixture(&fixture, &host, &pool);
    fs::remove_dir_all(&cache).expect("remove");
    fs::create_dir_all(state::local_dir(&path).join("plain")).expect("plain");
    let real = fixture.cache.join("elsewhere");
    fs::create_dir_all(&real).expect("real");
    fs::write(
        real.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .expect("tag");
    dx_os_sys_core::fs::link_dir(&real, &state::local_dir(&path).join("link")).expect("link");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert!(plan.caches.is_empty(), "{:?}", plan.caches);
}

#[test]
fn prune_deletes_nothing_through_a_cache_dir_linked_after_the_plan() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let (cache, _, path) = cache_fixture(&fixture, &host, &pool);
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    assert_eq!(plan.caches.len(), 1);
    let shared = fixture.cache.join("shared");
    fs::rename(path.join(state::CACHE_DIR), &shared).expect("move");
    dx_os_sys_core::fs::link_dir(&shared, &path.join(state::CACHE_DIR)).expect("link");
    let applied =
        ops::prune_apply(&pool, &host, &plan, &pool.lock().expect("lock")).expect("apply");
    let reasons: Vec<&str> = applied
        .skipped_caches
        .iter()
        .map(|item| item.reason.as_ref())
        .collect();
    assert_eq!(reasons, ["busy"]);
    assert!(cache.exists(), "the shared directory keeps its entries");
}

#[test]
fn a_symlinked_cache_still_finds_the_slot_output_base_and_prune_deletes_it() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    let kept = bazel_dir(&roots, "aaa");
    fs::create_dir_all(&kept).expect("kept");
    host.roots.lock().expect("roots").push(roots);
    let me = who("s1", 10);
    let first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let real = physical(&first.path);
    assert_ne!(real, first.path);
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        real.to_string_lossy().as_bytes(),
    )
    .expect("kept marker");
    fs::write(kept.join("lock"), "").expect("lock");
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert!(plan.bases.is_empty(), "{:?}", plan.bases);
    let _unused232 = ops::release(&pool, &host, &me, &first.path, true).expect("release");
    fs::create_dir_all(&kept).expect("kept again");
    fs::write(
        kept.join("DO_NOT_BUILD_HERE"),
        real.to_string_lossy().as_bytes(),
    )
    .expect("kept marker again");
    fs::write(kept.join("lock"), "").expect("lock");
    host.advance(31 * DAY);
    host.disk_calls.lock().expect("disk").clear();
    let later_plan = ops::prune_plan(&pool, &host, ops::Trigger::LowDisk).expect("plan");
    assert_eq!(later_plan.slots.len(), 1);
    assert_eq!(later_plan.slots[0].bytes, 8192, "slot plus its output base");
    assert!(host.disk_paths().contains(&kept));
    let _unused233 =
        ops::prune_apply(&pool, &host, &later_plan, &pool.lock().expect("lock")).expect("apply");
    assert!(!first.path.exists());
    assert!(!real.exists());
    assert!(emptied(&kept), "the slot's output base goes with it");
}

#[test]
fn a_symlinked_cache_counts_the_output_base_in_list_disk() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let roots = fixture.cache.join("bazel-root");
    let base = bazel_dir(&roots, "aaa");
    fs::create_dir_all(&base).expect("base");
    fs::write(
        base.join("DO_NOT_BUILD_HERE"),
        physical(&added.path).to_string_lossy().as_bytes(),
    )
    .expect("marker");
    fs::write(base.join("lock"), "").expect("lock");
    host.roots.lock().expect("roots").push(roots);
    let listing = ops::list(&pool, &host, true).expect("list --disk");
    let slot = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert_eq!(slot.disk_bytes, Some(8192), "slot plus its output base");
}

#[test]
fn a_symlinked_cache_gives_the_same_session_its_branch_back() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let again = ops::add(&pool, &host, &who("s1", 10), &existing("feature/a")).expect("again");
    assert!(again.reused);
    assert_eq!(again.path, added.path);
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, ErrorCode::BranchHeld);
    assert!(refused.message.contains("slot 1"), "{}", refused.message);
    host.advance(ops::STOP_GRACE_SECS);
    host.alive.lock().expect("alive").clear();
    let taken = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect("takeover");
    assert_eq!(taken.path, added.path);
}

#[test]
fn a_symlinked_cache_sees_the_server_of_a_slot() {
    let fixture = Fixture::linked();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.servers.lock().expect("servers").push(Server {
        pid: 7,
        rss_bytes: 1,
        workspace: Some(physical(&added.path)),
        output_base: None,
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
    let listing = ops::list(&pool, &host, false).expect("list");
    let slot = listing
        .rows
        .iter()
        .find(|row| row.slot == Some(added.slot))
        .expect("slot row");
    assert!(slot.server);
}
