use crate::host::{Host as _, Server, UnseenServers};
use crate::ops;
use crate::pool::Pool;
use alloc::sync::Arc;
use core::slice;
use core::sync::atomic::Ordering;
use dx_os_sys::fs::{is_link, link_dir, lock_output_base, remove_install_base};
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Mutex;
use std::time;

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
    ContainerServer,
    HiddenServer,
    NoProcessList,
    Server,
    UnreadServer,
    VirtualMachineServer,
}

fn clean_up(
    cleanup: Cleanup,
    pool: &Pool,
    host: &FakeHost,
    slot: &Path,
) -> Vec<ops::PruneKeptBase> {
    match cleanup {
        Cleanup::LowDiskFree | Cleanup::LowDiskIdle | Cleanup::LowDiskOrphan => {
            host.script_space(&[LOW]);
            let _reclaimed = ops::reclaim_if_low(pool, host, None)
                .expect("reclaim")
                .expect("low disk");
        }
        Cleanup::PruneFree => {
            return ops::prune(pool, host, true, true, None)
                .expect("prune")
                .skipped_bases;
        }
        Cleanup::PruneOrphan | Cleanup::PruneSlot => {
            return ops::prune(pool, host, true, false, None)
                .expect("prune")
                .skipped_bases;
        }
        Cleanup::Release => {
            let _released = ops::release(pool, host, &who("s1", 10), slot, true).expect("release");
        }
        Cleanup::SweepFree | Cleanup::SweepOrphan => {
            let _swept = ops::sweep(pool, host);
        }
    }
    Vec::new()
}

struct Prepared {
    fixture: Fixture,
    host: FakeHost,
    pool: Pool,
    roots: PathBuf,
    slot: PathBuf,
    workspace: PathBuf,
}

fn prepared(cleanup: Cleanup) -> Prepared {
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
    Prepared {
        fixture,
        host,
        pool,
        roots,
        slot,
        workspace,
    }
}

fn server_on(output_base: Option<PathBuf>, install_base: Option<PathBuf>) -> Server {
    Server {
        pid: 71,
        rss_bytes: 0,
        workspace: None,
        output_base,
        output_user_root: None,
        heap_ceiling: None,
        install_base,
    }
}

fn in_a_container(dir: &Path) -> PathBuf {
    Path::new("/root/.cache/bazel/_bazel_root").join(dir.file_name().expect("name"))
}

fn a_base_taken_during_the_cleanup_stays(cleanup: Cleanup, late: Late) {
    let Prepared {
        fixture: _fixture,
        host,
        pool,
        roots,
        slot,
        workspace,
    } = prepared(cleanup);
    let idle = orphan_base(&host, &roots, "a", &workspace);
    let taken = orphan_base(&host, &roots, "b", &workspace);
    *host.unseen.lock().expect("unseen") = match late {
        Late::HiddenServer => UnseenServers::Any,
        Late::VirtualMachineServer => UnseenServers::InLinuxContainers,
        Late::Client
        | Late::Container
        | Late::ContainerServer
        | Late::NoProcessList
        | Late::Server
        | Late::UnreadServer => UnseenServers::None,
    };
    let orphan = matches!(
        cleanup,
        Cleanup::LowDiskOrphan | Cleanup::PruneOrphan | Cleanup::SweepOrphan
    );
    let client = Arc::new(Mutex::new(None));
    let hidden = Arc::clone(&host.hidden);
    let servers = Arc::clone(&host.servers);
    let occupied = Arc::clone(&host.occupied);
    let ps_missing = Arc::clone(&host.ps_missing);
    let holder = Arc::clone(&client);
    let base = taken.clone();
    *host.on_remove.lock().expect("hook") = Some(Box::new(move || match late {
        Late::Client => {
            let lock = lock_output_base(&base).expect("lock");
            assert!(lock.is_some(), "nothing else holds the lock yet");
            *holder.lock().expect("client") = lock;
        }
        Late::Container => occupied.lock().expect("occupied").push(base),
        Late::ContainerServer => servers
            .lock()
            .expect("servers")
            .push(server_on(Some(in_a_container(&base)), None)),
        Late::HiddenServer => name_a_server(&base),
        Late::NoProcessList => ps_missing.store(true, Ordering::SeqCst),
        Late::Server => servers
            .lock()
            .expect("servers")
            .push(server_on(Some(base), None)),
        Late::UnreadServer => {
            name_a_server(&base);
            let _new = hidden.lock().expect("hidden").insert(71);
        }
        Late::VirtualMachineServer => {
            name_a_server(&base);
            // Why: an orphan stays without this sign too, because its workspace can be a path in a container.
            if !orphan {
                fs::write(base.join("server").join("server.starttime"), "1").expect("start time");
            }
        }
    }));
    let _skipped = clean_up(cleanup, &pool, &host, &slot);
    // Why: prune deletes the slot before its output bases, so the process list has failed for both.
    let failed_first = matches!((cleanup, late), (Cleanup::PruneSlot, Late::NoProcessList));
    assert_eq!(emptied(&idle), !failed_first, "{cleanup:?} {late:?}");
    assert!(
        taken.join("external").exists() && taken.join("DO_NOT_BUILD_HERE").exists(),
        "{cleanup:?} {late:?}"
    );
    drop(client);
}

fn every_base_taken_during_the_cleanup_stays(cleanup: Cleanup) {
    for late in [
        Late::Client,
        Late::Container,
        Late::ContainerServer,
        Late::HiddenServer,
        Late::NoProcessList,
        Late::Server,
        Late::UnreadServer,
        Late::VirtualMachineServer,
    ] {
        a_base_taken_during_the_cleanup_stays(cleanup, late);
    }
}

#[test]
fn low_disk_leaves_a_base_of_a_free_slot_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::LowDiskFree);
}

#[test]
fn low_disk_leaves_a_base_of_an_idle_slot_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::LowDiskIdle);
}

#[test]
fn low_disk_leaves_an_orphan_base_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::LowDiskOrphan);
}

#[test]
fn prune_leaves_a_base_of_a_free_slot_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::PruneFree);
}

#[test]
fn prune_leaves_an_orphan_base_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::PruneOrphan);
}

#[test]
fn prune_leaves_a_base_of_a_slot_it_deletes_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::PruneSlot);
}

#[test]
fn release_leaves_a_base_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::Release);
}

#[test]
fn the_sweep_leaves_a_base_of_a_free_slot_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::SweepFree);
}

#[test]
fn the_sweep_leaves_an_orphan_base_that_is_taken_meanwhile() {
    every_base_taken_during_the_cleanup_stays(Cleanup::SweepOrphan);
}

#[derive(Clone, Copy, Debug)]
enum Linked {
    FromTheRoot,
    FromAnUnknownPlace,
}

fn a_linked_base_and_its_target_stay(cleanup: Cleanup, linked: Linked) {
    let Prepared {
        fixture,
        host,
        pool,
        roots,
        slot,
        workspace,
    } = prepared(cleanup);
    let elsewhere = fixture.main.with_file_name("elsewhere");
    host.roots.lock().expect("roots").push(elsewhere.clone());
    let idle = orphan_base(&host, &roots, "a", &workspace);
    let (target, link) = match linked {
        Linked::FromTheRoot => (bazel_dir(&elsewhere, "b"), roots.join("b")),
        Linked::FromAnUnknownPlace => (
            elsewhere.join("out"),
            fixture.main.with_file_name("out-link"),
        ),
    };
    output_base_at(&target, &workspace);
    let output = target.join("execroot").join("_main").join("bazel-out");
    fs::create_dir_all(&output).expect("bazel-out");
    link_dir(&output, &slot.join("bazel-out")).expect("slot link");
    link_dir(&target, &link).expect("link");
    host.base_used
        .lock()
        .expect("base used")
        .extend([(link.clone(), 0), (target.clone(), 0)]);
    if matches!(cleanup, Cleanup::Release) {
        host.script_space(&[LOW]);
    }
    let skipped = clean_up(cleanup, &pool, &host, &slot);
    assert_eq!(skipped, [], "{cleanup:?} {linked:?}");
    assert!(emptied(&idle), "{cleanup:?} {linked:?}");
    assert!(is_link(&link), "{cleanup:?} {linked:?}");
    assert!(
        output.exists()
            && target.join("external").exists()
            && target.join("DO_NOT_BUILD_HERE").exists(),
        "{cleanup:?} {linked:?}"
    );
    let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
    let told: Vec<(PathBuf, &str)> = plan
        .kept_bases
        .iter()
        .map(|base| (base.dir.clone(), base.reason.as_ref()))
        .collect();
    let expected = match linked {
        // Why: prune --bases does not name the bases of a held slot.
        _ if matches!(cleanup, Cleanup::LowDiskIdle) => Vec::new(),
        Linked::FromTheRoot => vec![(link, "link")],
        Linked::FromAnUnknownPlace => vec![(target, "custom path")],
    };
    assert_eq!(told, expected, "{cleanup:?} {linked:?}");
}

#[test]
fn no_cleanup_touches_a_linked_base_or_its_target() {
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
        for linked in [Linked::FromTheRoot, Linked::FromAnUnknownPlace] {
            a_linked_base_and_its_target_stay(cleanup, linked);
        }
    }
}

#[test]
fn list_disk_counts_an_output_base_at_a_custom_path_that_no_cleanup_touches() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let elsewhere = fixture.main.with_file_name("elsewhere");
    output_base_at(&elsewhere.join("out"), &added.path);
    host.roots.lock().expect("roots").push(elsewhere);
    let listing = ops::list(&pool, &host, true).expect("list --disk");
    let sizes: Vec<Option<u64>> = listing
        .rows
        .iter()
        .filter(|row| row.slot == Some(added.slot))
        .map(|row| row.disk_bytes)
        .collect();
    assert_eq!(sizes, [Some(8192)], "slot plus its output base");
}

// Why: the link can also point at a base that Bazel placed in its own output root.
#[test]
fn low_disk_keeps_a_base_below_a_root_that_a_link_in_a_root_points_to() {
    let Prepared {
        fixture: _fixture,
        host,
        pool,
        roots,
        slot,
        workspace,
    } = prepared(Cleanup::LowDiskOrphan);
    let nested = roots.join("nested");
    let [idle, target] = ["a", "b"].map(|name| orphan_base(&host, &nested, name, &workspace));
    link_dir(&target, &roots.join("link")).expect("link");
    let _skipped = clean_up(Cleanup::LowDiskOrphan, &pool, &host, &slot);
    assert!(emptied(&idle));
    assert!(!emptied(&target));
}

#[test]
fn prune_lists_a_linked_base_of_a_source_build_as_kept() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let build = fixture
        .cache
        .parent()
        .expect("root")
        .join("source")
        .join("a");
    let src = build.join("src");
    fs::create_dir_all(&src).expect("src");
    fs::write(
        build.join("checkout"),
        fixture.main.to_string_lossy().as_bytes(),
    )
    .expect("checkout");
    let own = output_base(&roots, "own", &src);
    let target = output_base(&fixture.cache.join("elsewhere"), "target", &src);
    let link = roots.join("link");
    link_dir(&target, &link).expect("link");
    let pruned = ops::prune(&pool, &host, true, true, None).expect("prune");
    let kept: Vec<(PathBuf, ops::BaseOwner, &str)> = pruned
        .plan
        .kept_bases
        .iter()
        .map(|base| (base.dir.clone(), base.owner, base.reason.as_ref()))
        .collect();
    assert_eq!(kept, [(link, ops::BaseOwner::Source, "link")]);
    let planned: Vec<PathBuf> = pruned.plan.bases.into_iter().map(|base| base.dir).collect();
    assert_eq!(planned, slice::from_ref(&own));
    assert_eq!(pruned.skipped_bases, []);
    assert!(emptied(&own) && !emptied(&target));
}

#[derive(Clone, Copy, Debug)]
enum Sign {
    ContainerServer,
    Contained,
    NoProcessList,
    OpenFile,
    Server,
    UnreadProcess,
    VirtualMachine,
}

#[test]
fn no_cleanup_drops_an_install_base_that_may_be_in_use() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        for (sign, kept) in [
            (Sign::ContainerServer, 1),
            (Sign::Contained, 2),
            (Sign::NoProcessList, 1),
            (Sign::OpenFile, 1),
            (Sign::Server, 1),
            (Sign::UnreadProcess, 1),
            (Sign::VirtualMachine, 2),
        ] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
            *host.unseen.lock().expect("unseen") = match sign {
                Sign::Contained => UnseenServers::Any,
                Sign::VirtualMachine => UnseenServers::InLinuxContainers,
                Sign::ContainerServer
                | Sign::NoProcessList
                | Sign::OpenFile
                | Sign::Server
                | Sign::UnreadProcess => UnseenServers::None,
            };
            let roots = fixture.cache.join("bazel-root");
            host.roots.lock().expect("roots").push(roots.clone());
            let unused = at(host.now() - 8 * DAY);
            let bases = ["a", "b"].map(|name| install_base_at(&roots, name, unused));
            let servers = Arc::clone(&host.servers);
            let occupied = Arc::clone(&host.occupied);
            let doubtful = Arc::clone(&host.doubtful);
            let ps_missing = Arc::clone(&host.ps_missing);
            let taken = bases.clone();
            *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
                let mut running = servers.lock().expect("servers");
                match sign {
                    Sign::ContainerServer => running
                        .extend(taken.map(|base| server_on(None, Some(in_a_container(&base))))),
                    Sign::Contained | Sign::VirtualMachine => {}
                    Sign::NoProcessList => ps_missing.store(true, Ordering::SeqCst),
                    Sign::OpenFile => occupied.lock().expect("occupied").extend(taken),
                    Sign::Server => {
                        running.extend(taken.map(|base| server_on(None, Some(base))));
                    }
                    Sign::UnreadProcess => doubtful.store(true, Ordering::SeqCst),
                }
            }));
            let _skipped = clean_up(cleanup, &pool, &host, &fixture.main);
            assert_eq!(
                bases.iter().filter(|base| base.exists()).count(),
                kept,
                "{cleanup:?} {sign:?}: only the base being deleted when the sign appears goes"
            );
        }
    }
}

#[test]
fn a_checkout_added_during_a_cleanup_keeps_its_bazel_version() {
    for cleanup in [Cleanup::LowDiskOrphan, Cleanup::SweepOrphan] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, home) = bazelisk_host(&fixture, "9.1.0\n");
        let theirs = bazel_binary(&home, "bazelbuild", "9.0.0", "aa");
        let unnamed = bazel_binary(&home, "bazelbuild", "8.0.0", "bb");
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let _unused = install_base_at(&roots, "a", at(host.now() - 8 * DAY));
        let main = fixture.main.clone();
        let hand = fixture.main.with_file_name("by-hand");
        *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
            let shown = hand.to_str().expect("utf8");
            drop(dx_test_git::git_ok(
                &main,
                &main,
                &["worktree", "add", "--quiet", "--detach", shown],
            ));
            fs::write(hand.join(".bazelversion"), "9.0.0\n").expect("version file");
        }));

        let _skipped = clean_up(cleanup, &pool, &host, &fixture.main);

        assert!(theirs.exists(), "{cleanup:?}");
        assert!(!unnamed.exists(), "{cleanup:?}");
    }
}

fn installs_in(roots: &Path) -> Vec<PathBuf> {
    fs::read_dir(roots.join("install"))
        .expect("installs")
        .map(|entry| entry.expect("entry").path())
        .collect()
}

fn is_whole(install: &Path) -> bool {
    install.join("A-server.jar").exists() && install.join("embedded_tools").exists()
}

#[test]
fn a_partly_deleted_install_base_loses_its_name_and_goes_at_a_later_cleanup() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let install = install_base_at(&roots, "a", at(host.now() - 8 * DAY));
        let stuck = Arc::clone(&host.stuck);
        let listed = roots.clone();
        *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
            for dir in installs_in(&listed) {
                let _missing = fs::remove_file(dir.join("A-server.jar"));
                let _new = stuck.lock().expect("stuck").insert(dir);
            }
        }));
        let _first = clean_up(cleanup, &pool, &host, &fixture.main);
        assert!(!install.exists(), "{cleanup:?}: Bazel can extract it again");
        let left = installs_in(&roots);
        assert_eq!(left.len(), 1, "{cleanup:?}");

        host.unstick();
        for (server, expected) in [(Some(install.clone()), left), (None, Vec::new())] {
            *host.servers.lock().expect("servers") = server
                .map(|used| server_on(None, Some(used)))
                .into_iter()
                .collect();
            host.advance(DAY);
            let _later = clean_up(cleanup, &pool, &host, &fixture.main);
            assert_eq!(installs_in(&roots), expected, "{cleanup:?}");
        }
    }
}

#[test]
fn an_install_base_that_a_server_takes_at_the_last_moment_keeps_its_name() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        for collects in [false, true] {
            let fixture = Fixture::new();
            let pool = fixture.pool();
            let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
            host.collects.store(collects, Ordering::SeqCst);
            let roots = fixture.cache.join("bazel-root");
            host.roots.lock().expect("roots").push(roots.clone());
            let install = install_base_at(&roots, "a", at(host.now() - 8 * DAY));
            let servers = Arc::clone(&host.servers);
            let used = install.clone();
            *host.on_move.lock().expect("hook") = Some(Box::new(move || {
                servers
                    .lock()
                    .expect("servers")
                    .push(server_on(None, Some(used)));
            }));
            let _skipped = clean_up(cleanup, &pool, &host, &fixture.main);
            assert!(is_whole(&install), "{cleanup:?}, collects: {collects}");
        }
    }
}

#[test]
fn an_install_base_that_a_stopped_cleanup_moved_goes_only_when_nothing_uses_it() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
        host.collects.store(true, Ordering::SeqCst);
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let install = install_base_at(&roots, "a", at(host.now() - 8 * DAY));
        let moved = install.with_extension(format!("{}-{}.moved", host.now(), process::id()));
        host.stick(&moved);
        let _stopped = clean_up(cleanup, &pool, &host, &fixture.main);
        assert!(is_whole(&moved) && !install.exists(), "{cleanup:?}");

        host.unstick();
        let _extracted_again = install_base_at(&roots, "a", time::SystemTime::now());
        host.servers
            .lock()
            .expect("servers")
            .push(server_on(None, Some(install.clone())));
        host.advance(DAY);
        let _used = clean_up(cleanup, &pool, &host, &fixture.main);
        assert!(is_whole(&moved) && is_whole(&install), "{cleanup:?}");

        host.servers.lock().expect("servers").clear();
        host.advance(DAY);
        let _unused = clean_up(cleanup, &pool, &host, &fixture.main);
        assert!(!moved.exists() && is_whole(&install), "{cleanup:?}");
        assert!(install.with_extension("lock").exists(), "{cleanup:?}");
    }
}

#[test]
fn a_moved_install_base_that_a_server_or_another_cleanup_takes_meanwhile_stays_whole() {
    for cleanup in [
        Cleanup::LowDiskOrphan,
        Cleanup::PruneOrphan,
        Cleanup::SweepOrphan,
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let (host, _home) = bazelisk_host(&fixture, "9.1.0\n");
        host.collects.store(true, Ordering::SeqCst);
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let [idle, taken, locked] = ["a", "b", "c"].map(|name| install_dir(&roots, name));
        let [idle_moved, taken_moved, locked_moved] = [&idle, &taken, &locked].map(|install| {
            install_at(
                install.with_extension("1-2.moved"),
                at(host.now() - 8 * DAY),
            )
        });
        let servers = Arc::clone(&host.servers);
        let used = taken.clone();
        *host.on_remove.lock().expect("hook") = Some(Box::new(move || {
            servers
                .lock()
                .expect("servers")
                .push(server_on(None, Some(used)));
        }));
        let _other_cleanup = remove_install_base(&locked, |_install| {
            let _skipped = clean_up(cleanup, &pool, &host, &fixture.main);
            Ok(false)
        });
        assert!(!idle.exists() && !idle_moved.exists(), "{cleanup:?}");
        assert!(is_whole(&taken) != is_whole(&taken_moved), "{cleanup:?}");
        assert!(is_whole(&locked_moved), "{cleanup:?}");
    }
}

#[test]
fn an_install_base_goes_only_an_hour_after_the_last_build_that_used_it() {
    for cleanup in [Cleanup::LowDiskOrphan, Cleanup::PruneOrphan] {
        for in_container in [false, true] {
            for (ago, goes) in [(3599, false), (3600, true)] {
                let fixture = Fixture::new();
                let pool = fixture.pool();
                let host = FakeHost::new();
                let roots = fixture.cache.join("bazel-root");
                host.roots.lock().expect("roots").push(roots.clone());
                let install = install_base_at(&roots, "a", at(0));
                let base = orphan_base(&host, &roots, "output", &fixture.main);
                let named = if in_container {
                    in_a_container(&install)
                } else {
                    install.clone()
                };
                link_dir(&named, &base.join("install")).expect("install link");
                host.build_in(&base);
                host.advance(ago);
                let _skipped = clean_up(cleanup, &pool, &host, &fixture.main);
                assert_eq!(
                    install.exists(),
                    !goes,
                    "{cleanup:?} in container: {in_container}, {ago} seconds"
                );
            }
        }
    }
}

#[test]
fn prune_names_the_install_bases_it_keeps_because_of_processes_it_cannot_see() {
    for unseen in [
        UnseenServers::Any,
        UnseenServers::InLinuxContainers,
        UnseenServers::None,
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        *host.unseen.lock().expect("unseen") = unseen;
        host.doubtful
            .store(unseen == UnseenServers::None, Ordering::SeqCst);
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let idle = install_base(&roots, "idle");
        let _fresh = install_base_at(&roots, "fresh", time::SystemTime::now());
        let used = install_base(&roots, "used");
        host.servers
            .lock()
            .expect("servers")
            .push(server_on(None, Some(used)));
        let plan = ops::prune_plan(&pool, &host, ops::Trigger::OnDemand).expect("plan");
        let kept: Vec<PathBuf> = plan.kept_bases.into_iter().map(|base| base.dir).collect();
        let planned: Vec<PathBuf> = plan.bases.into_iter().map(|base| base.dir).collect();
        assert_eq!((kept, planned), (vec![idle], Vec::new()), "{unseen:?}");
    }
}

#[test]
fn the_base_of_a_crashed_server_goes_only_where_dx_sees_the_host() {
    for (unseen, crashed, goes) in [
        (UnseenServers::None, true, true),
        (UnseenServers::Any, true, false),
        (UnseenServers::Any, false, true),
        (UnseenServers::InLinuxContainers, true, false),
        (UnseenServers::InLinuxContainers, false, true),
    ] {
        let fixture = Fixture::new();
        let pool = fixture.pool();
        let host = FakeHost::new();
        *host.unseen.lock().expect("unseen") = unseen;
        let roots = fixture.cache.join("bazel-root");
        host.roots.lock().expect("roots").push(roots.clone());
        let base = orphan_base(&host, &roots, "a", &fixture.cache.join("gone"));
        if crashed {
            name_a_server(&base);
        }
        let pruned = ops::prune(&pool, &host, true, false, None).expect("prune");
        let case = format!("{unseen:?}, crashed: {crashed}");
        assert_eq!(emptied(&base), goes, "{case}");
        let told: Vec<&str> = pruned
            .plan
            .kept_bases
            .iter()
            .map(|kept| kept.reason.as_ref())
            .collect();
        let expected: &[&str] = if goes { &[] } else { &["hidden processes"] };
        assert_eq!(told, expected, "{case}");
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
        Use::Served => host
            .servers
            .lock()
            .expect("servers")
            .push(server_on(Some(base.clone()), None)),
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
