use crate::WorktreeError;
use crate::git::{self, Refs};
use crate::host::{Host, OutputBase, Server, Snapshot, same_path, scan_output_bases};
use crate::keep::{Keep, keep, keep_on_reuse, touched_within};
use crate::pool::{Health, Pool, Record, Who};
use core::cell::Cell;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use std::path::{Path, PathBuf};

use super::add::busy_error;
use super::hold::{hold_known, holder_alive, stamp};
use super::list::stop_check;
use super::plan::base_in_use;
use super::reclaim::{drop_base, drop_bases, reclaim};
use super::sweep::sweep;
use super::trash::Trash;
use super::{
    EXTERNAL_GRACE_SECS, FREE_LOCK_REASON, Hold, IN_USE, LINGER_STEP, Released, Teardown, Warning,
};

#[inline]
pub fn claim(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    workspace: &Path,
) -> Result<Option<u32>, WorktreeError> {
    let Some(slot) = pool.slot_of(workspace) else {
        return Ok(None);
    };
    if !pool
        .record(slot)
        .is_some_and(|record| record.claimable_by(who))
    {
        return Ok(None);
    }
    let _lock = pool.lock()?;
    let Some(mut record) = pool.record(slot).filter(|record| record.claimable_by(who)) else {
        return Ok(None);
    };
    record.lease_to(who);
    stamp(host, &mut record);
    pool.write(&record)?;
    Ok(Some(slot))
}

#[inline]
pub fn release(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    path: &Path,
    force: bool,
) -> Result<Released, WorktreeError> {
    let mut released = match pool.slot_of(path) {
        Some(slot) => {
            let _lock = pool.lock()?;
            release_locked(pool, host, who, slot, None, force)?
        }
        None => release_external(pool, host, path, force)?,
    };
    released.warnings.extend(reclaim(pool, host, None));
    released.warnings.extend(sweep(pool, host));
    Ok(released)
}

pub(crate) fn release_lease(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    lease: &Record,
) -> Result<Released, WorktreeError> {
    let _lock = pool.lock()?;
    release_locked(pool, host, who, lease.slot, Some(lease), false)
}

pub(super) fn orphan_record(pool: &Pool, slot: u32) -> Option<Record> {
    let path = pool.slot_path(slot);
    let checkout = pool
        .checkouts()
        .ok()?
        .into_iter()
        .find(|checkout| same_path(&checkout.path, &path))?;
    Some(Record {
        agent: None,
        boot_id: None,
        branch: checkout.branch,
        health: Health::default(),
        held: true,
        last_branch: None,
        last_used: 0,
        leased_at: 0,
        lock_digest: None,
        pid: None,
        pid_start: None,
        session: None,
        slot,
        stopped_at: None,
        unclaimed: false,
    })
}

fn gone_slot(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    branch: Option<String>,
    force: bool,
) -> Result<Released, WorktreeError> {
    let path = pool.slot_path(slot);
    if !force {
        ensure_pushed(pool, host, slot, &path)?;
        if pool.record(slot).is_none() && !matches!(git::registered(&pool.main, &path), Ok(None)) {
            return Err(slot_kept(slot, &path, Keep::Missing));
        }
    }
    pool.forget(slot);
    Ok(Released {
        already_free: true,
        branch,
        path,
        removed: false,
        slot: Some(slot),
        warnings: Vec::new(),
    })
}

fn slot_kept(slot: u32, path: &Path, kept: Keep) -> WorktreeError {
    WorktreeError::refused(
        kept.code(),
        &format!("slot {slot} at {} {}", path.display(), kept.next_step()),
    )
}

pub(super) fn ensure_pushed(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    slot_path: &Path,
) -> Result<(), WorktreeError> {
    keep(host, &pool.main, slot_path).map_or(Ok(()), |kept| Err(slot_kept(slot, slot_path, kept)))
}

pub(super) fn release_locked(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    slot: u32,
    expected: Option<&Record>,
    force: bool,
) -> Result<Released, WorktreeError> {
    let slot_path = pool.slot_path(slot);
    let Some(record) = pool.record(slot).or_else(|| orphan_record(pool, slot)) else {
        if !slot_path.exists() {
            return gone_slot(pool, host, slot, None, force);
        }
        return Err(WorktreeError::usage(
            "not_a_slot",
            &format!("slot {slot} has no lease record; pass a path from dx worktree list"),
        ));
    };
    if expected.is_some_and(|lease| !same_lease(&record, lease)) {
        return Err(WorktreeError::refused(
            "lease_changed",
            &format!("slot {slot} was leased again; run dx worktree list to see its holder"),
        ));
    }
    if !slot_path.exists() {
        return gone_slot(pool, host, slot, record.branch, force);
    }
    // Why: no lease takes a slot that keeps work, so without this mark a forced release would leave a slot that
    // nothing uses or deletes.
    let given_up = if force {
        keep_on_reuse(host, &pool.main, &slot_path)
    } else {
        None
    };
    let mut warnings: Vec<Warning> = given_up
        .map(|kept| Warning {
            code: NoticeCode::Error(kept.error_code()),
            message: format!(
                "slot {slot} still has work that a new lease would discard ({}); `dx worktree prune --apply` will delete it",
                kept.reason()
            ),
        })
        .into_iter()
        .collect();
    if !record.held {
        if given_up.is_some() {
            stop_check(host)?;
            let mut marked = record;
            marked.health.discard = true;
            pool.write(&marked)?;
        }
        return Ok(Released {
            already_free: true,
            branch: None,
            path: slot_path,
            removed: false,
            slot: Some(slot),
            warnings,
        });
    }
    let Some(_quiet) = pool.try_quiet(slot)? else {
        return Err(busy_error(pool, slot));
    };
    let mut lingering = false;
    let reclaimable = force || record.held_by(who) || {
        let (hold, left) = settled_hold(pool, host, &record)?;
        lingering = left;
        matches!(hold, Hold::Reclaimable)
    };
    stop_check(host)?;
    if !reclaimable && who.bypass {
        warnings.push(Warning {
            code: NoticeCode::Error(ErrorCode::SlotLeased),
            message: format!(
                "slot {slot} is leased to {}; released it anyway in bypass mode",
                record
                    .holder(holder_alive(host, &record))
                    .unwrap_or_else(|| "nobody".to_owned())
            ),
        });
    } else if !reclaimable {
        return Err(WorktreeError::usage(
            "slot_leased",
            &format!(
                "slot {slot} is leased to {}; only that holder can release it unless it is reclaimable, or pass --force{}",
                record
                    .holder(holder_alive(host, &record))
                    .unwrap_or_else(|| "nobody".to_owned()),
                if lingering {
                    " (a process is still running inside the slot)"
                } else {
                    ""
                }
            ),
        ));
    }
    if !force {
        ensure_pushed(pool, host, slot, &slot_path)?;
    }
    free_held(pool, host, &record, given_up.is_some())?;
    Ok(Released {
        already_free: false,
        branch: record.branch,
        path: slot_path,
        removed: false,
        slot: Some(slot),
        warnings,
    })
}

pub(super) fn settled_hold(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
) -> Result<(Hold, bool), WorktreeError> {
    let path = pool.slot_path(record.slot);
    let mut left = host.linger_wait();
    loop {
        let snapshot = Snapshot::new(host);
        let hold = hold_known(pool, host, record, false, &snapshot);
        let lingering = snapshot.inside_besides_ancestors(&path) == Some(true);
        if !matches!(hold, Hold::Alive)
            || !lingering
            || left.is_zero()
            || holder_alive(host, record)
        {
            return Ok((hold, lingering));
        }
        stop_check(host)?;
        let step = LINGER_STEP.min(left);
        host.pause(step);
        left = left.saturating_sub(step);
    }
}

pub(super) fn same_lease(record: &Record, lease: &Record) -> bool {
    record.held == lease.held
        && record.branch == lease.branch
        && record.session == lease.session
        && record.agent == lease.agent
        && record.leased_at == lease.leased_at
}

pub(super) fn free_held(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    discard: bool,
) -> Result<(), WorktreeError> {
    let slot_path = pool.slot_path(record.slot);
    let server_left = stop_server(host, &slot_path);
    stop_check(host)?;
    if !server_left {
        drop_slot_bases(host, &slot_path);
    }
    let _unused11 = git::run(&slot_path, &["switch", "--quiet", "--detach"])?;
    git::lock_worktree(&slot_path, FREE_LOCK_REASON);
    let mut freed = record.clone();
    freed.last_branch = record.branch.clone().or_else(|| record.last_branch.clone());
    freed.free();
    freed.health.discard = discard;
    freed.last_used = host.now();
    pool.write(&freed)
}

pub(super) fn external_checkout(pool: &Pool, path: &Path) -> Option<git::Checkout> {
    pool.checkouts().ok()?.into_iter().find(|checkout| {
        !same_path(&checkout.path, &pool.main)
            && pool.slot_of(&checkout.path).is_none()
            && same_path(&checkout.path, path)
    })
}

pub(super) fn bases_of<'life_a>(
    bases: &'life_a [OutputBase],
    path: &Path,
) -> Vec<&'life_a OutputBase> {
    bases
        .iter()
        .filter(|base| same_path(&base.workspace, path))
        .collect()
}

pub(super) fn drop_slot_bases(host: &dyn Host, path: &Path) {
    let servers = host.servers();
    let bases = scan_output_bases(&host.output_roots(&servers));
    let idle: Vec<&OutputBase> = bases_of(&bases, path)
        .into_iter()
        .filter(|base| !base_in_use(&servers, base))
        .collect();
    let _removed = drop_bases(host, &idle);
}

pub(super) fn remove_checkout(pool: &Pool, host: &dyn Host, path: &Path) -> bool {
    let unregistered = git::remove_worktree(&pool.main, path);
    let gone = host.remove_tree(path);
    if !unregistered {
        git::forget_worktree(&pool.main, path);
    }
    gone
}

pub(super) fn teardown(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    owned: Vec<&OutputBase>,
    guard: &dyn Fn() -> Option<&'static str>,
    trash: Option<&Trash>,
) -> Result<Teardown, WorktreeError> {
    let held = || {
        if Snapshot::new(host).inside(path) != Some(false) {
            return Some(Teardown::InUse);
        }
        guard().map(Teardown::Kept)
    };
    stop_check(host)?;
    if let Some(found) = held() {
        return Ok(found);
    }
    let _unused12 = stop_server(host, path);
    stop_check(host)?;
    if let Some(found) = held() {
        return Ok(found);
    }
    let gone = if trash.is_some_and(|trash| trash.take(host, path)) {
        git::forget_worktree(&pool.main, path);
        true
    } else {
        remove_checkout(pool, host, path)
    };
    let stuck = owned
        .into_iter()
        .filter(|base| !drop_base(host, base, trash))
        .cloned()
        .collect();
    Ok(Teardown::Done { gone, stuck })
}

pub(super) fn remove_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    bases: &[OutputBase],
    guard: &dyn Fn() -> Option<&'static str>,
) -> Result<Option<&'static str>, WorktreeError> {
    Ok(
        match teardown(pool, host, path, bases_of(bases, path), guard, None)? {
            Teardown::InUse => Some(IN_USE),
            Teardown::Kept(reason) => Some(reason),
            Teardown::Done { gone, stuck } => (!gone || !stuck.is_empty()).then_some("busy"),
        },
    )
}

pub(super) fn release_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    force: bool,
) -> Result<Released, WorktreeError> {
    let checkout = external_checkout(pool, path).ok_or_else(|| {
        WorktreeError::usage(
            "not_a_slot",
            &format!(
                "{} is not a dx worktree slot or a worktree of this repository; pass a path from dx worktree list",
                path.display()
            ),
        )
    })?;
    let _lock = pool.lock()?;
    let bases = scan_output_bases(&host.output_roots(&host.servers()));
    let kept = Cell::new(None);
    let guard = || {
        if force {
            return None;
        }
        let found = keep(host, &pool.main, &checkout.path);
        kept.set(found);
        found.map(Keep::reason)
    };
    if let Some(reason) = remove_external(pool, host, &checkout.path, &bases, &guard)? {
        if let Some(found) = kept.get() {
            return Err(WorktreeError::refused(
                found.code(),
                &format!("worktree {} {}", checkout.path.display(), found.next_step()),
            ));
        }
        if reason == IN_USE {
            return Err(WorktreeError::refused(
                "busy",
                &format!(
                    "worktree {} may be in use by a running process; close what works in it and run release again",
                    checkout.path.display()
                ),
            ));
        }
        return Err(WorktreeError::refused(
            "busy",
            &format!(
                "worktree {} could not be fully removed and is still on disk; its servers and git registration may already be gone, so close what holds it and run release again",
                checkout.path.display()
            ),
        ));
    }
    Ok(Released {
        already_free: false,
        branch: checkout.branch,
        path: checkout.path,
        removed: true,
        slot: None,
        warnings: Vec::new(),
    })
}

pub(super) fn external_plan_reason(
    pool: &Pool,
    host: &dyn Host,
    checkout: &git::Checkout,
    base: Option<&str>,
) -> Option<&'static str> {
    let path = &checkout.path;
    let merged = || base.is_some_and(|reference| git::is_ancestor(path, "HEAD", reference));
    external_hold(pool, host, checkout)
        .or_else(|| {
            let upstream_gone = if let Some(branch) = checkout.branch.as_deref() {
                let refs = Refs::read(&pool.main, &[branch]).unwrap_or_default();
                if !refs.tracks_origin(branch) {
                    return Some("local");
                }
                refs.on_origin(branch).is_none()
            } else {
                false
            };
            (!upstream_gone && !merged()).then_some("unmerged")
        })
        .or_else(|| external_recent(host, path))
}

pub(super) fn external_keep_reason(
    pool: &Pool,
    host: &dyn Host,
    checkout: &git::Checkout,
) -> Option<&'static str> {
    external_hold(pool, host, checkout).or_else(|| external_recent(host, &checkout.path))
}

pub(super) fn external_hold(
    pool: &Pool,
    host: &dyn Host,
    checkout: &git::Checkout,
) -> Option<&'static str> {
    let path = &checkout.path;
    if checkout.locked {
        Some("locked")
    } else if server_in(&host.servers(), path) {
        Some("server")
    } else {
        keep(host, &pool.main, path).map(Keep::reason)
    }
}

pub(super) fn external_recent(host: &dyn Host, path: &Path) -> Option<&'static str> {
    touched_within(host, path, EXTERNAL_GRACE_SECS).then_some("recent")
}

pub(super) fn server_in(servers: &[Server], path: &Path) -> bool {
    servers.iter().any(|server| {
        server
            .workspace
            .as_deref()
            .is_some_and(|workspace| same_path(workspace, path))
    })
}

pub(crate) fn stop_server(host: &dyn Host, path: &Path) -> bool {
    if !host.servers_known() {
        return !host.bazel_shutdown(path);
    }
    if !server_in(&host.servers(), path) {
        return false;
    }
    let _unused13 = host.bazel_shutdown(path);
    server_in(&host.servers(), path)
}
