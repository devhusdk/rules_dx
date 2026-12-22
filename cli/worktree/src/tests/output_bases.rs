use crate::host::{Host as _, Server};
use crate::ops;
use crate::pool::Pool;
use alloc::sync::Arc;
use core::sync::atomic::Ordering;
use dx_os_sys::fs::{is_link, link_dir, lock_output_base};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use super::sweep::at;
use super::*;

#[derive(Clone, Copy, Debug)]
enum Cleanup {
    LowDiskFree,
    LowDiskIdle,
    LowDiskOrphan,
    PruneFree,
    PruneOrphan,
    PruneSlot,
    Release,
    SweepFree,
    SweepOrphan,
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
        Cleanup::LowDiskFree | Cleanup::LowDiskIdle | Cleanup::LowDiskOrphan => {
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
        Cleanup::SweepFree | Cleanup::SweepOrphan => {
            let _swept = ops::sweep(pool, host);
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
    if !matches!(cleanup, Cleanup::LowDiskIdle | Cleanup::Release) {
        let _released = ops::release(&pool, &host, &me, &slot, true).expect("release");
    }
    host.advance(match cleanup {
        Cleanup::PruneSlot => 31 * DAY,
        Cleanup::LowDiskFree
        | Cleanup::LowDiskIdle
        | Cleanup::LowDiskOrphan
        | Cleanup::PruneFree
        | Cleanup::PruneOrphan
        | Cleanup::Release
        | Cleanup::SweepFree
        | Cleanup::SweepOrphan => DAY,
    });
    let workspace = match cleanup {
        Cleanup::LowDiskOrphan | Cleanup::PruneOrphan | Cleanup::SweepOrphan => {
            fixture.cache.join("gone")
        }
        Cleanup::LowDiskFree
        | Cleanup::LowDiskIdle
        | Cleanup::PruneFree
        | Cleanup::PruneSlot
        | Cleanup::Release
        | Cleanup::SweepFree => slot.clone(),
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
        Cleanup::LowDiskIdle,
        Cleanup::LowDiskOrphan,
        Cleanup::PruneFree,
        Cleanup::PruneOrphan,
        Cleanup::PruneSlot,
        Cleanup::Release,
        Cleanup::SweepFree,
        Cleanup::SweepOrphan,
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
fn a_cleanup_removes_only_the_link_of_a_linked_base_and_only_while_no_server_uses_it() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        for served in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
            let roots = fixture.cache.join("bazel-root");
            fs::create_dir_all(&roots).expect("roots");
            host.roots.lock().expect("roots").push(roots.clone());
            let target = output_base(
                &fixture.cache.join("elsewhere"),
                "a",
                &fixture.cache.join("gone"),
            );
            let link = roots.join("a");
            link_dir(&target, &link).expect("link");
            let _unused = host
                .base_used
                .lock()
                .expect("base used")
                .insert(link.clone(), host.now() - 8 * DAY);
            if served {
                host.servers.lock().expect("servers").push(Server {
                    pid: 71,
                    rss_bytes: 0,
                    workspace: None,
                    output_base: Some(target.clone()),
                    output_user_root: None,
                    heap_ceiling: None,
                    install_base: None,
                });
            }
            clean_up(cleanup, &pool, &host, &fixture.main);
            assert_eq!(is_link(&link), served, "{cleanup:?}");
            assert!(
                target.join("external").exists() && target.join("DO_NOT_BUILD_HERE").exists(),
                "{cleanup:?} served: {served}"
            );
        }
    }
}

#[test]
fn no_cleanup_drops_an_install_base_that_a_server_may_use() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        for (contained, kept) in [(false, 1), (true, 2)] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
            host.contained.store(contained, Ordering::SeqCst);
            let roots = fixture.cache.join("bazel-root");
            host.roots.lock().expect("roots").push(roots.clone());
            let unused = at(host.now() - 8 * DAY);
            let bases = ["a", "b"].map(|name| install_base_at(&roots, name, unused));
            let servers = Arc::clone(&host.servers);
            let started = bases.clone();
            *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
                let mut running = servers.lock().expect("servers");
                for (pid, base) in (71..).zip(started) {
                    running.push(Server {
                        pid,
                        rss_bytes: 0,
                        workspace: None,
                        output_base: None,
                        output_user_root: None,
                        heap_ceiling: None,
                        install_base: Some(base),
                    });
                }
            }));
            clean_up(cleanup, &pool, &host, &fixture.main);
            assert_eq!(
                bases.iter().filter(|base| base.exists()).count(),
                kept,
                "{cleanup:?} contained: {contained}: only the base being deleted when the servers \
                 start goes, and none where dx cannot see the servers of the host"
            );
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

#[derive(Clone, Copy, Debug)]
enum Use {
    Asking,
    Built,
    Entered,
    None,
    Served,
    Unknown,
}

fn low_disk_and_a_held_slot(used: Use) {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (path, base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let slot = pool.slot_of(&path).expect("slot");
    host.advance(ops::RELEASE_IDLE_SECS);
    match used {
        Use::Built => {
            let _before = host
                .base_used
                .lock()
                .expect("base used")
                .insert(base.clone(), host.now() - 60);
        }
        Use::Entered => host.occupy(&path.join("cli")),
        Use::Served => host.servers.lock().expect("servers").push(Server {
            pid: 71,
            rss_bytes: 0,
            workspace: None,
            output_base: Some(base.clone()),
            output_user_root: None,
            heap_ceiling: None,
            install_base: None,
        }),
        Use::Unknown => host.blind.store(true, Ordering::SeqCst),
        Use::Asking | Use::None => {}
    }
    let keep = matches!(used, Use::Asking).then_some(slot);
    host.script_space(&[LOW]);
    let reclaimed = ops::reclaim_if_low(&pool, &host, keep)
        .expect("reclaim")
        .expect("low disk");
    let dropped = matches!(used, Use::None);
    let message = &reclaimed.message;
    assert_eq!(emptied(&base), dropped, "{used:?}: {message}");
    assert_eq!(
        message.contains("; nothing to reclaim;"),
        !dropped,
        "{used:?}: {message}"
    );
    assert_eq!(
        message.contains(&format!(
            "; removed the output bases of slot(s) {slot} idle for 8 hours;"
        )),
        dropped,
        "{used:?}: {message}"
    );
    assert!(slot_held(&pool, &path), "{used:?}: the lease stays");
}

#[test]
fn low_disk_drops_the_base_of_a_held_slot_nothing_used_for_eight_hours() {
    for used in [
        Use::Asking,
        Use::Built,
        Use::Entered,
        Use::None,
        Use::Served,
        Use::Unknown,
    ] {
        low_disk_and_a_held_slot(used);
    }
}

#[test]
fn low_disk_drops_the_longest_idle_base_first_and_stops_once_there_is_room() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let (_, newer) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (_, older) = held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    host.advance(3 * DAY);
    for (base, idle) in [(&newer, DAY), (&older, 2 * DAY)] {
        let _before = host
            .base_used
            .lock()
            .expect("base used")
            .insert(base.clone(), host.now() - idle);
    }
    host.script_space(&[LOW, LOW, OK]);
    let _reclaimed = ops::reclaim_if_low(&pool, &host, None)
        .expect("reclaim")
        .expect("low disk");
    assert!(emptied(&older));
    assert!(!emptied(&newer), "the disk has room again");
}

#[test]
fn the_sweep_drops_the_bases_of_free_slots_while_the_disk_has_room() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
    let (free, free_base) = held_slot_with_base(&fixture, &host, &pool, "feature/a", "s1", 10);
    let (entered, entered_base) =
        held_slot_with_base(&fixture, &host, &pool, "feature/b", "s2", 20);
    let (_, held_base) = held_slot_with_base(&fixture, &host, &pool, "feature/c", "s3", 30);
    for path in [&free, &entered] {
        let mut record = pool
            .record(pool.slot_of(path).expect("slot"))
            .expect("record");
        record.free();
        pool.write(&record).expect("free");
    }
    host.occupy(&entered.join("cli"));
    host.advance(DAY);
    host.script_space(&[OK]);
    let warning = ops::sweep(&pool, &host).expect("a sweep message");
    assert_eq!(
        warning.message,
        format!(
            "removed the output bases of free slot(s) {}",
            pool.slot_of(&free).expect("slot")
        )
    );
    assert!(emptied(&free_base));
    assert!(!emptied(&entered_base), "a process works in that slot");
    assert!(!emptied(&held_base), "a held slot keeps its base");
}
