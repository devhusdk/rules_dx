use crate::WorktreeError;
use crate::git::{self, Checkout};
use crate::host::{Host, OutputBase, Server, Snapshot, is_gone, same_path, scan_output_bases};
use crate::keep::{Keep, keep_on_reuse};

use crate::pool::{Pool, Record, Records, UnreadableRecord};
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use std::path::{Path, PathBuf};

use super::add::held_on;
use super::hold::{holds_of, surplus_slots};

use super::release::server_in;
use super::slot::given_up;
use super::{Capacity, Hold, Listing, Row, STALE_AFTER_SECS, State, SurplusLimit, Warning};

pub(super) fn keep_reason(pool: &Pool, host: &dyn Host, record: &Record) -> Option<&'static str> {
    keep_on_reuse(host, &pool.main, &pool.slot_path(record.slot)).map(Keep::reason)
}

pub(super) fn unreadable_warnings(records: &Records) -> Vec<Warning> {
    records
        .unreadable
        .iter()
        .map(|found| Warning {
            code: NoticeCode::Error(found.error.code),
            message: found.error.message.clone(),
        })
        .collect()
}

#[inline]
pub(super) fn prunable_slots(
    pool: &Pool,
    host: &dyn Host,
    records: &Records,
    disk: bool,
) -> Vec<u32> {
    let now = host.now();
    let mut prunable: Vec<u32> = records
        .readable
        .iter()
        .filter(|record| {
            !record.held
                && (now.saturating_sub(record.last_used) >= STALE_AFTER_SECS
                    || given_up(pool, host, record))
        })
        .map(|record| record.slot)
        .collect();
    if disk {
        let surplus = surplus_slots(
            pool,
            host,
            &records.readable,
            &SurplusLimit {
                keep: &[],
                low_disk: false,
                total: records
                    .readable
                    .iter()
                    .filter(|record| !record.health.broken && !prunable.contains(&record.slot))
                    .count()
                    .saturating_add(records.unreadable.len()),
            },
            &Snapshot::new(host),
        );
        for number in surplus {
            if !prunable.contains(&number) {
                prunable.push(number);
            }
        }
    }
    prunable
}

pub(super) fn slot_rows(
    pool: &Pool,
    host: &dyn Host,
    records: Vec<Record>,
    prunable: &[u32],
    servers: &[Server],
    bases: &[OutputBase],
    disk: bool,
) -> Result<(Vec<Row>, u64), WorktreeError> {
    let mut rows = Vec::new();
    let mut slot_disk = 0u64;
    let procs = Snapshot::new(host);
    let busy_flags: Vec<bool> = records
        .iter()
        .map(|record| pool.busy(record.slot))
        .collect();
    let holds = holds_of(pool, host, &records, &busy_flags, &procs);
    for ((record, busy), held) in records.into_iter().zip(busy_flags).zip(holds) {
        let path = pool.slot_path(record.slot);
        stop_check(host)?;
        let state = match held {
            Hold::Free => State::Free,
            Hold::Reclaimable => State::Reclaimable,
            Hold::Alive | Hold::Waiting(_) => State::Held,
        };
        let disk_bytes = if disk {
            Some(measure_with_bases(host, &path, bases)?)
        } else {
            None
        };
        slot_disk = slot_disk.saturating_add(disk_bytes.unwrap_or(0));
        let branch = git::current_branch(&path).or_else(|| record.branch.clone());
        let server = server_in(servers, &path);
        let is_prunable = prunable.contains(&record.slot);
        let reason = match held {
            _ if is_gone(&path) => Some(Keep::Missing.reason()),
            Hold::Waiting(reason) => Some(reason),
            Hold::Free if record.given_up.is_some() => keep_reason(pool, host, &record),
            Hold::Alive | Hold::Free | Hold::Reclaimable => None,
        };
        rows.push(Row {
            branch,
            busy,
            disk_bytes,
            holder: record.holder(matches!(held, Hold::Alive)),
            path,
            prunable: is_prunable,
            reason,
            server,
            slot: Some(record.slot),
            state,
        });
    }
    Ok((rows, slot_disk))
}

fn unreadable_rows(
    pool: &Pool,
    host: &dyn Host,
    unreadable: &[UnreadableRecord],
    servers: &[Server],
    bases: &[OutputBase],
    disk: bool,
) -> Result<(Vec<Row>, u64), WorktreeError> {
    let mut rows = Vec::new();
    let mut slot_disk = 0u64;
    for found in unreadable {
        let path = pool.slot_path(found.slot);
        let disk_bytes = if disk {
            Some(measure_with_bases(host, &path, bases)?)
        } else {
            None
        };
        slot_disk = slot_disk.saturating_add(disk_bytes.unwrap_or(0));
        rows.push(Row {
            branch: git::current_branch(&path),
            busy: pool.busy(found.slot),
            disk_bytes,
            holder: None,
            prunable: false,
            reason: Some("record unreadable"),
            server: server_in(servers, &path),
            slot: Some(found.slot),
            state: State::Held,
            path,
        });
    }
    Ok((rows, slot_disk))
}

pub(super) fn external_rows(
    pool: &Pool,
    host: &dyn Host,
    checkouts: Vec<Checkout>,
    servers: &[Server],
    disk: bool,
) -> Result<Vec<Row>, WorktreeError> {
    let mut rows = Vec::new();
    for checkout in checkouts {
        if same_path(&checkout.path, &pool.main) || pool.slot_of(&checkout.path).is_some() {
            continue;
        }
        let disk_bytes = if disk {
            Some(measure(host, &checkout.path)?)
        } else {
            None
        };
        let server = server_in(servers, &checkout.path);
        rows.push(Row {
            branch: checkout.branch.clone(),
            busy: false,
            disk_bytes,
            holder: None,
            path: checkout.path,
            prunable: false,
            reason: None,
            server,
            slot: None,
            state: State::External,
        });
    }
    Ok(rows)
}

#[inline]
pub fn list(pool: &Pool, host: &dyn Host, disk: bool) -> Result<Listing, WorktreeError> {
    let checkouts = pool.checkouts()?;
    let servers = host.servers();
    let bases = if disk {
        scan_output_bases(&host.output_roots(&servers))
    } else {
        Vec::new()
    };
    let mut records = pool.read_records()?;
    records.readable.retain(|record| {
        !is_gone(&pool.slot_path(record.slot))
            || checkouts
                .iter()
                .any(|checkout| pool.slot_of(&checkout.path) == Some(record.slot))
    });
    let prunable = prunable_slots(pool, host, &records, disk);
    let warnings = unreadable_warnings(&records);
    let (mut rows, readable_disk) = slot_rows(
        pool,
        host,
        records.readable,
        &prunable,
        &servers,
        &bases,
        disk,
    )?;
    let (unreadable, unreadable_disk) =
        unreadable_rows(pool, host, &records.unreadable, &servers, &bases, disk)?;
    let slot_disk = readable_disk.saturating_add(unreadable_disk);
    rows.extend(unreadable);
    rows.sort_by_key(|row| row.slot);
    rows.extend(external_rows(pool, host, checkouts, &servers, disk)?);
    let disk_cache_bytes = if disk {
        Some(disk_cache_bytes(host)?)
    } else {
        None
    };
    Ok(Listing {
        capacity: capacity(pool, host, servers),
        disk_bytes: disk.then_some(slot_disk),
        disk_cache_bytes,
        rows,
        warnings,
    })
}

#[inline]
pub fn capacity(pool: &Pool, host: &dyn Host, servers: Vec<Server>) -> Capacity {
    Capacity {
        cache_free_bytes: host.disk_space(&pool.base).map(|space| space.free),
        memory_available_bytes: host.memory_available(),
        memory_total_bytes: host.memory_total(),
        servers,
    }
}

#[inline]
pub fn disk_cache_bytes(host: &dyn Host) -> Result<u64, WorktreeError> {
    host.disk_cache()
        .filter(|dir| dir.is_dir())
        .map_or(Ok(0), |dir| measure(host, &dir))
}

pub(super) fn stop_check(host: &dyn Host) -> Result<(), WorktreeError> {
    host.interrupted()
        .map_or(Ok(()), |signo| Err(WorktreeError::stopped(signo)))
}

pub(super) fn measure(host: &dyn Host, path: &Path) -> Result<u64, WorktreeError> {
    stop_check(host)?;
    let bytes = host.disk_bytes(path);
    stop_check(host)?;
    Ok(bytes)
}

fn measure_with_bases(
    host: &dyn Host,
    path: &Path,
    bases: &[OutputBase],
) -> Result<u64, WorktreeError> {
    let mut bytes = measure(host, path)?;
    for base in bases.iter().filter(|base| same_path(&base.workspace, path)) {
        bytes = bytes.saturating_add(measure(host, &base.dir)?);
    }
    Ok(bytes)
}

#[inline]
pub fn path_of(pool: &Pool, branch: &str) -> Result<PathBuf, WorktreeError> {
    if let Some(path) = held_on(&pool.records(), branch)
        .map(|record| pool.slot_path(record.slot))
        .filter(|path| !is_gone(path))
    {
        return Ok(path);
    }
    for checkout in pool.checkouts()? {
        if checkout.branch.as_deref() == Some(branch) && !is_gone(&checkout.path) {
            return Ok(checkout.path);
        }
    }
    Err(WorktreeError::refused(
        ErrorCode::BranchNotHeld,
        &format!("no checkout holds branch {branch}; run dx worktree add {branch}"),
    ))
}
