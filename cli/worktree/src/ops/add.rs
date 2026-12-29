use crate::WorktreeError;
use crate::git::{self, Checkout, Refs};
use crate::host::{DiskSpace, Host, OutputBase, Snapshot, is_gone, same_path, scan_output_bases};
use crate::keep::keep_on_reuse;
use crate::pool::{Health, Pool, Record, Records, Who};
use crate::written;
use core::cmp::Reverse;
use core::mem;
use core::time::Duration;
use dx_atomic_fs::lease::ExclusiveLease;
use dx_env_vars::WORKTREE_MAX_SLOTS;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_error::stdio::counted;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::bazelrc::{copy_includes, refresh_slot_bazelrc};
use super::hold::{
    delete_surplus, describe_holder, hold, hold_known, holder_alive, reclaimable, stamp,
};
use super::list::{stop_check, unreadable_warnings};

use super::reclaim::{PRUNE_ADVICE, disk_low, drop_bases, is_low, low_disk, reclaim_locked};
use super::release::{bases_of, remove_checkout, same_lease, stop_server};
use super::slot::{delete_slot, size};
use super::sweep::sweep;
use super::trash::Trash;
use super::{
    AddRequest, Added, FREE_LOCK_REASON, Hold, Locked, Missed, STALE_AFTER_SECS, Start, Take,
    Taken, Warning,
};

pub(super) fn resolve_start(
    pool: &Pool,
    branch: &str,
    create: Option<&str>,
) -> Result<(Start, Option<String>), WorktreeError> {
    let main = &pool.main;
    if let Some(requested) = create {
        let found = git::requested(main, branch, requested);
        if found.branch_exists {
            return Err(WorktreeError::usage(
                ErrorCode::BranchExists,
                &format!("branch {branch} already exists; run the command without --create"),
            ));
        }
        let base = found.base.ok_or_else(|| {
            WorktreeError::usage(
                ErrorCode::UnknownRef,
                &format!(
                    "--create base {requested} does not name a commit; pass --create=origin/<branch> or a commit"
                ),
            )
        })?;
        return Ok((Start::Create(base), found.lock_digest));
    }
    let refs = Refs::read(main, &[branch])?;
    let start = if let Some(commit) = refs.local(branch) {
        Start::Local(commit.to_owned())
    } else if let Some(commit) = refs.on_origin(branch) {
        Start::Remote(commit.to_owned())
    } else {
        Start::Create(refs.default_base()?)
    };
    let digest = git::lock_digest(main, start.commit());
    Ok((start, digest))
}

pub(super) fn rank(
    candidates: &mut Vec<&Record>,
    branch: &str,
    digest: Option<&str>,
    distance: &dyn Fn(u32) -> usize,
) {
    candidates.sort_by_cached_key(|record| {
        (
            record.last_branch.as_deref() != Some(branch),
            digest.is_none() || record.lock_digest.as_deref() != digest,
            distance(record.slot),
            Reverse(record.last_used),
            record.slot,
        )
    });
}

fn files_to_change(slot: &Path, commit: &str) -> usize {
    git::run(
        slot,
        &["diff", "--name-only", "--no-renames", "HEAD", commit],
    )
    .map_or(usize::MAX, |listing| listing.lines().count())
}

pub(super) fn busy_error(pool: &Pool, slot: u32) -> WorktreeError {
    WorktreeError::refused(
        ErrorCode::SlotBusy,
        &format!(
            "slot {slot} at {} is running a dx command; wait for it to finish",
            pool.slot_path(slot).display()
        ),
    )
}

// Why: a dx command may end, or edits may appear, until the lock is held, so only what is read under it counts.
fn take_reusable(pool: &Pool, host: &dyn Host, seen: &Record) -> Result<Take, WorktreeError> {
    let Some(guard) = pool.try_quiet(seen.slot)? else {
        return Ok(Take::Busy);
    };
    let ready = pool
        .record(seen.slot)
        .filter(|record| same_lease(record, seen) && reusable(pool, host, record));
    stop_check(host)?;
    Ok(ready.map_or(Take::Changed, |record| {
        Take::Ready(Box::new(Taken {
            _guard: guard,
            record,
        }))
    }))
}

fn reusable(pool: &Pool, host: &dyn Host, record: &Record) -> bool {
    let procs = Snapshot::new(host);
    if record.held {
        return matches!(
            hold_known(pool, host, record, false, &procs),
            Hold::Reclaimable
        );
    }
    vacant(pool, record, &procs)
        && keep_on_reuse(host, &pool.main, &pool.slot_path(record.slot)).is_none()
}

fn vacant(pool: &Pool, record: &Record, procs: &Snapshot<'_>) -> bool {
    !record.held
        && !record.health.broken
        && procs.inside_besides_ancestors(&pool.slot_path(record.slot)) != Some(true)
}

fn first_reusable(
    pool: &Pool,
    host: &dyn Host,
    ranked: &[&Record],
    refused: &mut Vec<u32>,
) -> Result<Option<Taken>, WorktreeError> {
    for record in ranked {
        if let Take::Ready(taken) = take_reusable(pool, host, record)? {
            return Ok(Some(*taken));
        }
        refused.push(record.slot);
    }
    Ok(None)
}

fn take_over(pool: &Pool, host: &dyn Host, record: &Record) -> Result<Taken, WorktreeError> {
    match take_reusable(pool, host, record)? {
        Take::Ready(taken) => Ok(*taken),
        Take::Busy => Err(busy_error(pool, record.slot)),
        Take::Changed => Err(used_meanwhile(record.slot)),
    }
}

fn used_meanwhile(slot: u32) -> WorktreeError {
    WorktreeError::refused(
        ErrorCode::LeaseChanged,
        &format!("slot {slot} was used meanwhile; run the command again"),
    )
}

// Why: an editor can save while the Bazel server stops, so only what is read after that counts.
fn still_reusable(pool: &Pool, host: &dyn Host, record: &Record) -> Result<bool, WorktreeError> {
    stop_check(host)?;
    if record.held {
        let _unused5 = stop_server(host, &pool.slot_path(record.slot));
        stop_check(host)?;
    }
    let still = reusable(pool, host, record);
    stop_check(host)?;
    Ok(still)
}

pub(crate) fn held_on<'life_a>(
    records: &'life_a [Record],
    branch: &str,
) -> Option<&'life_a Record> {
    records
        .iter()
        .find(|record| record.held && record.branch.as_deref() == Some(branch))
}

pub(super) fn renew(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    record: &Record,
    now: u64,
) -> Result<Option<Warning>, WorktreeError> {
    if holder_alive(host, record) || who.pid == 0 || !host.process_alive(who.pid) {
        return Ok(None);
    }
    let mut renewed = record.clone();
    renewed.pid = Some(who.pid);
    stamp(host, &mut renewed);
    renewed.health.gone = false;
    renewed.last_used = now;
    pool.write(&renewed)?;
    Ok(Some(Warning {
        code: NoticeCode::HolderRenewed,
        message: format!(
            "the recorded holder of slot {} was not running; it is now pid {}",
            record.slot, who.pid
        ),
    }))
}

pub(super) fn reuse_held(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    branch: &str,
) -> Result<Option<Added>, WorktreeError> {
    let _lock = pool.lock()?;
    let records = pool.read_records()?;
    own_slot(
        pool,
        host,
        who,
        branch,
        &records.readable,
        unreadable_warnings(&records),
    )
}

fn own_slot(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    branch: &str,
    records: &[Record],
    warnings: Vec<Warning>,
) -> Result<Option<Added>, WorktreeError> {
    held_on(records, branch)
        .filter(|record| record.held_by(who) && !is_gone(&pool.slot_path(record.slot)))
        .map_or(Ok(None), |seen| give_back(pool, host, who, seen, warnings))
}

// Why: an `add` that fails frees or deletes its slot, so nobody else may get that slot before it is done.
pub(crate) fn give_back(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    seen: &Record,
    mut warnings: Vec<Warning>,
) -> Result<Option<Added>, WorktreeError> {
    let settled = pool.settled(seen.slot).map_err(|error| {
        if error.kind() == ErrorKind::WouldBlock {
            busy_error(pool, seen.slot)
        } else {
            WorktreeError::from(error)
        }
    })?;
    let Some(record) = settled.filter(|record| same_lease(record, seen)) else {
        return Ok(None);
    };
    warnings.extend(renew(pool, host, who, &record, host.now())?);
    let path = pool.slot_path(record.slot);
    refresh_slot_bazelrc(host, &pool.main, &path)?;
    Ok(Some(Added {
        base: None,
        path,
        reused: true,
        slot: record.slot,
        warnings,
    }))
}

#[inline]
pub fn add(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
) -> Result<Added, WorktreeError> {
    check_branch(&request.branch)?;
    if let Some(added) = reuse_held(pool, host, who, &request.branch)? {
        return Ok(added);
    }
    let warnings = refresh(pool, host)?;
    lease(pool, host, who, request, &[], warnings)
}

pub(crate) fn check_branch(branch: &str) -> Result<(), WorktreeError> {
    if !git::is_branch_name(branch) {
        return Err(WorktreeError::usage(
            ErrorCode::InvalidBranch,
            &format!(
                "{branch:?} is not a branch name; pick a name that git check-ref-format --branch accepts"
            ),
        ));
    }
    Ok(())
}

pub(crate) fn refresh(pool: &Pool, host: &dyn Host) -> Result<Vec<Warning>, WorktreeError> {
    let mut warnings = Vec::new();
    stop_check(host)?;
    let fetched = git::run_until(
        &pool.main,
        &["fetch", "--quiet", "origin"],
        Duration::from_secs(300),
        &|| host.interrupted(),
    );
    if let Err(error) = fetched {
        stop_check(host)?;
        if git::succeeds(&pool.main, &["remote", "get-url", "origin"]) {
            warnings.push(Warning {
                code: NoticeCode::Error(ErrorCode::FetchFailed),
                message: format!("cannot fetch origin, using local refs: {error}"),
            });
        }
    }
    warnings.extend(sweep(pool, host));
    Ok(warnings)
}

pub(crate) fn lease(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skip: &[u32],
    warnings: Vec<Warning>,
) -> Result<Added, WorktreeError> {
    let lock = pool.lock()?;
    lease_locked(pool, host, who, request, skip, warnings, lock.into())
}

pub(crate) fn lease_locked(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skipped: &[u32],
    warnings: Vec<Warning>,
    locked: Locked,
) -> Result<Added, WorktreeError> {
    let added = lease_retrying(pool, host, who, request, skipped, warnings, locked);
    Trash::of(pool).empty(host);
    added
}

fn lease_retrying(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skipped: &[u32],
    mut warnings: Vec<Warning>,
    mut locked: Locked,
) -> Result<Added, WorktreeError> {
    let mut skip = skipped.to_vec();
    let mut stuck_before = false;
    let mut skips = String::new();
    // Why: an `add` that fails prints no warnings, so the error has to name the slots it passed over.
    for warning in unreadable_warnings(&pool.read_records()?) {
        skips.push_str("; ");
        skips.push_str(&warning.message);
        warnings.push(warning);
    }
    let with_skips = |mut error: WorktreeError, passed: &str| {
        error.message.push_str(passed);
        error
    };
    loop {
        match lease_once(pool, host, who, request, &skip, warnings, locked) {
            Ok(added) => return Ok(added),
            Err(Missed::Failed(error)) => return Err(with_skips(error, &skips)),
            Err(Missed::Changed {
                slot,
                warnings: kept,
            }) => {
                warnings = kept;
                skip.push(slot);
                locked = pool.lock()?.into();
            }
            Err(Missed::Unclean {
                error,
                slot,
                stuck,
                warnings: kept,
            }) => {
                // Why: a commit that git cannot check out would leave every slot half switched, so try only one more.
                if stuck && mem::replace(&mut stuck_before, true) {
                    return Err(with_skips(error, &skips));
                }
                let advice = if stuck {
                    "fix what git names there"
                } else {
                    "fix its permissions or run `dx clean --disk --apply`"
                };
                let message = format!("skipped free slot {slot}: {}; {advice}", error.message);
                skips.push_str("; ");
                skips.push_str(&message);
                warnings = kept;
                warnings.push(Warning {
                    code: NoticeCode::SlotSkipped,
                    message,
                });
                skip.push(slot);
                locked = pool.lock()?.into();
                let records = pool.read_records()?;
                // Why: a new slot has no state of its own, so it works whenever the commit does.
                if stuck && matches!(pool_room(host, who, &records), Ok(None)) {
                    skip.extend(records.slots());
                }
            }
        }
    }
}

pub(super) fn held_branch(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    record: &Record,
    now: u64,
    warnings: &mut Vec<Warning>,
) -> Result<Option<Added>, Missed> {
    let branch = request.branch.as_str();
    let path = pool.slot_path(record.slot);
    if is_gone(&path) {
        return Err(missing_checkout(branch, &path).into());
    }
    if request.force {
        return Ok(Some(adopt(pool, host, who, record, now, warnings)?));
    }
    let held = hold(pool, host, record, &Snapshot::new(host));
    stop_check(host)?;
    if !matches!(held, Hold::Reclaimable) {
        let mut message = format!(
            "branch {branch} is held by slot {} at {}, leased to {}",
            record.slot,
            path.display(),
            describe_holder(pool, host, record)
        );
        if let Hold::Waiting(reason) = held {
            message = format!("{message}; {reason}");
        }
        if who.bypass {
            warnings.push(Warning {
                code: NoticeCode::BranchTakenOver,
                message: format!("{message}; took it over in bypass mode"),
            });
            return Ok(Some(adopt(pool, host, who, record, now, warnings)?));
        }
        message.push_str("; pick another branch or pass --force to take it over");
        return Err(WorktreeError::refused(ErrorCode::BranchHeld, &message).into());
    }
    Ok(None)
}

pub(crate) fn adopt(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    record: &Record,
    now: u64,
    warnings: &mut Vec<Warning>,
) -> Result<Added, WorktreeError> {
    let settled = pool
        .while_quiet(record.slot, || pool.record(record.slot))
        .ok_or_else(|| busy_error(pool, record.slot))?;
    let Some(mut adopted) = settled.filter(|found| same_lease(found, record)) else {
        return Err(WorktreeError::refused(
            ErrorCode::LeaseChanged,
            &format!(
                "slot {} was freed meanwhile; run the command again",
                record.slot
            ),
        ));
    };
    adopted.lease_to(who);
    stamp(host, &mut adopted);
    adopted.last_used = now;
    pool.write(&adopted)?;
    Ok(Added {
        base: None,
        path: pool.slot_path(record.slot),
        reused: true,
        slot: record.slot,
        warnings: mem::take(warnings),
    })
}

fn missing_checkout(branch: &str, path: &Path) -> WorktreeError {
    let shown = path.display();
    WorktreeError::refused(
        ErrorCode::BranchHeld,
        &format!(
            "branch {branch} is checked out at {shown}, which is missing; move that directory back, pick another branch, or run `dx worktree release --force {shown}` to give up the staged changes and commits that git still has of it"
        ),
    )
}

pub(super) fn ensure_not_checked_out(
    pool: &Pool,
    checkouts: &[Checkout],
    branch: &str,
    takeover: Option<&Record>,
) -> Result<(), WorktreeError> {
    for checkout in checkouts {
        if checkout.branch.as_deref() == Some(branch)
            && !takeover
                .is_some_and(|record| same_path(&checkout.path, &pool.slot_path(record.slot)))
        {
            if is_gone(&checkout.path) {
                return Err(missing_checkout(branch, &checkout.path));
            }
            return Err(WorktreeError::refused(
                ErrorCode::BranchHeld,
                &format!(
                    "branch {branch} is checked out at {p}; cd {p} or pick another branch",
                    p = checkout.path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn choose(
    pool: &Pool,
    host: &dyn Host,
    records: &[Record],
    branch: &str,
    (commit, digest): (&str, Option<&str>),
    skip: &[u32],
    refused: &mut Vec<u32>,
) -> Result<Option<Taken>, WorktreeError> {
    let procs = Snapshot::new(host);
    let distance = |slot| files_to_change(&pool.slot_path(slot), commit);
    let mut free: Vec<&Record> = records
        .iter()
        .filter(|record| !skip.contains(&record.slot) && vacant(pool, record, &procs))
        .collect();
    rank(&mut free, branch, digest, &distance);
    if let Some(taken) = first_reusable(pool, host, &free, refused)? {
        return Ok(Some(taken));
    }
    let mut candidates: Vec<&Record> = records
        .iter()
        .filter(|record| !skip.contains(&record.slot) && reclaimable(pool, host, record, &procs))
        .collect();
    stop_check(host)?;
    rank(&mut candidates, branch, digest, &distance);
    first_reusable(pool, host, &candidates, refused)
}

pub(super) fn pool_room(
    host: &dyn Host,
    who: &Who,
    records: &Records,
) -> Result<Option<Warning>, WorktreeError> {
    let max = host.max_slots();
    let total = records.slots().count();
    if max == 0 || total < max {
        return Ok(None);
    }
    let held = records.readable.iter().filter(|record| record.held).count();
    let full = format!(
        "{}, {held} of them held, and {WORKTREE_MAX_SLOTS} is {max}; the others are in use, broken or keep work a new lease would discard",
        counted(total, "slot exists", "slots exist")
    );
    if who.bypass {
        return Ok(Some(Warning {
            code: NoticeCode::Error(ErrorCode::PoolFull),
            message: format!("{full}; added a slot anyway in bypass mode"),
        }));
    }
    Err(WorktreeError::refused(
        ErrorCode::PoolFull,
        &format!(
            "{full}; release a slot with `dx worktree release`, delete those `dx clean --disk` lists, or raise {WORKTREE_MAX_SLOTS}"
        ),
    ))
}

pub(super) fn stale_slots(records: &[Record], chosen: Option<&Record>, now: u64) -> Vec<u32> {
    records
        .iter()
        .filter(|record| {
            !record.held
                && Some(record.slot) != chosen.map(|picked| picked.slot)
                && (record.health.broken
                    || now.saturating_sub(record.last_used) >= STALE_AFTER_SECS)
        })
        .map(|record| record.slot)
        .collect()
}

pub(super) fn delete_stale(pool: &Pool, host: &dyn Host, stale: &[u32]) {
    let bases = if stale.is_empty() {
        Vec::new()
    } else {
        scan_output_bases(&host.output_roots(&host.servers()))
    };
    let trash = Trash::of(pool);
    for slot in stale {
        // Why: a forced release may have given up another holder's work, so an unrelated `add` never deletes it.
        drop(delete_slot(pool, host, *slot, &bases, Some(&trash), None));
    }
}

pub(super) fn disk_pressure(
    pool: &Pool,
    host: &dyn Host,
    branch: &str,
    slot: u32,
    reuse: Option<u32>,
    lock: &ExclusiveLease,
) -> Result<(bool, Option<Warning>), WorktreeError> {
    let low = low_disk(host, &pool.base);
    let low_now = low.is_some();
    let mut warning = low.map(|found| reclaim_locked(pool, host, Some(slot), found, lock));
    if let Some((dropped, still_low)) = make_room(pool, host, branch, reuse)? {
        let advice = if still_low { PRUNE_ADVICE } else { "" };
        match warning.as_mut() {
            Some(found) => {
                // Why: the reclaim advice was written before make_room freed space; only the disk after make_room decides it.
                let reclaimed = found
                    .message
                    .strip_suffix(PRUNE_ADVICE)
                    .unwrap_or(&found.message);
                found.message = format!("{reclaimed}; {dropped}{advice}");
            }
            None => {
                warning = Some(Warning {
                    code: NoticeCode::DiskLow,
                    message: format!("{dropped}{advice}"),
                });
            }
        }
    }
    Ok((low_now, warning))
}

pub(super) fn holder_gone(host: &dyn Host, who: &Who) -> Option<Warning> {
    if host.process_alive(who.pid) {
        return None;
    }
    Some(Warning {
        code: NoticeCode::HolderGone,
        message: format!(
            "holder pid {} is not running, so the slot can be reclaimed once its tree is clean and pushed; run add from the long-lived agent shell",
            who.pid
        ),
    })
}

pub(super) fn new_placeholder(
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    slot: u32,
    chosen: Option<&Record>,
    now: u64,
) -> Record {
    let mut placeholder = Record {
        agent: who.agent.clone(),
        boot_id: None,
        branch: Some(request.branch.clone()),
        given_up: None,
        health: Health::default(),
        held: true,
        last_branch: chosen
            .and_then(|record| record.branch.clone().or_else(|| record.last_branch.clone())),
        last_used: now,
        leased_at: now,
        lock_digest: chosen.and_then(|record| record.lock_digest.clone()),
        pid: Some(who.pid),
        pid_start: None,
        session: who.session.clone(),
        slot,
        stopped_at: None,
        unclaimed: request.unclaimed,
    };
    stamp(host, &mut placeholder);
    placeholder
}

pub(super) fn free_failed_slot(pool: &Pool, slot: u32, placeholder: &Record) {
    let mut freed = placeholder.clone();
    freed.free();
    drop(pool.write(&freed));
    git::lock_worktree(&pool.slot_path(slot), FREE_LOCK_REASON);
}

pub(crate) fn remove_fresh_slot(
    pool: &Pool,
    host: &dyn Host,
    placeholder: &Record,
) -> Result<(), WorktreeError> {
    let _lock = pool.lock()?;
    if pool
        .record(placeholder.slot)
        .is_some_and(|record| same_lease(&record, placeholder))
    {
        drop(remove_checkout(
            pool,
            host,
            &pool.slot_path(placeholder.slot),
        ));
        pool.remove(placeholder.slot);
    }
    Ok(())
}

pub(super) fn lease_once(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    request: &AddRequest,
    skip: &[u32],
    mut warnings: Vec<Warning>,
    Locked { lock, checkouts }: Locked,
) -> Result<Added, Missed> {
    let branch = request.branch.as_str();
    let seen = pool.read_records()?.readable;
    if let Some(added) = own_slot(pool, host, who, branch, &seen, warnings.clone())? {
        return Ok(added);
    }
    let checkouts = match checkouts {
        Some(found) => found,
        None => pool.forget_missing(host, &lock)?,
    };
    let now = host.now();
    let records = pool.read_records()?;
    let takeover = match held_on(&records.readable, branch) {
        Some(record) => {
            if let Some(added) = held_branch(pool, host, who, request, record, now, &mut warnings)?
            {
                return Ok(added);
            }
            Some(record)
        }
        None => None,
    };
    let taken_over = takeover
        .map(|record| take_over(pool, host, record))
        .transpose()?;
    ensure_not_checked_out(pool, &checkouts, branch, takeover)?;
    let (start, digest) = resolve_start(pool, branch, request.create.as_deref())?;
    let mut refused = Vec::new();
    let taken = match taken_over {
        Some(taken) => Some(taken),
        None => choose(
            pool,
            host,
            &records.readable,
            branch,
            (start.commit(), digest.as_deref()),
            skip,
            &mut refused,
        )?,
    };
    let chosen = taken.as_ref().map(|found| &found.record);
    delete_stale(pool, host, &stale_slots(&records.readable, chosen, now));
    if chosen.is_none() {
        warnings.extend(pool_room(host, who, &pool.read_records()?)?);
    }
    let fresh = chosen.is_none();
    let (slot, _quiet) = if let Some(found) = &taken {
        (found.record.slot, None)
    } else {
        let (number, guard) = pool.next_slot(&records, &checkouts)?;
        (number, Some(guard))
    };
    let reuse = chosen
        .filter(|record| !record.held)
        .map(|record| record.slot);
    let (low_now, disk_warning) = disk_pressure(pool, host, branch, slot, reuse, &lock)?;
    warnings.extend(disk_warning);
    warnings.extend(holder_gone(host, who));
    let placeholder = new_placeholder(host, who, request, slot, chosen, now);
    stop_check(host)?;
    if fresh {
        fs::create_dir_all(pool.slot_path(slot)).map_err(WorktreeError::from)?;
    }
    pool.write(&placeholder)?;
    drop(lock);
    let path = pool.slot_path(slot);
    if let Some(found) = &taken {
        let still = still_reusable(pool, host, &found.record);
        if !matches!(still, Ok(true)) {
            pool.write(&found.record)?;
            let _unchanged = still?;
            return Err(if takeover.is_some() {
                used_meanwhile(slot).into()
            } else {
                Missed::Changed { slot, warnings }
            });
        }
    }
    let detached = if fresh {
        Ok(())
    } else {
        detach_slot(&path, start.commit())
    };
    let stuck = detached.is_err();
    let outcome = detached.and_then(|()| {
        switch_slot(
            pool,
            host,
            &SlotSwitch {
                branch,
                fresh,
                slot,
                start: &start,
            },
        )
    });
    if let Err(mut error) = outcome {
        if fresh {
            if let Err(left) = remove_fresh_slot(pool, host, &placeholder) {
                let shown = path.display();
                error.message = format!(
                    "{}; slot {slot} at {shown} is left behind ({}); run `dx worktree release {shown}`",
                    error.message, left.message
                );
            }
        } else {
            free_failed_slot(pool, slot, &placeholder);
            if takeover.is_none() && error.code == ErrorCode::SlotUnclean {
                return Err(Missed::Unclean {
                    error,
                    slot,
                    stuck,
                    warnings,
                });
            }
        }
        return Err(error.into());
    }
    let mut record = placeholder;
    record.lock_digest = digest;
    pool.write(&record)?;
    // Why: a slot that this `add` could not reuse cannot be deleted either, and to check it again takes several git processes.
    refused.push(slot);
    delete_surplus(pool, host, &refused, low_now);
    Ok(Added {
        base: match start {
            Start::Create(base) => Some(base.name),
            Start::Local(_) | Start::Remote(_) => None,
        },
        path,
        reused: false,
        slot,
        warnings,
    })
}

pub(super) fn clean_slot(host: &dyn Host, path: &Path) -> Result<(), WorktreeError> {
    const CLEAN: [&str; 4] = ["clean", "-ffdxq", "-e", "/bazel-*"];
    let unclean = |reason: String| {
        WorktreeError::refused(
            ErrorCode::SlotUnclean,
            &format!("cannot clean {}: {reason}", path.display()),
        )
    };
    if git::run(path, &CLEAN).is_ok() {
        return Ok(());
    }
    let listing = git::run(path, &["ls-files", "-z", "--others", "--directory"])
        .map_err(|error| unclean(error.message))?;
    for entry in listing
        .split('\0')
        .filter(|entry| !entry.is_empty() && !entry.starts_with("bazel-"))
    {
        let full = path.join(entry.trim_end_matches('/'));
        dx_tool_sys::fs::make_writable(&full);
        if entry.ends_with('/') && host.remove_tree(&full).is_err() {
            return Err(unclean(format!("{entry} cannot be deleted")));
        }
    }
    let _unused3 = git::run(path, &CLEAN).map_err(|error| unclean(error.message))?;
    Ok(())
}

pub(super) fn make_room(
    pool: &Pool,
    host: &dyn Host,
    branch: &str,
    reuse: Option<u32>,
) -> Result<Option<(String, bool)>, WorktreeError> {
    let full = |space: Option<DiskSpace>| space.filter(|found| crate::disk::is_full(found.free));
    let Some(mut space) = full(host.disk_space(&pool.base)) else {
        return Ok(None);
    };
    if let Some(slot) = reuse {
        let path = pool.slot_path(slot);
        let bases = scan_output_bases(&host.output_roots(&host.servers()));
        let owned: Vec<&OutputBase> = bases_of(&bases, &path)
            .into_iter()
            .filter(|base| disk_low(host, &base.dir))
            .collect();
        if !owned.is_empty() && !stop_server(host, &path) {
            let _dropped = drop_bases(host, &owned);
            let after = host.disk_space(&pool.base);
            if let Some(still) = full(after) {
                space = still;
            } else {
                let free = after.map_or_else(|| "unknown".to_owned(), |found| size(found.free));
                return Ok(Some((
                    format!(
                        "disk full: {} free; removed the output bases of slot {slot}, which this lease reuses; {free} free now",
                        size(space.free)
                    ),
                    after.is_some_and(is_low),
                )));
            }
        }
    }
    Err(WorktreeError::refused(
        ErrorCode::DiskFull,
        &format!(
            "disk full: {} free at {}; cannot check out {branch}; free disk space with `dx clean --disk --apply --bases`",
            size(space.free),
            pool.base.display()
        ),
    ))
}

pub(super) struct SlotSwitch<'input> {
    branch: &'input str,
    fresh: bool,
    slot: u32,
    start: &'input Start,
}

fn detach_slot(path: &Path, commit: &str) -> Result<(), WorktreeError> {
    git::unlock_worktree(path);
    git::run(path, &["switch", "--quiet", "--force", "--detach", commit])
        .map(drop)
        .map_err(|error| {
            WorktreeError::refused(
                ErrorCode::SlotUnclean,
                &format!("cannot switch {}: {}", path.display(), error.message),
            )
        })
}

pub(super) fn switch_slot(
    pool: &Pool,
    host: &dyn Host,
    switch: &SlotSwitch<'_>,
) -> Result<(), WorktreeError> {
    let SlotSwitch {
        branch,
        fresh,
        slot,
        start,
    } = *switch;
    let path = pool.slot_path(slot);
    stop_check(host)?;
    if fresh {
        fs::create_dir_all(&pool.base).map_err(WorktreeError::from)?;
        let _unused4 = git::run(
            &pool.main,
            &[
                OsStr::new("worktree"),
                OsStr::new("add"),
                OsStr::new("--detach"),
                OsStr::new("--quiet"),
                path.as_os_str(),
                OsStr::new(start.commit()),
            ],
        )?;
    } else {
        clean_slot(host, &path)?;
        written::drop_unreadable_copies(&path).map_err(|unread| {
            WorktreeError::refused(ErrorCode::SlotUnclean, &unread.to_string())
        })?;
    }
    let ready = switch_to_branch(&path, branch, start)
        .and_then(|()| copy_includes(host, &pool.main, &path).map(drop));
    if ready.is_err() {
        leave_branch(host, &path, branch, start);
    }
    ready
}

fn switch_to_branch(path: &Path, branch: &str, start: &Start) -> Result<(), WorktreeError> {
    let _switched = match start {
        Start::Local(_) => git::run(path, &["switch", "--quiet", branch])?,
        Start::Create(_) | Start::Remote(_) => git::run(
            path,
            &[
                "switch",
                "--quiet",
                "-c",
                branch,
                "--no-track",
                start.commit(),
            ],
        )?,
    };
    if matches!(start, Start::Remote(_)) {
        let upstream = format!("--set-upstream-to=origin/{branch}");
        let _tracked = git::run(path, &["branch", "--quiet", &upstream, branch])?;
    }
    Ok(())
}

fn leave_branch(host: &dyn Host, path: &Path, branch: &str, start: &Start) {
    if git::current_branch(path).as_deref() != Some(branch) {
        return;
    }
    // Why: on a full disk git can leave the branch only once the copied files are gone.
    drop(clean_slot(host, path));
    drop(git::run(path, &["switch", "--quiet", "--detach"]));
    let created = !matches!(start, Start::Local(_));
    // Why: `git branch -d` compares with HEAD, which has a hook's new commits too unless it is still the start commit.
    if created && git::line(path, &["rev-parse", "HEAD"]).is_ok_and(|head| head == start.commit()) {
        drop(git::run(path, &["branch", "--quiet", "-d", branch]));
    }
}
