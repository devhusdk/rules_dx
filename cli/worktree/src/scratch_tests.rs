use super::host::{Host as _, Server};
use super::ops::{self, Reclaim};
use super::pool::Pool;
use crate::tests::*;
use alloc::sync::Arc;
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

fn server_for(pid: u32, base: &Path) -> Server {
    Server {
        pid,
        rss_bytes: 0,
        workspace: None,
        output_base: Some(base.to_path_buf()),
        output_user_root: None,
        heap_ceiling: None,
        install_base: None,
    }
}

fn new_host() -> FakeHost {
    let host = FakeHost::new();
    host.advance(2 * MONTH);
    host.live(10);
    host
}

fn add_slot(pool: &Pool, host: &FakeHost) -> (u32, PathBuf) {
    let added = ops::add(pool, host, &who("s1", 10), &create("feature/a")).expect("add");
    (added.slot, added.path)
}

fn free_slot(pool: &Pool, host: &FakeHost) -> (u32, PathBuf) {
    let (slot, path) = add_slot(pool, host);
    let _unused = ops::release(pool, host, &who("s1", 10), &path, true).expect("release");
    (slot, path)
}

fn root_base(fixture: &Fixture, host: &FakeHost, path: &Path) -> PathBuf {
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    output_base(&roots, "own", path)
}

fn reclaim_low(pool: &Pool, host: &FakeHost, keep: Option<u32>) -> Reclaim {
    host.script_space(&[LOW]);
    ops::reclaim_if_low(pool, host, keep)
        .expect("reclaim")
        .expect("low disk")
}

#[test]
fn low_disk_drops_a_free_slots_scratch_bases_with_its_other_bases_and_keeps_served_ones() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = new_host();
    let (slot, path) = free_slot(&pool, &host);
    let own = root_base(&fixture, &host, &path);
    let idle = scratch_base(&host, &path, "ob_idle", 0);
    let served = scratch_base(&host, &path, "ob_served", MONTH);
    host.servers
        .lock()
        .expect("servers")
        .push(server_for(70, &served));
    let reclaimed = reclaim_low(&pool, &host, None);
    let message = &reclaimed.warning.message;
    assert!(!own.exists(), "{message}");
    assert!(!idle.exists(), "{message}");
    assert!(served.exists(), "{message}");
    assert!(
        message.contains(&format!(
            "; removed the output bases of free slot(s) {slot};"
        )),
        "{message}"
    );
    assert!(!reclaimed.skipped, "{message}");
}

#[derive(Clone, Copy, Debug)]
enum Claim {
    Held,
    Busy,
    Leasing,
}

fn low_disk_drops_only_stale_idle_scratch_bases(claim: Claim) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = new_host();
    let (slot, path) = match claim {
        Claim::Held => add_slot(&pool, &host),
        Claim::Busy | Claim::Leasing => free_slot(&pool, &host),
    };
    let busy = matches!(claim, Claim::Busy).then(|| run_dx_in(&pool, slot));
    let keep = matches!(claim, Claim::Leasing).then_some(slot);
    let own = root_base(&fixture, &host, &path);
    let fresh = scratch_base(&host, &path, "ob_fresh", MONTH - DAY);
    let unknown = output_base(&path.join(".tmp"), "ob_unknown", &path);
    let served = scratch_base(&host, &path, "ob_served", MONTH);
    host.servers
        .lock()
        .expect("servers")
        .push(server_for(70, &served));
    let stale = scratch_base(&host, &path, "ob_stale", MONTH);
    let reclaimed = reclaim_low(&pool, &host, keep);
    drop(busy);
    let message = &reclaimed.warning.message;
    assert!(!stale.exists(), "{claim:?}: {message}");
    for kept in [&own, &fresh, &unknown, &served] {
        assert!(kept.exists(), "{claim:?}: {} {message}", kept.display());
    }
    assert!(
        message.contains("; removed 1 stale output base(s) inside a slot;"),
        "{claim:?}: {message}"
    );
    assert!(!message.contains("free slot(s)"), "{claim:?}: {message}");
}

#[test]
fn low_disk_drops_only_stale_idle_scratch_bases_of_a_held_slot() {
    low_disk_drops_only_stale_idle_scratch_bases(Claim::Held);
}

#[test]
fn low_disk_drops_only_stale_idle_scratch_bases_of_a_busy_slot() {
    low_disk_drops_only_stale_idle_scratch_bases(Claim::Busy);
}

#[test]
fn low_disk_drops_only_stale_idle_scratch_bases_of_a_leasing_slot() {
    low_disk_drops_only_stale_idle_scratch_bases(Claim::Leasing);
}

#[test]
fn a_server_that_starts_during_reclaim_keeps_its_scratch_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = new_host();
    let (_slot, path) = free_slot(&pool, &host);
    let first = scratch_base(&host, &path, "ob_a", 0);
    let second = scratch_base(&host, &path, "ob_b", 0);
    let servers = Arc::clone(&host.servers);
    let started = server_for(71, &second);
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
        servers.lock().expect("servers").push(started);
    }));
    let reclaimed = reclaim_low(&pool, &host, None);
    let message = &reclaimed.warning.message;
    assert!(!first.exists(), "{message}");
    assert!(second.exists(), "{message}");
    assert!(!message.contains("free slot(s)"), "{message}");
}

#[derive(Clone, Copy, Debug)]
enum Blind {
    UnknownServers,
    #[cfg(unix)]
    LinkedTmp,
    #[cfg(unix)]
    LinkThroughLinkedTmp,
    #[cfg(unix)]
    LinkedBaseDir,
}

#[test]
fn scratch_bases_are_kept_when_reclaim_cannot_vouch_for_them() {
    let blinds = [
        Blind::UnknownServers,
        #[cfg(unix)]
        Blind::LinkedTmp,
        #[cfg(unix)]
        Blind::LinkThroughLinkedTmp,
        #[cfg(unix)]
        Blind::LinkedBaseDir,
    ];
    for blind in blinds {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = new_host();
        let (_slot, path) = free_slot(&pool, &host);
        let stale = match blind {
            Blind::UnknownServers => {
                host.ps_missing.store(true, Ordering::SeqCst);
                scratch_base(&host, &path, "ob_stale", MONTH)
            }
            #[cfg(unix)]
            Blind::LinkedTmp => {
                let elsewhere = fixture.cache.join("elsewhere");
                std::fs::create_dir_all(&elsewhere).expect("elsewhere");
                std::os::unix::fs::symlink(&elsewhere, path.join(".tmp")).expect("link");
                scratch_base(&host, &path, "ob_stale", MONTH)
            }
            #[cfg(unix)]
            Blind::LinkThroughLinkedTmp => {
                let elsewhere = fixture.cache.join("elsewhere");
                std::fs::create_dir_all(&elsewhere).expect("elsewhere");
                std::os::unix::fs::symlink(&elsewhere, path.join(".tmp")).expect("link");
                let base = output_base(&path.join(".tmp"), "ob_stale", &path);
                linked::link_out(&path, &base);
                base
            }
            #[cfg(unix)]
            Blind::LinkedBaseDir => {
                let base = output_base(&fixture.cache.join("elsewhere"), "ob", &path);
                let alias = fixture.cache.join("alias");
                std::os::unix::fs::symlink(&base, &alias).expect("alias");
                linked::link_out(&path, &alias);
                base
            }
        };
        let reclaimed = reclaim_low(&pool, &host, None);
        assert!(stale.exists(), "{blind:?}: {}", reclaimed.warning.message);
        assert!(!reclaimed.removed, "{blind:?}");
    }
}

#[test]
fn low_disk_drops_serverless_orphans_below_an_output_root_only_when_servers_are_known() {
    for known in [true, false] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = new_host();
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let gone = fixture.cache.join("gone-ws");
        let present = fixture.cache.join("live-ws");
        std::fs::create_dir_all(&present).expect("workspace");
        let orphan = output_base(&roots.join("nested"), "ob_orphan", &gone);
        let served = output_base(&roots.join("nested"), "ob_served", &gone);
        let live = output_base(&roots.join("nested"), "ob_live", &present);
        let deep = output_base(&roots.join("a").join("b"), "ob_deep", &gone);
        host.servers
            .lock()
            .expect("servers")
            .push(server_for(70, &served));
        host.ps_missing.store(!known, Ordering::SeqCst);
        let reclaimed = reclaim_low(&pool, &host, None);
        let message = &reclaimed.warning.message;
        assert_eq!(orphan.exists(), !known, "{known}: {message}");
        for kept in [&served, &live, &deep] {
            assert!(kept.exists(), "{known}: {} {message}", kept.display());
        }
        assert_eq!(
            message.contains("; removed 1 orphaned output base(s);"),
            known,
            "{message}"
        );
    }
}

#[test]
fn low_disk_drops_stale_bases_two_levels_inside_any_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = new_host();
    let (_slot, path) = add_slot(&pool, &host);
    let stale_at = |dir: &Path, name: &str, idle: u64| {
        let base = output_base(dir, name, &path.join("fixture"));
        let _unused = host
            .base_used
            .lock()
            .expect("base used")
            .insert(base.clone(), host.now().saturating_sub(idle));
        base
    };
    let top = stale_at(&path, "ob_top", MONTH);
    let nested = stale_at(&path.join("out"), "ob_nested", MONTH);
    let fresh = stale_at(&path.join("out"), "ob_fresh", 0);
    let deep = stale_at(&path.join(".tmp").join("x"), "ob_deep", MONTH);
    let reclaimed = reclaim_low(&pool, &host, None);
    let message = &reclaimed.warning.message;
    assert!(!top.exists(), "{message}");
    assert!(!nested.exists(), "{message}");
    assert!(fresh.exists(), "{message}");
    assert!(deep.exists(), "{message}");
    assert!(
        message.contains("; removed 2 stale output base(s) inside a slot;"),
        "{message}"
    );
}

#[cfg(unix)]
mod linked {
    use super::*;

    pub(super) fn link_out(slot: &Path, base: &Path) {
        let out = base.join("execroot").join("_main").join("bazel-out");
        std::fs::create_dir_all(&out).expect("execroot");
        std::os::unix::fs::symlink(&out, slot.join("bazel-out")).expect("link");
    }

    fn linked_base(fixture: &Fixture, slot: &Path, name: &str) -> PathBuf {
        let base = output_base(&fixture.cache.join("elsewhere"), name, slot);
        link_out(slot, &base);
        base
    }

    #[derive(Clone, Copy, Debug)]
    enum Linked {
        Free,
        Held,
        Served,
    }

    #[test]
    fn low_disk_drops_a_linked_output_base_elsewhere_only_for_a_free_unserved_slot() {
        for linked in [Linked::Free, Linked::Held, Linked::Served] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let host = new_host();
            let (slot, path) = match linked {
                Linked::Held => add_slot(&pool, &host),
                Linked::Free | Linked::Served => free_slot(&pool, &host),
            };
            let base = linked_base(&fixture, &path, "ob");
            if matches!(linked, Linked::Served) {
                host.servers
                    .lock()
                    .expect("servers")
                    .push(server_for(70, &base));
            }
            let reclaimed = reclaim_low(&pool, &host, None);
            let message = &reclaimed.warning.message;
            let dropped = matches!(linked, Linked::Free);
            assert_eq!(base.exists(), !dropped, "{linked:?}: {message}");
            assert_eq!(
                message.contains(&format!(
                    "; removed the output bases of free slot(s) {slot};"
                )),
                dropped,
                "{linked:?}: {message}"
            );
        }
    }

    #[test]
    fn low_disk_keeps_a_free_slots_linked_base_that_belongs_to_another_live_workspace() {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = new_host();
        let (_slot, path) = free_slot(&pool, &host);
        let other = fixture.cache.join("other-ws");
        std::fs::create_dir_all(&other).expect("workspace");
        let base = output_base(&fixture.cache.join("elsewhere"), "ob", &other);
        link_out(&path, &base);
        let reclaimed = reclaim_low(&pool, &host, None);
        assert!(base.exists(), "{}", reclaimed.warning.message);
        assert!(!reclaimed.removed, "{}", reclaimed.warning.message);
    }
}
