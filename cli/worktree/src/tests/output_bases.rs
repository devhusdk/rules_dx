use crate::host::Server;
use crate::ops;
use crate::pool::Pool;
use alloc::sync::Arc;
use core::sync::atomic::Ordering;
use dx_os_sys::fs::lock_output_base;
use std::path::Path;
use std::sync::Mutex;

use super::*;

#[derive(Clone, Copy, Debug)]
enum Cleanup {
    LowDiskFree,
    LowDiskOrphan,
    PruneFree,
    PruneOrphan,
    PruneSlot,
    Release,
    Sweep,
}

#[derive(Clone, Copy, Debug)]
enum Late {
    Client,
    Container,
    HiddenServer,
    Server,
}

fn clean_up(cleanup: Cleanup, pool: &Pool, host: &FakeHost, slot: &Path) {
    match cleanup {
        Cleanup::LowDiskFree | Cleanup::LowDiskOrphan => {
            host.script_space(&[LOW]);
            let _reclaimed = ops::reclaim_if_low(pool, host, None)
                .expect("reclaim")
                .expect("low disk");
        }
        Cleanup::PruneFree => {
            let _pruned = ops::prune(pool, host, true, true, None).expect("prune");
        }
        Cleanup::PruneOrphan | Cleanup::PruneSlot => {
            let _pruned = ops::prune(pool, host, true, false, None).expect("prune");
        }
        Cleanup::Release => {
            let _released = ops::release(pool, host, &who("s1", 10), slot, true).expect("release");
        }
        Cleanup::Sweep => {
            let _swept = ops::sweep(pool, host).expect("a sweep message");
        }
    }
}

fn a_base_taken_during_the_cleanup_stays(cleanup: Cleanup, late: Late) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    host.live(10);
    let roots = fixture.main.with_file_name("base-roots");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let slot = ops::add(&pool, &host, &me, &create("feature/a"))
        .expect("add")
        .path;
    if !matches!(cleanup, Cleanup::Release) {
        let _released = ops::release(&pool, &host, &me, &slot, true).expect("release");
    }
    host.advance(match cleanup {
        Cleanup::PruneSlot => 31 * DAY,
        Cleanup::LowDiskFree
        | Cleanup::LowDiskOrphan
        | Cleanup::PruneFree
        | Cleanup::PruneOrphan
        | Cleanup::Release
        | Cleanup::Sweep => DAY,
    });
    let workspace = match cleanup {
        Cleanup::LowDiskOrphan | Cleanup::PruneOrphan | Cleanup::Sweep => {
            fixture.cache.join("gone")
        }
        Cleanup::LowDiskFree | Cleanup::PruneFree | Cleanup::PruneSlot | Cleanup::Release => {
            slot.clone()
        }
    };
    let idle = orphan_base(&host, &roots, "a", &workspace);
    let taken = orphan_base(&host, &roots, "b", &workspace);
    host.contained
        .store(matches!(late, Late::HiddenServer), Ordering::SeqCst);
    let client = Arc::new(Mutex::new(None));
    let servers = Arc::clone(&host.servers);
    let occupied = Arc::clone(&host.occupied);
    let holder = Arc::clone(&client);
    let base = taken.clone();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || match late {
        Late::Client => {
            let lock = lock_output_base(&base).expect("lock");
            assert!(lock.is_some(), "nothing else holds the lock yet");
            *holder.lock().expect("client") = lock;
        }
        Late::Container => occupied.lock().expect("occupied").push(base),
        Late::HiddenServer => name_a_server(&base),
        Late::Server => servers.lock().expect("servers").push(Server {
            pid: 71,
            rss_bytes: 0,
            workspace: None,
            output_base: Some(base),
            output_user_root: None,
            heap_ceiling: None,
            install_base: None,
        }),
    }));
    clean_up(cleanup, &pool, &host, &slot);
    assert!(emptied(&idle), "{cleanup:?} {late:?}");
    assert!(
        taken.join("external").exists() && taken.join("DO_NOT_BUILD_HERE").exists(),
        "{cleanup:?} {late:?}"
    );
    drop(client);
}

#[test]
fn no_cleanup_touches_a_base_that_a_client_or_server_takes_meanwhile() {
    for cleanup in [
        Cleanup::LowDiskFree,
        Cleanup::LowDiskOrphan,
        Cleanup::PruneFree,
        Cleanup::PruneOrphan,
        Cleanup::PruneSlot,
        Cleanup::Release,
        Cleanup::Sweep,
    ] {
        for late in [
            Late::Client,
            Late::Container,
            Late::HiddenServer,
            Late::Server,
        ] {
            a_base_taken_during_the_cleanup_stays(cleanup, late);
        }
    }
}

#[test]
fn the_base_of_a_crashed_server_goes_only_where_dx_sees_the_host() {
    for (contained, crashed, goes) in [
        (false, true, true),
        (true, true, false),
        (true, false, true),
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        host.contained.store(contained, Ordering::SeqCst);
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let base = orphan_base(&host, &roots, "a", &fixture.cache.join("gone"));
        if crashed {
            name_a_server(&base);
        }
        let _pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
        assert_eq!(
            emptied(&base),
            goes,
            "contained: {contained}, crashed: {crashed}"
        );
    }
}
