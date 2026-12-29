use crate::WorktreeError;
use dx_error::notice::NoticeCode;

use crate::configs::stale_configs;
use crate::host::{
    DiskSpace, Download, Host, OutputBase, Server, Snapshot, aside_path, download_stores,
    find_output_bases, has_owner, install_name, is_aside, is_moved, linked_output_bases,
    moved_path, path_key, resolved, scan_downloads, scan_output_bases,
};

use crate::pool::{Pool, Record};
use dx_atomic_fs::lease::ExclusiveLease;
use dx_os_sys::fs::{empty_output_base, remove_install_base};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use super::apply::{Dropped, drop_download};
use super::plan::{
    base_in_use, drop_binary, drop_config, free_slot_bases, install_occupied, last_activity,
    occupied, orphaned, unpinned_bazel, unused_install_bases,
};
use super::release::{bases_of, stop_server};
use super::slot::size;
use super::trash::Trash;
use super::{BASE_DEPTH, DAY_SECS, RELEASE_IDLE_SECS, STALE_AFTER_SECS, Trigger, Warning};

pub(super) const PRUNE_ADVICE: &str = "; run dx clean --disk --apply";

pub(super) fn is_low(space: DiskSpace) -> bool {
    crate::disk::is_low(space.free, space.total)
}

pub(crate) fn disk_low(host: &dyn Host, path: &Path) -> bool {
    host.disk_space(path).is_some_and(is_low)
}

pub(crate) fn low_disk(host: &dyn Host, base: &Path) -> Option<(PathBuf, DiskSpace)> {
    low_disk_reading(host, base).1
}

pub(super) fn low_disk_reading(
    host: &dyn Host,
    base: &Path,
) -> (Option<DiskSpace>, Option<(PathBuf, DiskSpace)>) {
    let Some(space) = host.disk_space(base) else {
        return (None, None);
    };
    if is_low(space) {
        return (Some(space), Some((base.to_path_buf(), space)));
    }
    let lowest = |roots: Vec<PathBuf>| {
        roots
            .into_iter()
            .filter(|root| root.is_dir())
            .filter_map(|root| {
                host.disk_space(&root)
                    .filter(|reading| is_low(*reading))
                    .map(|reading| (root, reading))
            })
            .min_by_key(|found| found.1.free)
    };
    if lowest(host.config_output_roots()).is_none() {
        return (Some(space), None);
    }
    (Some(space), lowest(host.output_roots(&host.servers())))
}

pub(super) fn drop_base(
    host: &dyn Host,
    base: &OutputBase,
    trash: Option<&Trash>,
) -> io::Result<bool> {
    empty_output_base(
        &base.dir,
        || {
            host.servers_checked()
                .is_some_and(|servers| !base_in_use(&servers, base))
                && !occupied(host, base)
        },
        |dir| {
            if trash.is_some_and(|trash| trash.take(host, dir)) {
                Ok(())
            } else {
                host.remove_tree(dir)
            }
        },
    )
}

pub(super) fn drop_install_base(host: &dyn Host, dir: &Path) -> io::Result<bool> {
    let unused = |place: &Path| {
        host.servers_checked().is_some_and(|servers| {
            install_occupied(host, &servers, &Snapshot::new(host), place) == Some(false)
        })
    };
    if is_aside(dir) {
        if !unused(dir) {
            return Ok(false);
        }
        return host.remove_tree(dir).map(|()| true);
    }
    let Some(name) = install_name(dir) else {
        return Ok(false);
    };
    let left = is_moved(dir);
    let moved = if left {
        dir.to_path_buf()
    } else {
        moved_path(dir, host.now())
    };
    let aside = aside_path(&moved);
    let set_aside = remove_install_base(&dir.with_file_name(name), |install| {
        // Why: Bazel deletes every `*.deleted` directory at once, so only an install that passed this check gets such a name.
        if !left {
            if !unused(install) {
                return Ok(false);
            }
            host.move_tree(install, &moved)?;
        }
        let renamed = if unused(&moved) {
            host.move_tree(&moved, &aside).map(|()| true)
        } else {
            Ok(false)
        };
        if !matches!(renamed, Ok(true)) {
            let _back = host.move_tree(&moved, install);
        }
        renamed
    })?;
    if !set_aside {
        return Ok(false);
    }
    host.remove_tree(&aside).map(|()| true)
}

pub(super) fn drop_bases(host: &dyn Host, owned: &[&OutputBase]) -> io::Result<bool> {
    let mut gone = Ok(true);
    for base in owned {
        let dropped = drop_base(host, base, None);
        gone = gone.and_then(|all| dropped.map(|one| all && one));
    }
    gone
}

pub(super) fn slot_numbers(slots: &[u32]) -> String {
    let numbers: Vec<String> = slots.iter().map(u32::to_string).collect();
    numbers.join(", ")
}

pub(super) fn drop_unused_bases(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    owned: &[&OutputBase],
    unused: impl Fn(&Record) -> bool,
) -> bool {
    pool.while_quiet(slot, || {
        let processes = Snapshot::new(host);
        let path = pool.slot_path(slot);
        pool.record(slot).is_some_and(|record| unused(&record))
            && owned
                .iter()
                .map(|base| &base.dir)
                .chain([&path])
                .all(|dir| processes.inside(dir) == Some(false))
            && matches!(drop_bases(host, owned), Ok(true))
    })
    .unwrap_or(false)
}

fn drop_idle_held_bases(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
    servers: &[Server],
    bases: &[OutputBase],
) -> Vec<u32> {
    let used =
        |record: &Record| last_activity(host, servers, bases, record, &pool.slot_path(record.slot));
    let idle = |record: &Record| {
        record.held && host.now().saturating_sub(used(record)) >= RELEASE_IDLE_SECS
    };
    let mut records: Vec<Record> = pool
        .records()
        .into_iter()
        .filter(|record| Some(record.slot) != keep && idle(record))
        .collect();
    records.sort_by_key(|record| (used(record), record.slot));
    let mut dropped = Vec::new();
    for record in records {
        let owned: Vec<&OutputBase> = bases_of(bases, &pool.slot_path(record.slot))
            .into_iter()
            .filter(|base| has_owner(&base.dir) && disk_low(host, &base.dir))
            .collect();
        if !owned.is_empty()
            && host.interrupted().is_none()
            && drop_unused_bases(pool, host, record.slot, &owned, idle)
        {
            dropped.push(record.slot);
        }
    }
    dropped
}

pub(crate) fn reclaim(pool: &Pool, host: &dyn Host, keep: Option<u32>) -> Option<Warning> {
    reclaim_if_low(pool, host, keep).unwrap_or_else(|error| {
        Some(Warning {
            code: NoticeCode::DiskLow,
            message: format!("low disk, cannot reclaim output bases: {error}"),
        })
    })
}

pub(crate) fn reclaim_if_low(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
) -> Result<Option<Warning>, WorktreeError> {
    let Some(low) = low_disk(host, &pool.base) else {
        return Ok(None);
    };
    let lock = pool.lock()?;
    drop(pool.forget_missing(host, &lock));
    Ok(Some(reclaim_locked(pool, host, keep, low, &lock)))
}

pub(super) fn reclaim_locked(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
    (disk, before): (PathBuf, DiskSpace),
    _lock: &ExclusiveLease,
) -> Warning {
    let servers = host.servers();
    let roots = host.output_roots(&servers);
    let mut bases = scan_output_bases(&roots);
    let checked = host.servers_checked();
    let mut scratch = checked
        .as_deref()
        .map(|listed| scratch_bases(pool, listed, &bases))
        .unwrap_or_default();
    if let Some(listed) = checked.as_deref() {
        let hidden = hidden_bases(pool, listed, &roots, &bases, &scratch);
        bases.extend(hidden);
    }
    scratch.retain(|(slot, base)| {
        base.kept_because().is_none()
            || resolved(&base.workspace).starts_with(resolved(&pool.slot_path(*slot)))
    });
    let now = host.now();
    let mut orphans = 0usize;
    let mut stale_scratch = 0usize;
    let mut slots: Vec<u32> = Vec::new();
    let mut kept: Vec<u32> = Vec::new();
    for base in bases
        .iter()
        .filter(|base| orphaned(host, base, DAY_SECS) && !base_in_use(&servers, base))
    {
        if !disk_low(host, &base.dir) {
            continue;
        }
        if matches!(drop_base(host, base, None), Ok(true)) {
            orphans = orphans.saturating_add(1);
        }
    }
    let mut installs = 0usize;
    for dir in unused_install_bases(host, &servers, &roots) {
        if disk_low(host, &dir) && matches!(drop_install_base(host, &dir), Ok(true)) {
            installs = installs.saturating_add(1);
        }
    }
    for (_, base) in &scratch {
        if !base_stale(host, base, now) || !disk_low(host, &base.dir) {
            continue;
        }
        if matches!(drop_base(host, base, None), Ok(true)) {
            stale_scratch = stale_scratch.saturating_add(1);
        }
    }
    let stores = download_stores(host, &roots, &bases);
    let mut stale: Vec<Download> = scan_downloads(&stores, &|| host.interrupted())
        .into_iter()
        .filter(|entry| now.saturating_sub(entry.used) >= STALE_AFTER_SECS)
        .collect();
    stale.sort_by(|left, right| (left.used, &left.dir).cmp(&(right.used, &right.dir)));
    let mut downloads = 0usize;
    for entry in &stale {
        if host.interrupted().is_some() || !disk_low(host, &entry.cache) {
            continue;
        }
        if matches!(drop_download(host, entry), Ok(Dropped::Removed)) {
            downloads = downloads.saturating_add(1);
        }
    }
    let mut configs = 0usize;
    for record in pool.records() {
        if Some(record.slot) == keep {
            continue;
        }
        for base in bases_of(&bases, &pool.slot_path(record.slot)) {
            for dir in stale_configs(base, now) {
                if host.interrupted().is_none()
                    && disk_low(host, &dir)
                    && matches!(drop_config(pool, host, record.slot, base, &dir), Ok(None))
                {
                    configs = configs.saturating_add(1);
                }
            }
        }
    }
    let mut versions = 0usize;
    let binaries = unpinned_bazel(pool, host, None);
    for binary in binaries.iter().flatten() {
        if host.interrupted().is_none()
            && disk_low(host, &binary.dir)
            && matches!(drop_binary(host, binary), Ok(true))
        {
            versions = versions.saturating_add(1);
        }
    }
    let left: Vec<(u32, OutputBase)> = scratch
        .iter()
        .filter(|(_, base)| has_owner(&base.dir))
        .cloned()
        .collect();
    let picked = free_slot_bases(pool, host, &bases, &left, Trigger::LowDisk, |record| {
        Some(record.slot) == keep
    });
    for (slot, owned) in picked {
        let dropped = pool.while_quiet(slot, || {
            if pool.record(slot).is_none_or(|record| record.held) {
                None
            } else if stop_server(host, &pool.slot_path(slot)) {
                Some(false)
            } else {
                matches!(drop_bases(host, &owned), Ok(true)).then_some(true)
            }
        });
        match dropped.flatten() {
            Some(true) => slots.push(slot),
            Some(false) => kept.push(slot),
            None => {}
        }
    }
    let idle = drop_idle_held_bases(pool, host, keep, &servers, &bases);
    let after = host.disk_space(&disk).unwrap_or(before);
    let mut message = format!("low disk at {}: {} free", disk.display(), size(before.free));
    let mut removed = Vec::new();
    if orphans > 0 {
        removed.push(format!("{orphans} orphaned output base(s)"));
    }
    if stale_scratch > 0 {
        removed.push(format!(
            "{stale_scratch} stale output base(s) inside a slot"
        ));
    }
    if installs > 0 {
        removed.push(format!("{installs} unused install base(s)"));
    }
    if configs > 0 {
        removed.push(format!("{configs} stale config dir(s) inside a slot"));
    }
    if downloads > 0 {
        removed.push(format!("{downloads} repository cache download(s)"));
    }
    if versions > 0 {
        removed.push(format!("{versions} Bazel version(s) no checkout names"));
    }
    if !slots.is_empty() {
        removed.push(format!(
            "the output bases of free slot(s) {}",
            slot_numbers(&slots)
        ));
    }
    if !idle.is_empty() {
        removed.push(format!(
            "the output bases of slot(s) {} idle for {} hours",
            slot_numbers(&idle),
            RELEASE_IDLE_SECS.div_euclid(3600)
        ));
    }
    if removed.is_empty() {
        message.push_str("; nothing to reclaim");
    } else {
        message = format!(
            "{message}; removed {}; {} free now",
            removed.join(" and "),
            size(after.free)
        );
    }
    if !kept.is_empty() {
        message = format!(
            "{message}; kept the output bases of free slot(s) {} (server would not stop)",
            slot_numbers(&kept)
        );
    }
    if let Err(unread) = &binaries {
        message = format!("{message}; kept every Bazel version, because dx {unread}");
    }
    if is_low(after) {
        message.push_str(PRUNE_ADVICE);
    }
    Warning {
        code: NoticeCode::DiskLow,
        message,
    }
}

pub(super) fn scratch_bases(
    pool: &Pool,
    servers: &[Server],
    scanned: &[OutputBase],
) -> Vec<(u32, OutputBase)> {
    let known: HashSet<String> = scanned.iter().map(|base| path_key(&base.dir)).collect();
    pool.records()
        .into_iter()
        .flat_map(|record| {
            find_output_bases(&[pool.slot_path(record.slot)], BASE_DEPTH)
                .into_iter()
                .filter(|base| !base_in_use(servers, base) && !known.contains(&path_key(&base.dir)))
                .map(move |base| (record.slot, base))
        })
        .collect()
}

pub(super) fn hidden_bases(
    pool: &Pool,
    servers: &[Server],
    roots: &[PathBuf],
    scanned: &[OutputBase],
    scratch: &[(u32, OutputBase)],
) -> Vec<OutputBase> {
    let slots: Vec<PathBuf> = pool
        .records()
        .iter()
        .map(|record| pool.slot_path(record.slot))
        .collect();
    let mut known: HashSet<String> = scanned
        .iter()
        .chain(scratch.iter().map(|(_, base)| base))
        .map(|base| path_key(&base.dir))
        .collect();
    find_output_bases(roots, BASE_DEPTH)
        .into_iter()
        .chain(linked_output_bases(&slots))
        .filter(|base| !base_in_use(servers, base) && known.insert(path_key(&base.dir)))
        .collect()
}

pub(super) fn base_stale(host: &dyn Host, base: &OutputBase, now: u64) -> bool {
    host.base_last_used(&base.dir)
        .is_some_and(|used| now.saturating_sub(used) >= STALE_AFTER_SECS)
}
