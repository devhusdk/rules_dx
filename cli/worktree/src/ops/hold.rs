use crate::host::{Host, Server, Snapshot, scan_output_bases};
use crate::keep::{keep, keep_on_reuse};
use crate::pool::{Pool, Record};
use core::num::NonZeroUsize;
use std::panic::resume_unwind;
use std::thread;

use super::release::server_in;
use super::slot::delete_slot;
use super::trash::Trash;
use super::{Hold, STOP_GRACE_SECS, SurplusLimit};

pub(crate) fn holder_alive(host: &dyn Host, record: &Record) -> bool {
    holder_running(host, record) || holder_recent(host, record)
}

pub(crate) fn holder_running(host: &dyn Host, record: &Record) -> bool {
    let Some(pid) = record.pid.filter(|pid| host.process_alive(*pid)) else {
        return false;
    };
    let differs = |recorded: &Option<String>, current: Option<String>| {
        recorded
            .as_deref()
            .zip(current.as_deref())
            .is_some_and(|(old, new)| old != new)
    };
    !record.health.gone
        && !differs(&record.boot_id, host.boot_id())
        && !differs(&record.pid_start, host.process_start(pid))
}

pub(super) fn stamp(host: &dyn Host, record: &mut Record) {
    record.pid_start = record.pid.and_then(|pid| host.process_start(pid));
    record.boot_id = host.boot_id();
}

pub(super) fn holder_recent(host: &dyn Host, record: &Record) -> bool {
    let last = record.stopped_at.unwrap_or(0).max(record.last_used);
    host.now().saturating_sub(last) < STOP_GRACE_SECS
}

pub(super) fn hold(pool: &Pool, host: &dyn Host, record: &Record, procs: &Snapshot<'_>) -> Hold {
    hold_known(
        pool,
        host,
        record,
        record.held && pool.busy(record.slot),
        procs,
    )
}

pub(super) fn hold_known(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    busy: bool,
    procs: &Snapshot<'_>,
) -> Hold {
    hold_without_git(pool, host, record, busy, procs)
        .unwrap_or_else(|| hold_by_git(pool, host, record))
}

pub(super) fn hold_without_git(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    busy: bool,
    procs: &Snapshot<'_>,
) -> Option<Hold> {
    if !record.held {
        return Some(Hold::Free);
    }
    let path = pool.slot_path(record.slot);
    if busy || holder_alive(host, record) || procs.inside(&path) != Some(false) {
        return Some(Hold::Alive);
    }
    None
}

pub(super) fn hold_by_git(pool: &Pool, host: &dyn Host, record: &Record) -> Hold {
    keep(host, &pool.main, &pool.slot_path(record.slot))
        .map_or(Hold::Reclaimable, |kept| Hold::Waiting(kept.holder_gone()))
}

pub(super) fn holds_of(
    pool: &Pool,
    host: &dyn Host,
    records: &[Record],
    busy_flags: &[bool],
    procs: &Snapshot<'_>,
) -> Vec<Hold> {
    let cheap: Vec<Option<Hold>> = records
        .iter()
        .zip(busy_flags)
        .map(|(record, busy)| hold_without_git(pool, host, record, record.held && *busy, procs))
        .collect();
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(records.len());
        for (record, found) in records.iter().zip(cheap) {
            workers.push(found.ok_or_else(|| scope.spawn(move || hold_by_git(pool, host, record))));
        }
        workers
            .into_iter()
            .map(|slot| match slot {
                Ok(hold) => hold,
                Err(worker) => worker.join().unwrap_or_else(|panic| resume_unwind(panic)),
            })
            .collect()
    })
}

pub(super) fn surplus_slots(
    pool: &Pool,
    host: &dyn Host,
    records: &[Record],
    limit: &SurplusLimit<'_>,
    procs: &Snapshot<'_>,
) -> Vec<u32> {
    let max = host.max_slots();
    if max == 0 {
        return Vec::new();
    }
    let mut want = limit.total.saturating_sub(max);
    if want == 0 && limit.low_disk {
        want = 1;
    }
    if want == 0 {
        return Vec::new();
    }
    let Some(servers) = host.servers_checked() else {
        return Vec::new();
    };
    let mut candidates: Vec<&Record> = records
        .iter()
        .filter(|record| {
            !limit.keep.contains(&record.slot) && !record.held && !record.health.broken
        })
        .collect();
    candidates.sort_by_key(|record| (record.last_used, record.slot));
    let mut unused = candidates
        .into_iter()
        .filter(|record| !in_use(pool, record, procs, &servers))
        .map(|record| record.slot);
    let at_once = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let mut picked = Vec::new();
    while host.interrupted().is_none() {
        // Why: no more slots than are still wanted, so that no check is for nothing.
        let next: Vec<u32> = unused
            .by_ref()
            .take(want.saturating_sub(picked.len()).min(at_once))
            .collect();
        if next.is_empty() {
            break;
        }
        picked.extend(without_work(pool, host, &next));
    }
    picked
}

fn without_work(pool: &Pool, host: &dyn Host, slots: &[u32]) -> Vec<u32> {
    let empty = |slot: u32| keep_on_reuse(host, &pool.main, &pool.slot_path(slot)).is_none();
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(slots.len());
        for slot in slots {
            workers.push((*slot, scope.spawn(move || empty(*slot))));
        }
        workers
            .into_iter()
            .filter_map(|(slot, worker)| {
                worker
                    .join()
                    .unwrap_or_else(|panic| resume_unwind(panic))
                    .then_some(slot)
            })
            .collect()
    })
}

fn in_use(pool: &Pool, record: &Record, procs: &Snapshot<'_>, servers: &[Server]) -> bool {
    let path = pool.slot_path(record.slot);
    pool.busy(record.slot) || procs.inside(&path) != Some(false) || server_in(servers, &path)
}

pub(super) fn deletable(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    procs: &Snapshot<'_>,
    servers: &[Server],
) -> bool {
    if record.held || record.health.broken {
        return false;
    }
    !in_use(pool, record, procs, servers)
        && keep_on_reuse(host, &pool.main, &pool.slot_path(record.slot)).is_none()
}

pub(super) fn delete_surplus(pool: &Pool, host: &dyn Host, keep: &[u32], low_disk: bool) {
    let Ok(records) = pool.read_records() else {
        return;
    };
    let total = records
        .readable
        .iter()
        .filter(|record| !record.health.broken)
        .count()
        .saturating_add(records.unreadable.len());
    let picked = surplus_slots(
        pool,
        host,
        &records.readable,
        &SurplusLimit {
            keep,
            low_disk,
            total,
        },
        &Snapshot::new(host),
    );
    if picked.is_empty() {
        return;
    }
    let Ok(_lock) = pool.lock() else {
        return;
    };
    let Some(servers) = host.servers_checked() else {
        return;
    };
    let bases = scan_output_bases(&host.output_roots(&servers));
    let procs = Snapshot::new(host);
    let trash = Trash::of(pool);
    for slot in picked {
        let Some(record) = pool.record(slot) else {
            continue;
        };
        if deletable(pool, host, &record, &procs, &servers) {
            drop(delete_slot(pool, host, slot, &bases, Some(&trash), None));
        }
    }
}

pub(super) fn reclaimable(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    procs: &Snapshot<'_>,
) -> bool {
    matches!(hold(pool, host, record, procs), Hold::Reclaimable)
}

pub(super) fn describe_holder(pool: &Pool, host: &dyn Host, record: &Record) -> String {
    record
        .holder(pool.busy(record.slot) || holder_alive(host, record))
        .unwrap_or_else(|| "nobody".to_owned())
}
