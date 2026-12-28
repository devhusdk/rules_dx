use crate::WorktreeError;

use crate::cache::slot_caches;
use crate::configs::base_of;
use crate::host::{
    Download, Host, OutputBase, Snapshot, download_used, scan_downloads, scan_output_bases,
};
use crate::pool::Pool;
use dx_atomic_fs::lease::ExclusiveLease;
use std::borrow::Cow;
use std::path::PathBuf;

use super::list::stop_check;
use super::plan::{
    drop_binary, drop_config, drop_source_build, idle_releasable, is_source_build, orphaned,
    unpinned_bazel, unused_install_bases,
};
use super::reclaim::{drop_base, drop_install_base};
use super::release::{
    clean_up, external_checkout, external_keep_reason, free_held, remove_external, same_lease,
    stop_server,
};
use super::slot::delete_slot;
use super::{
    Applied, BaseOwner, DAY_SECS, IN_USE, Leftover, PruneDownloads, PruneKept, PruneKeptBase,
    PrunePlan, PruneRelease, PruneSkippedCache, PruneSkippedDownloads, PruneSkippedSlot,
    UNDELETABLE, UNREADABLE,
};

pub(super) fn apply_releases(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
) -> Result<Vec<PruneSkippedSlot>, WorktreeError> {
    let mut skipped = Vec::new();
    for planned in &plan.releases {
        stop_check(host)?;
        let reason = release_idle(pool, host, planned).map_or_else(
            |error| Some(Cow::Owned(error.to_string())),
            |kept| kept.map(Cow::Borrowed),
        );
        if let Some(reason) = reason {
            skipped.push(PruneSkippedSlot {
                path: planned.path.clone(),
                reason,
                slot: planned.slot,
            });
        }
    }
    Ok(skipped)
}

pub(super) fn release_idle(
    pool: &Pool,
    host: &dyn Host,
    planned: &PruneRelease,
) -> Result<Option<&'static str>, WorktreeError> {
    let Some(_quiet) = pool.try_quiet(planned.slot)? else {
        return Ok(Some("busy"));
    };
    let Some(record) = pool
        .record(planned.slot)
        .filter(|record| same_lease(record, &planned.record))
    else {
        return Ok(Some("leased again"));
    };
    let servers = host.servers();
    let bases = scan_output_bases(&host.output_roots(&servers));
    if !idle_releasable(pool, host, &servers, &bases, &record, &Snapshot::new(host)) {
        return Ok(Some(IN_USE));
    }
    clean_up(host, &pool.slot_path(record.slot))?;
    free_held(pool, host, &record, None)?;
    Ok(None)
}

pub(super) fn apply_slots(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    bases: &[OutputBase],
    skipped: &mut Vec<PruneKeptBase>,
) -> Result<Vec<PruneSkippedSlot>, WorktreeError> {
    let mut skipped_slots = Vec::new();
    for slot in &plan.slots {
        stop_check(host)?;
        let Some(record) = pool.record(slot.slot) else {
            continue;
        };
        let left = if record.held {
            Leftover {
                bases: Vec::new(),
                slot: Some("held"),
            }
        } else {
            delete_slot(pool, host, slot.slot, bases, None, Some(&record))?
        };
        if let Some(reason) = left.slot {
            skipped_slots.push(PruneSkippedSlot {
                path: slot.path.clone(),
                reason: Cow::Borrowed(reason),
                slot: slot.slot,
            });
        }
        skipped.extend(left.bases.into_iter().map(|base| PruneKeptBase {
            dir: base.dir,
            owner: BaseOwner::Orphan,
            reason: "busy",
            workspace: base.workspace,
        }));
    }
    Ok(skipped_slots)
}

pub(super) fn apply_externals(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    bases: &[OutputBase],
) -> Result<Vec<PruneKept>, WorktreeError> {
    let mut kept = Vec::new();
    for external in &plan.externals {
        let Some(checkout) = external_checkout(pool, &external.path) else {
            continue;
        };
        stop_check(host)?;
        let guard = || external_keep_reason(pool, host, &checkout);
        if let Some(reason) = remove_external(pool, host, &external.path, bases, &guard)? {
            kept.push(PruneKept {
                branch: checkout.branch,
                path: checkout.path,
                reason,
            });
        }
    }
    Ok(kept)
}

pub(super) fn apply_bases(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    skipped: &mut Vec<PruneKeptBase>,
) -> Result<(), WorktreeError> {
    let binaries = if plan.bases.iter().any(|base| base.owner == BaseOwner::Bazel) {
        unpinned_bazel(pool, host, None)
    } else {
        Ok(Vec::new())
    };
    for base in &plan.bases {
        stop_check(host)?;
        let skip = |reason| PruneKeptBase {
            dir: base.dir.clone(),
            owner: base.owner,
            reason,
            workspace: base.workspace.clone(),
        };
        if let BaseOwner::Config(slot) = base.owner {
            let reason = base_of(&base.dir, &base.workspace).map_or(Some("busy"), |owner| {
                drop_config(pool, host, slot, &owner, &base.dir)
            });
            skipped.extend(reason.map(skip));
            continue;
        }
        let owned = OutputBase {
            dir: base.dir.clone(),
            workspace: base.workspace.clone(),
        };
        let drop_output_base = || drop_base(host, &owned, None);
        if let Some(slot) = base.owner.slot() {
            let reason = if leased_or_gone(pool, slot) {
                Some("held")
            } else {
                pool.while_quiet(slot, || {
                    if leased_or_gone(pool, slot) {
                        Some("held")
                    } else if stop_server(host, &pool.slot_path(slot)) {
                        Some("server")
                    } else {
                        (!drop_output_base()).then_some("busy")
                    }
                })
                .unwrap_or_else(|| Some(gate_busy_reason(pool, slot)))
            };
            skipped.extend(reason.map(skip));
            continue;
        }
        if base.owner == BaseOwner::Bazel {
            let Ok(found) = &binaries else {
                skipped.push(skip(UNREADABLE));
                continue;
            };
            match found.iter().find(|binary| binary.dir == base.dir) {
                None => skipped.push(skip("pinned")),
                Some(binary) if !drop_binary(host, binary) => skipped.push(skip("busy")),
                Some(_) => {}
            }
            continue;
        }
        if base.owner == BaseOwner::Install
            && !unused_install_bases(host, &host.servers(), &host.output_roots(&host.servers()))
                .contains(&base.dir)
        {
            skipped.push(skip("server"));
            continue;
        }
        let removed = if base.owner == BaseOwner::Install {
            drop_install_base(host, &base.dir)
        } else if is_source_build(pool, &base.dir) {
            drop_source_build(host, &base.dir)
        } else {
            (base.owner != BaseOwner::Orphan || orphaned(host, &owned, DAY_SECS))
                && drop_output_base()
        };
        if !removed {
            skipped.push(skip("busy"));
        }
    }
    Ok(())
}

pub(super) fn leased_or_gone(pool: &Pool, slot: u32) -> bool {
    pool.record(slot).is_none_or(|record| record.held)
}

pub(super) fn gate_busy_reason(pool: &Pool, slot: u32) -> &'static str {
    if leased_or_gone(pool, slot) {
        "held"
    } else {
        "busy"
    }
}

pub(super) fn apply_caches(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
) -> Result<Vec<PruneSkippedCache>, WorktreeError> {
    let mut skipped_caches = Vec::new();
    for cache in &plan.caches {
        stop_check(host)?;
        let outcome = if leased_or_gone(pool, cache.slot) {
            Some("held")
        } else {
            pool.while_quiet(cache.slot, || {
                if leased_or_gone(pool, cache.slot) {
                    Some("held")
                } else {
                    let still_there =
                        slot_caches(&pool.slot_path(cache.slot)).contains(&cache.path);
                    (!still_there || !host.remove_tree(&cache.path)).then_some("busy")
                }
            })
            .unwrap_or_else(|| Some(gate_busy_reason(pool, cache.slot)))
        };
        if let Some(reason) = outcome {
            skipped_caches.push(PruneSkippedCache {
                path: cache.path.clone(),
                reason,
                slot: cache.slot,
            });
        }
    }
    Ok(skipped_caches)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dropped {
    Failed,
    Removed,
    Used,
}

fn apply_downloads(
    host: &dyn Host,
    plan: &PrunePlan,
) -> Result<(Vec<PathBuf>, Vec<PruneSkippedDownloads>), WorktreeError> {
    let mut used_downloads = Vec::new();
    let mut skipped = Vec::new();
    for downloads in &plan.downloads {
        let mut failed = 0usize;
        for entry in &downloads.entries {
            stop_check(host)?;
            let dropped = drop_download(host, entry);
            if dropped == Dropped::Failed {
                failed = failed.saturating_add(1);
            }
            if dropped != Dropped::Removed {
                used_downloads.push(entry.dir.clone());
            }
        }
        if failed > 0 {
            skipped.push(PruneSkippedDownloads::new(
                downloads.cache.clone(),
                failed,
                UNDELETABLE,
            ));
        }
    }
    Ok((used_downloads, skipped))
}

pub(crate) fn prune_apply(
    pool: &Pool,
    host: &dyn Host,
    plan: &PrunePlan,
    _lock: &ExclusiveLease,
) -> Result<Applied, WorktreeError> {
    let mut skipped_slots = apply_releases(pool, host, plan)?;
    let bases = scan_output_bases(&host.output_roots(&host.servers()));
    let mut skipped = Vec::new();
    skipped_slots.extend(apply_slots(pool, host, plan, &bases, &mut skipped)?);
    let kept = apply_externals(pool, host, plan, &bases)?;
    apply_bases(pool, host, plan, &mut skipped)?;
    let skipped_caches = apply_caches(pool, host, plan)?;
    let (used_downloads, skipped_downloads) = apply_downloads(host, plan)?;
    Ok(Applied {
        kept,
        skipped_bases: skipped,
        skipped_caches,
        skipped_downloads,
        skipped_slots,
        used_downloads,
    })
}

pub(super) fn stale_downloads(
    host: &dyn Host,
    stores: &[PathBuf],
    now: u64,
    age: u64,
) -> Result<Vec<PruneDownloads>, WorktreeError> {
    stop_check(host)?;
    let found = scan_downloads(stores, &|| host.interrupted());
    stop_check(host)?;
    let mut groups: Vec<PruneDownloads> = Vec::new();
    for entry in found
        .into_iter()
        .filter(|entry| now.saturating_sub(entry.used) >= age)
    {
        match groups.iter_mut().find(|group| group.cache == entry.cache) {
            Some(group) => {
                group.bytes = group.bytes.saturating_add(entry.bytes);
                group.entries.push(entry);
            }
            None => groups.push(PruneDownloads {
                age_days: age.div_euclid(DAY_SECS),
                bytes: entry.bytes,
                cache: entry.cache.clone(),
                entries: vec![entry],
            }),
        }
    }
    Ok(groups)
}

pub(super) fn drop_download(host: &dyn Host, entry: &Download) -> Dropped {
    if download_used(&entry.dir) != Some(entry.used) {
        Dropped::Used
    } else if host.remove_tree(&entry.dir) {
        Dropped::Removed
    } else {
        Dropped::Failed
    }
}
