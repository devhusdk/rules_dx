use crate::WorktreeError;
use crate::fingerprint::fingerprint;
use crate::git::{self, Refs};
use crate::host::{Host, OutputBase, Server, Snapshot, resolved, same_path, scan_output_bases};
use crate::keep::{Keep, is_empty_or_gone, keep, keep_on_reuse, refusal, touched_within};
use crate::pool::{Health, Pool, Record, Records, Who};
use core::cell::Cell;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::add::busy_error;
use super::hold::{hold_known, holder_alive, stamp};
use super::list::stop_check;
use super::plan::base_in_use;
use super::reclaim::{drop_base, reclaim};
use super::sweep::sweep;
use super::trash::Trash;
use super::{
    EXTERNAL_GRACE_SECS, FREE_LOCK_REASON, Hold, IN_USE, LINGER_STEP, Released, Teardown, Warning,
    is_delete_failure, skip_reason,
};

struct Work {
    before: Option<String>,
    inner_bases: Vec<PathBuf>,
    kept: Keep,
}

impl Work {
    fn new(host: &dyn Host, slot_path: &Path, kept: Keep) -> Self {
        let inner_bases = bases_inside(host, slot_path);
        Self {
            before: fingerprint(host, slot_path, &inner_bases),
            inner_bases,
            kept,
        }
    }

    // Why: the cleanup changes an output base inside the slot, so the two fingerprints without it show other changes.
    fn give_up(&self, host: &dyn Host, slot_path: &Path) -> Option<String> {
        let before = self.before.clone()?;
        if self.inner_bases.is_empty() {
            return Some(before);
        }
        let all = fingerprint(host, slot_path, &[])?;
        (fingerprint(host, slot_path, &self.inner_bases)? == before).then_some(all)
    }

    fn warning(&self, slot: u32, given_up: bool) -> Warning {
        Warning {
            code: NoticeCode::Error(self.kept.code()),
            message: format!(
                "slot {slot} still has work that a new lease would discard ({}); {}",
                self.kept.reason(),
                if given_up {
                    "`dx clean --disk --apply` will delete it unless it changes before that"
                } else {
                    "dx cannot read all of it, or it changed during the release, so `dx clean --disk` keeps it"
                }
            ),
        }
    }
}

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
        given_up: None,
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
            return Err(slot_kept(host, &pool.main, slot, &path, Keep::Missing));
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

fn slot_kept(host: &dyn Host, main: &Path, slot: u32, path: &Path, kept: Keep) -> WorktreeError {
    WorktreeError::refused(
        kept.code(),
        &format!(
            "slot {slot} at {} {}",
            path.display(),
            refusal(host, main, path, kept)
        ),
    )
}

pub(super) fn ensure_pushed(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    slot_path: &Path,
) -> Result<(), WorktreeError> {
    keep(host, &pool.main, slot_path).map_or(Ok(()), |kept| {
        Err(slot_kept(host, &pool.main, slot, slot_path, kept))
    })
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
    let Records {
        readable,
        unreadable,
    } = pool.read_records()?;
    let unread = unreadable.into_iter().find(|found| found.slot == slot);
    if let Some(found) = &unread
        && !force
    {
        return Err(found.error.clone());
    }
    let releasable = unread.is_none() || !slot_path.exists() || slot_path.join(".git").exists();
    let recorded = readable.into_iter().find(|record| record.slot == slot);
    let Some(record) = recorded
        .or_else(|| orphan_record(pool, slot))
        .filter(|_record| releasable)
    else {
        if !slot_path.exists() {
            return gone_slot(pool, host, slot, None, force);
        }
        if unread.is_some() {
            return Err(WorktreeError::refused(
                ErrorCode::RecordUnreadable,
                &format!(
                    "{shown} is no git checkout, and the lease record of slot {slot} cannot be read; move what you need out of that directory, delete it and run `dx worktree release --force {shown}` again",
                    shown = slot_path.display()
                ),
            ));
        }
        return Err(WorktreeError::usage(
            ErrorCode::NotASlot,
            &format!("slot {slot} has no lease record; pass a path from dx worktree list"),
        ));
    };
    if expected.is_some_and(|lease| !same_lease(&record, lease)) {
        return Err(WorktreeError::refused(
            ErrorCode::LeaseChanged,
            &format!("slot {slot} was leased again; run dx worktree list to see its holder"),
        ));
    }
    if !slot_path.exists() {
        return gone_slot(pool, host, slot, record.branch, force);
    }
    if record.held {
        return release_held(pool, host, who, &record, expected, force);
    }
    let mut warnings = Vec::new();
    if force && keep_on_reuse(host, &pool.main, &slot_path).is_some() {
        let Some(_quiet) = pool.try_quiet(slot)? else {
            return Err(busy_error(pool, slot));
        };
        if let Some(found) = kept_work(pool, host, slot) {
            let _stuck = clean_up(host, &slot_path)?;
            let given_up = found.give_up(host, &slot_path);
            stop_check(host)?;
            warnings.push(found.warning(slot, given_up.is_some()));
            if given_up.is_some() {
                let mut marked = record;
                marked.given_up = given_up;
                pool.write(&marked)?;
            }
        }
    }
    Ok(Released {
        already_free: true,
        branch: None,
        path: slot_path,
        removed: false,
        slot: Some(slot),
        warnings,
    })
}

// Why: no lease takes a slot that keeps work, so without this mark nothing would use or delete it.
fn kept_work(pool: &Pool, host: &dyn Host, slot: u32) -> Option<Work> {
    let path = pool.slot_path(slot);
    keep_on_reuse(host, &pool.main, &path).map(|kept| Work::new(host, &path, kept))
}

pub(crate) fn release_held(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    seen: &Record,
    expected: Option<&Record>,
    force: bool,
) -> Result<Released, WorktreeError> {
    let slot = seen.slot;
    let slot_path = pool.slot_path(slot);
    let mut warnings = Vec::new();
    let Some(quiet) = pool.try_quiet(slot)? else {
        return Err(busy_error(pool, slot));
    };
    // Why: a dx command that ended just before the lock has moved the last use of the slot.
    let record = pool.record(slot).unwrap_or_else(|| seen.clone());
    // Why: an `add` that fails gives the slot back without the pool lock, so it may be free or its earlier holder's by now.
    if !same_lease(&record, seen) {
        drop(quiet);
        return release_locked(pool, host, who, slot, expected, force);
    }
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
            ErrorCode::SlotLeased,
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
    // Why: an `add` that fails while another command holds the pool lock leaves an empty directory and its lease behind.
    if is_empty_or_gone(&slot_path) && fs::remove_dir(&slot_path).is_ok() {
        let gone = gone_slot(pool, host, slot, record.branch, force)?;
        return Ok(Released { warnings, ..gone });
    }
    let work = if force {
        kept_work(pool, host, slot)
    } else {
        ensure_pushed(pool, host, slot, &slot_path)?;
        None
    };
    let _stuck = clean_up(host, &slot_path)?;
    let given_up = work.as_ref().and_then(|found| {
        let given_up = found.give_up(host, &slot_path);
        warnings.push(found.warning(slot, given_up.is_some()));
        given_up
    });
    stop_check(host)?;
    free_held(pool, host, &record, given_up)?;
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

pub(super) fn clean_up(
    host: &dyn Host,
    slot_path: &Path,
) -> Result<Vec<(OutputBase, io::Error)>, WorktreeError> {
    let server_left = stop_server(host, slot_path);
    stop_check(host)?;
    Ok(if server_left {
        Vec::new()
    } else {
        drop_slot_bases(host, slot_path)
    })
}

fn bases_inside(host: &dyn Host, slot_path: &Path) -> Vec<PathBuf> {
    let real = resolved(slot_path);
    bases_of(
        &scan_output_bases(&host.output_roots(&host.servers())),
        slot_path,
    )
    .into_iter()
    .filter_map(|base| {
        let inside = resolved(&base.dir).strip_prefix(&real).ok()?.to_path_buf();
        Some(slot_path.join(inside))
    })
    .collect()
}

pub(super) fn free_held(
    pool: &Pool,
    host: &dyn Host,
    record: &Record,
    given_up: Option<String>,
) -> Result<(), WorktreeError> {
    let slot_path = pool.slot_path(record.slot);
    git::detach_head(&slot_path)?;
    git::lock_worktree(&slot_path, FREE_LOCK_REASON);
    let mut freed = record.clone();
    freed.last_branch = record.branch.clone().or_else(|| record.last_branch.clone());
    freed.free();
    freed.given_up = given_up;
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
        .filter(|base| same_path(&base.workspace, path) && base.kept_because().is_none())
        .collect()
}

pub(super) fn drop_slot_bases(host: &dyn Host, path: &Path) -> Vec<(OutputBase, io::Error)> {
    let servers = host.servers();
    let bases = scan_output_bases(&host.output_roots(&servers));
    bases_of(&bases, path)
        .into_iter()
        .filter(|base| !base_in_use(&servers, base))
        .filter_map(|base| {
            let error = drop_base(host, base, None).err()?;
            Some((base.clone(), error))
        })
        .collect()
}

pub(super) fn remove_checkout(pool: &Pool, host: &dyn Host, path: &Path) -> io::Result<()> {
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
        Ok(())
    } else {
        remove_checkout(pool, host, path)
    };
    let stuck = owned
        .into_iter()
        .filter_map(|base| {
            let reason = skip_reason(drop_base(host, base, trash))?;
            Some((base.clone(), reason))
        })
        .collect();
    Ok(Teardown::Done { gone, stuck })
}

pub(super) fn remove_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    bases: &[OutputBase],
    guard: &dyn Fn() -> Option<&'static str>,
) -> Result<Option<Cow<'static, str>>, WorktreeError> {
    Ok(
        match teardown(pool, host, path, bases_of(bases, path), guard, None)? {
            Teardown::InUse => Some(Cow::Borrowed(IN_USE)),
            Teardown::Kept(reason) => Some(Cow::Borrowed(reason)),
            Teardown::Done { gone, stuck } => skip_reason(gone.map(|()| true))
                .into_iter()
                .chain(stuck.into_iter().map(|(_, reason)| reason))
                .max_by_key(|reason| is_delete_failure(reason)),
        },
    )
}

pub(super) fn release_external(
    pool: &Pool,
    host: &dyn Host,
    path: &Path,
    force: bool,
) -> Result<Released, WorktreeError> {
    let _lock = pool.lock()?;
    let checkout = external_checkout(pool, path).ok_or_else(|| {
        WorktreeError::usage(
            ErrorCode::NotASlot,
            &format!(
                "{} is not a dx worktree slot or a worktree of this repository; pass a path from dx worktree list",
                path.display()
            ),
        )
    })?;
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
                &format!(
                    "worktree {} {}",
                    checkout.path.display(),
                    refusal(host, &pool.main, &checkout.path, found)
                ),
            ));
        }
        if reason == IN_USE {
            return Err(WorktreeError::refused(
                ErrorCode::Busy,
                &format!(
                    "worktree {} may be in use by a running process; close what works in it and run release again",
                    checkout.path.display()
                ),
            ));
        }
        return Err(WorktreeError::refused(
            ErrorCode::Busy,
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
