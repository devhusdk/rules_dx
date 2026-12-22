use crate::WorktreeError;

use crate::configs::stale_configs;
use crate::host::{
    DiskSpace, Download, Host, OutputBase, Server, Snapshot, download_stores, find_output_bases,
    has_owner, linked_output_bases, path_key, scan_downloads, scan_output_bases,
};

use crate::pool::{Pool, Record};
use dx_atomic_fs::lease::ExclusiveLease;
use dx_os_sys::fs::{empty_output_base, remove_install_base};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::apply::drop_download;
use super::plan::{
    base_in_use, drop_binary, drop_config, free_slot_bases, last_activity, occupied, orphaned,
    unpinned_bazel, unused_install_bases,
};
use super::release::{bases_of, stop_server};
use super::slot::size;
use super::trash::Trash;
use super::{BASE_DEPTH, DAY_SECS, RELEASE_IDLE_SECS, Reclaim, STALE_AFTER_SECS, Trigger, Warning};

pub(super) const PRUNE_ADVICE: &str = "; run dx worktree prune --apply";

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

pub(super) fn drop_base(host: &dyn Host, base: &OutputBase, trash: Option<&Trash>) -> bool {
    empty_output_base(
        &base.dir,
        || {
            host.servers_checked()
                .is_some_and(|servers| !base_in_use(&servers, base))
                && !occupied(host, base)
        },
        |dir| trash.is_some_and(|trash| trash.take(host, dir)) || host.remove_tree(dir),
    )
}

pub(super) fn drop_bases(host: &dyn Host, owned: &[&OutputBase]) -> bool {
    let mut gone = true;
    for base in owned {
        gone &= drop_base(host, base, None);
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
            && drop_bases(host, owned)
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

pub(crate) fn reclaim(pool: &Pool, host: &dyn Host, keep: Option<u32>) -> Option<Reclaim> {
    match reclaim_if_low(pool, host, keep) {
        Ok(reclaimed) => reclaimed,
        Err(error) => Some(Reclaim {
            removed: false,
            skipped: false,
            warning: reclaim_failed(&error),
        }),
    }
}

pub(crate) fn reclaim_failed(error: &WorktreeError) -> Warning {
    Warning {
        code: "disk_low",
        message: format!("low disk, cannot reclaim output bases: {error}"),
    }
}

pub(crate) fn reclaim_if_low(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
) -> Result<Option<Reclaim>, WorktreeError> {
    let Some(low) = low_disk(host, &pool.base) else {
        return Ok(None);
    };
    let lock = pool.lock()?;
    let _unused17 = pool.forget_missing();
    Ok(Some(reclaim_locked(pool, host, keep, low, &lock)))
}

pub(super) fn reclaim_locked(
    pool: &Pool,
    host: &dyn Host,
    keep: Option<u32>,
    low: (PathBuf, DiskSpace),
    _lock: &ExclusiveLease,
) -> Reclaim {
    reclaim_host_wide(Some((pool, keep)), host, low)
}

pub(crate) fn reclaim_unpooled(host: &dyn Host, low: (PathBuf, DiskSpace)) -> Reclaim {
    reclaim_host_wide(None, host, low)
}

pub(super) fn reclaim_host_wide(
    slots_of: Option<(&Pool, Option<u32>)>,
    host: &dyn Host,
    (disk, before): (PathBuf, DiskSpace),
) -> Reclaim {
    let servers = host.servers();
    let roots = host.output_roots(&servers);
    let mut bases = scan_output_bases(&roots);
    let checked = host.servers_checked();
    let pool_of = slots_of.map(|(pool, _)| pool);
    let scratch = match (pool_of, checked.as_deref()) {
        (Some(pool), Some(listed)) => scratch_bases(pool, listed, &bases),
        _ => Vec::new(),
    };
    if let Some(listed) = checked.as_deref() {
        let hidden = hidden_bases(pool_of, listed, &roots, &bases, &scratch);
        bases.extend(hidden);
    }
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
        if drop_base(host, base, None) {
            orphans = orphans.saturating_add(1);
        }
    }
    let mut installs = 0usize;
    for dir in unused_install_bases(&servers, &roots) {
        if disk_low(host, &dir) && remove_install_base(&dir, |dir| host.remove_tree(dir)) {
            installs = installs.saturating_add(1);
        }
    }
    for (_, base) in &scratch {
        if !base_stale(host, base, now) || !disk_low(host, &base.dir) {
            continue;
        }
        if drop_base(host, base, None) {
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
        if drop_download(host, entry) {
            downloads = downloads.saturating_add(1);
        }
    }
    let mut configs = 0usize;
    if let Some((pool, keep)) = slots_of {
        for record in pool.records() {
            if Some(record.slot) == keep {
                continue;
            }
            for base in bases_of(&bases, &pool.slot_path(record.slot)) {
                for dir in stale_configs(base, now) {
                    if host.interrupted().is_none()
                        && disk_low(host, &dir)
                        && drop_config(pool, host, record.slot, base, &dir).is_none()
                    {
                        configs = configs.saturating_add(1);
                    }
                }
            }
        }
    }
    let mut versions = 0usize;
    for binary in pool_of
        .map(|pool| unpinned_bazel(pool, host))
        .unwrap_or_default()
    {
        if host.interrupted().is_none() && disk_low(host, &binary.dir) && drop_binary(host, &binary)
        {
            versions = versions.saturating_add(1);
        }
    }
    if let Some((pool, keep)) = slots_of {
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
                    drop_bases(host, &owned).then_some(true)
                }
            });
            match dropped.flatten() {
                Some(true) => slots.push(slot),
                Some(false) => kept.push(slot),
                None => {}
            }
        }
    }
    let idle = slots_of.map_or_else(Vec::new, |(pool, keep)| {
        drop_idle_held_bases(pool, host, keep, &servers, &bases)
    });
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
    let reclaimed = !removed.is_empty();
    if reclaimed {
        message = format!(
            "{message}; removed {}; {} free now",
            removed.join(" and "),
            size(after.free)
        );
    } else {
        message.push_str("; nothing to reclaim");
    }
    if !kept.is_empty() {
        message = format!(
            "{message}; kept the output bases of free slot(s) {} (server would not stop)",
            slot_numbers(&kept)
        );
    }
    if is_low(after) {
        message.push_str(PRUNE_ADVICE);
    }
    Reclaim {
        removed: reclaimed,
        skipped: !kept.is_empty(),
        warning: Warning {
            code: "disk_low",
            message,
        },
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
    pool: Option<&Pool>,
    servers: &[Server],
    roots: &[PathBuf],
    scanned: &[OutputBase],
    scratch: &[(u32, OutputBase)],
) -> Vec<OutputBase> {
    let slots: Vec<PathBuf> = pool.map_or_else(Vec::new, |pool| {
        pool.records()
            .iter()
            .map(|record| pool.slot_path(record.slot))
            .collect()
    });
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
