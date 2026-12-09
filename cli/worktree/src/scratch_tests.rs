use super::host::{Host as _, Server};
use super::ops::{self, Reclaim};
use super::pool::Pool;
use crate::tests::*;
use core::sync::atomic::Ordering;
use std::path::{Path, PathBuf};

const MONTH: u64 = 30 * DAY;

fn scratch_base(host: &FakeHost, slot: &Path, name: &str, idle: u64) -> PathBuf {
    let base = output_base(&slot.join(".tmp"), name, &slot.join("fixture"));
    let _unused = host
        .base_used
        .lock()
        .expect("base used")
        .insert(base.clone(), host.now().saturating_sub(idle));
    base
}

fn serve_base(host: &FakeHost, pid: u32, base: &Path) {
    host.servers.lock().expect("servers").push(Server {
        pid,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(base.to_path_buf()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    });
}

fn free_slot(pool: &Pool, host: &FakeHost, branch: &str) -> PathBuf {
    let me = who("s1", 10);
    let added = ops::add(pool, host, &me, &create(branch)).expect("add");
    let _unused = ops::release(pool, host, &me, &added.path, true).expect("release");
    added.path
}

fn reclaim_low(pool: &Pool, host: &FakeHost) -> Reclaim {
    host.script_space(&[LOW]);
    ops::reclaim_if_low(pool, host, None)
        .expect("reclaim")
        .expect("low disk")
}

#[test]
fn low_disk_drops_a_free_slots_scratch_base_and_keeps_one_a_server_runs() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let path = free_slot(&pool, &host, "feature/a");
    let idle = scratch_base(&host, &path, "ob_idle", 0);
    let served = scratch_base(&host, &path, "ob_served", MONTH);
    serve_base(&host, 70, &served);
    let reclaimed = reclaim_low(&pool, &host);
    let message = &reclaimed.warning.message;
    assert!(!idle.exists(), "{message}");
    assert!(served.exists(), "{message}");
    let slot = pool.slot_of(&path).expect("slot");
    assert!(
        message.contains(&format!("removed the output bases of free slot(s) {slot};")),
        "{message}"
    );
}

#[derive(Clone, Copy, Debug)]
enum Claim {
    Held,
    Busy,
}

#[test]
fn low_disk_drops_only_stale_scratch_bases_of_a_held_or_busy_slot() {
    for claim in [Claim::Held, Claim::Busy] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.advance(2 * MONTH);
        host.live(10);
        let me = who("s1", 10);
        let path = ops::add(&pool, &host, &me, &create("feature/a"))
            .expect("add")
            .path;
        let busy = match claim {
            Claim::Held => None,
            Claim::Busy => {
                let _unused = ops::release(&pool, &host, &me, &path, true).expect("release");
                Some(run_dx_in(&pool, pool.slot_of(&path).expect("slot")))
            }
        };
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let own = output_base(&roots, "own", &path);
        let fresh = scratch_base(&host, &path, "ob_fresh", MONTH - DAY);
        let unknown = output_base(&path.join(".tmp"), "ob_unknown", &path);
        let stale = scratch_base(&host, &path, "ob_stale", MONTH);
        let reclaimed = reclaim_low(&pool, &host);
        drop(busy);
        let message = &reclaimed.warning.message;
        assert!(!stale.exists(), "{claim:?}: {message}");
        assert!(fresh.exists(), "{claim:?}: {message}");
        assert!(
            unknown.exists(),
            "{claim:?}: a base with no last use is not stale"
        );
        assert!(
            own.exists(),
            "{claim:?}: the slot keeps its own output base"
        );
        assert!(
            message.contains("removed 1 orphaned output base(s);"),
            "{claim:?}: {message}"
        );
    }
}

#[test]
fn low_disk_keeps_scratch_bases_when_the_server_list_is_unknown() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.advance(2 * MONTH);
    host.live(10);
    let path = free_slot(&pool, &host, "feature/a");
    let stale = scratch_base(&host, &path, "ob_stale", MONTH);
    host.ps_missing.store(true, Ordering::SeqCst);
    let reclaimed = reclaim_low(&pool, &host);
    assert!(stale.exists(), "{}", reclaimed.warning.message);
    assert!(!reclaimed.removed);
}
