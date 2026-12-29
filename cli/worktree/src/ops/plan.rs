use crate::WorktreeError;
use crate::bazelisk::{self, Binary, Pin};
use crate::cache;
use crate::configs::{stale_configs, still_stale};
use crate::git::{Checkout, Refs};
use crate::host::{
    Host, INSTALL_BASE_MIN_AGE, OutputBase, Server, Snapshot, UnseenServers, download_stores,
    install_name, is_gone, same_path, scan_install_bases, scan_output_bases,
};
use crate::keep::keep;
use crate::pool::{Pool, Record};
use dx_atomic_fs::lease::try_lock_file;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_os_sys::fs::lock_output_base;
use std::borrow::Cow;
use std::fs;
use std::fs::{DirEntry, File};
use std::io;
use std::path::{Path, PathBuf};

use super::apply::{prune_apply, stale_downloads};
use super::hold::holder_running;
use super::list::{keep_reason, measure, prunable_slots, unreadable_warnings};
use super::reclaim::disk_low;
use super::release::{bases_of, external_plan_reason, server_in};
use super::slot::given_up;
use super::sweep::{last_build, last_builds};
use super::{
    Applied, BaseOwner, DAY_SECS, HIDDEN, PruneBase, PruneCache, PruneExternal, PruneKept,
    PruneKeptBase, PrunePlan, PruneRelease, PruneSlot, Pruned, RELEASE_IDLE_SECS,
    RELEASE_LIVE_IDLE_SECS, SOURCE_CHECKOUT_FILE, SOURCE_DIR, SOURCE_LOCK_FILE, STALE_AFTER_SECS,
    Trigger, UNREADABLE,
};

#[inline]
pub fn prune(
    pool: &Pool,
    host: &dyn Host,
    apply: bool,
    bases: bool,
    download_days: Option<u32>,
) -> Result<Pruned, WorktreeError> {
    let download_age = download_days.map_or(STALE_AFTER_SECS, |days| {
        u64::from(days).saturating_mul(DAY_SECS)
    });
    let trigger = if bases {
        Trigger::OnDemand
    } else {
        Trigger::LowDisk
    };
    if !apply {
        return Ok(Pruned {
            plan: plan_with_age(pool, host, trigger, download_age, pool.checkouts())?,
            warnings: unreadable_warnings(&pool.read_records()?),
            ..Pruned::default()
        });
    }
    let lock = pool.lock()?;
    let checkouts = pool.forget_missing(host, &lock);
    let mut plan = plan_with_age(pool, host, trigger, download_age, checkouts)?;
    let Applied {
        kept,
        skipped_slots,
        skipped_bases,
        skipped_caches,
        skipped_downloads,
        used_downloads,
    } = prune_apply(pool, host, &plan, &lock)?;
    plan.caches
        .retain(|cache| !skipped_caches.iter().any(|item| item.path == cache.path));
    plan.externals
        .retain(|external| !kept.iter().any(|item| item.path == external.path));
    plan.slots
        .retain(|slot| !skipped_slots.iter().any(|item| item.slot == slot.slot));
    plan.releases
        .retain(|slot| !skipped_slots.iter().any(|item| item.slot == slot.slot));
    plan.bases
        .retain(|base| !skipped_bases.iter().any(|item| item.dir == base.dir));
    if !used_downloads.is_empty() {
        for downloads in &mut plan.downloads {
            downloads
                .entries
                .retain(|entry| !used_downloads.contains(&entry.dir));
            downloads.bytes = downloads.entries.iter().map(|entry| entry.bytes).sum();
        }
        plan.downloads
            .retain(|downloads| !downloads.entries.is_empty());
    }
    let released = plan
        .releases
        .iter_mut()
        .map(|slot| (&slot.path, &mut slot.bytes));
    let freed = plan
        .slots
        .iter_mut()
        .map(|slot| (&slot.path, &mut slot.bytes));
    for (path, bytes) in released.chain(freed) {
        for base in skipped_bases
            .iter()
            .filter(|base| same_path(&base.workspace, path))
        {
            *bytes = bytes.saturating_sub(measure(host, &base.dir)?);
        }
    }
    Ok(Pruned {
        kept,
        plan,
        skipped_bases,
        skipped_caches,
        skipped_downloads,
        skipped_slots,
        warnings: unreadable_warnings(&pool.read_records()?),
    })
}

pub(super) fn free_slot_bases<'life_a>(
    pool: &Pool,
    host: &dyn Host,
    bases: &'life_a [OutputBase],
    scratch: &'life_a [(u32, OutputBase)],
    trigger: Trigger,
    skip: impl Fn(&Record) -> bool,
) -> Vec<(u32, Vec<&'life_a OutputBase>)> {
    let mut free: Vec<Record> = pool
        .records()
        .into_iter()
        .filter(|record| !record.held && !skip(record))
        .collect();
    free.sort_by_key(|record| (record.last_used, record.slot));
    free.into_iter()
        .filter_map(|record| {
            let owned: Vec<&OutputBase> = bases_of(bases, &pool.slot_path(record.slot))
                .into_iter()
                .chain(
                    scratch
                        .iter()
                        .filter(|(slot, _)| *slot == record.slot)
                        .map(|(_, base)| base),
                )
                .filter(|base| trigger == Trigger::OnDemand || disk_low(host, &base.dir))
                .collect();
            (!owned.is_empty()).then_some((record.slot, owned))
        })
        .collect()
}

pub(super) fn plan_slots(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    now: u64,
) -> Result<Vec<PruneSlot>, WorktreeError> {
    let mut slots = Vec::new();
    let records = pool.read_records()?;
    let prunable = prunable_slots(pool, host, &records, true);
    for record in records.readable {
        let idle = now.saturating_sub(record.last_used);
        if record.held || !(record.health.broken || prunable.contains(&record.slot)) {
            continue;
        }
        slots.push(prune_slot(pool, host, bases, &record, idle)?);
    }
    Ok(slots)
}

pub(super) fn prune_slot(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    record: &Record,
    idle: u64,
) -> Result<PruneSlot, WorktreeError> {
    let path = pool.slot_path(record.slot);
    let mut bytes = measure(host, &path)?;
    for base in bases_of(bases, &path) {
        bytes = bytes.saturating_add(measure(host, &base.dir)?);
    }
    Ok(PruneSlot {
        bytes,
        idle_days: idle.div_euclid(86_400),
        path,
        reason: given_up(pool, host, record)
            .then(|| keep_reason(pool, host, record))
            .flatten(),
        slot: record.slot,
    })
}

pub(super) fn last_activity(
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    record: &Record,
    path: &Path,
) -> u64 {
    servers
        .iter()
        .filter(|server| {
            server
                .workspace
                .as_deref()
                .is_some_and(|workspace| same_path(workspace, path))
        })
        .filter_map(|server| host.server_last_used(server))
        .chain(
            bases
                .iter()
                .filter(|base| same_path(&base.workspace, path))
                .filter_map(|base| host.base_last_used(&base.dir)),
        )
        .chain([
            record.last_used,
            record.leased_at,
            record.stopped_at.unwrap_or(0),
        ])
        .max()
        .unwrap_or(0)
}

pub(super) fn release_idle_secs(host: &dyn Host, record: &Record) -> u64 {
    if holder_running(host, record) {
        RELEASE_LIVE_IDLE_SECS
    } else {
        RELEASE_IDLE_SECS
    }
}

pub(super) fn idle_releasable(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    record: &Record,
    procs: &Snapshot<'_>,
) -> bool {
    let path = pool.slot_path(record.slot);
    let idle = host
        .now()
        .saturating_sub(last_activity(host, servers, bases, record, &path));
    record.held
        && idle >= release_idle_secs(host, record)
        && procs.inside(&path) == Some(false)
        && keep(host, &pool.main, &path).is_none()
}

pub(super) fn plan_releases(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
) -> Result<Vec<PruneRelease>, WorktreeError> {
    let mut releases = Vec::new();
    let procs = Snapshot::new(host);
    for record in pool.records() {
        if !record.held
            || pool.busy(record.slot)
            || !idle_releasable(pool, host, servers, bases, &record, &procs)
        {
            continue;
        }
        let path = pool.slot_path(record.slot);
        let mut bytes = 0;
        for base in bases_of(bases, &path) {
            bytes = measure(host, &base.dir)?.saturating_add(bytes);
        }
        releases.push(PruneRelease {
            bytes,
            idle_hours: release_idle_secs(host, &record).div_euclid(3600),
            path,
            slot: record.slot,
            record,
        });
    }
    Ok(releases)
}

pub(super) fn plan_externals(
    pool: &Pool,
    host: &dyn Host,
    checkouts: &[Checkout],
    bases: &[OutputBase],
    default: Option<&str>,
) -> Result<(Vec<PruneExternal>, Vec<PruneKept>), WorktreeError> {
    let mut externals = Vec::new();
    let mut kept = Vec::new();
    for checkout in checkouts {
        if same_path(&checkout.path, &pool.main) || pool.slot_of(&checkout.path).is_some() {
            continue;
        }
        if let Some(reason) = external_plan_reason(pool, host, checkout, default) {
            kept.push(PruneKept {
                branch: checkout.branch.clone(),
                path: checkout.path.clone(),
                reason: Cow::Borrowed(reason),
            });
            continue;
        }
        let mut bytes = measure(host, &checkout.path)?;
        for base in bases_of(bases, &checkout.path) {
            bytes = bytes.saturating_add(measure(host, &base.dir)?);
        }
        externals.push(PruneExternal {
            branch: checkout.branch.clone(),
            bytes,
            path: checkout.path.clone(),
        });
    }
    Ok((externals, kept))
}

pub(super) fn plan_orphans(
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut orphans = Vec::new();
    let mut kept = Vec::new();
    for base in bases {
        if !is_gone(&base.workspace) {
            continue;
        }
        let served = base_in_use(servers, base);
        if !served && !unused_for(host, base, DAY_SECS) {
            continue;
        }
        let reason = served
            .then_some("server")
            .or_else(|| orphan_kept_because(host, base));
        if let Some(reason) = reason {
            kept.push(PruneKeptBase {
                dir: base.dir.clone(),
                owner: BaseOwner::Orphan,
                reason: Cow::Borrowed(reason),
                workspace: base.workspace.clone(),
            });
        } else {
            orphans.push(PruneBase {
                bytes: measure(host, &base.dir)?,
                dir: base.dir.clone(),
                owner: BaseOwner::Orphan,
                workspace: base.workspace.clone(),
            });
        }
    }
    Ok((orphans, kept))
}

pub(super) fn plan_installs(
    host: &dyn Host,
    servers: &[Server],
    roots: &[PathBuf],
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut installs = Vec::new();
    let mut kept = Vec::new();
    for (dir, used) in idle_install_bases(host, servers, roots) {
        match used {
            Some(true) => {}
            Some(false) => installs.push(PruneBase {
                bytes: measure(host, &dir)?,
                workspace: dir.clone(),
                dir,
                owner: BaseOwner::Install,
            }),
            None => kept.push(PruneKeptBase {
                workspace: dir.clone(),
                dir,
                owner: BaseOwner::Install,
                reason: Cow::Borrowed(HIDDEN),
            }),
        }
    }
    Ok((installs, kept))
}

pub(super) fn plan_bazel(
    pool: &Pool,
    host: &dyn Host,
    checkouts: Result<Vec<Checkout>, WorktreeError>,
) -> Result<(Vec<PruneBase>, Option<PruneKeptBase>), WorktreeError> {
    let binaries = match unpinned_bazel(pool, host, Some(checkouts)) {
        Ok(binaries) => binaries,
        Err(unread) => {
            let kept = PruneKeptBase {
                dir: unread.path().to_path_buf(),
                owner: BaseOwner::Bazel,
                reason: Cow::Borrowed(UNREADABLE),
                workspace: unread.path().to_path_buf(),
            };
            return Ok((Vec::new(), Some(kept)));
        }
    };
    let mut rows = Vec::new();
    for binary in binaries {
        rows.push(PruneBase {
            bytes: measure(host, &binary.dir)?,
            workspace: binary
                .metadata
                .first()
                .map(|entry| entry.0.clone())
                .unwrap_or_default(),
            dir: binary.dir,
            owner: BaseOwner::Bazel,
        });
    }
    Ok((rows, None))
}

pub(super) fn unpinned_bazel(
    pool: &Pool,
    host: &dyn Host,
    checkouts: Option<Result<Vec<Checkout>, WorktreeError>>,
) -> Result<Vec<Binary>, PathIoError> {
    let Some(tool) = host.bazelisk() else {
        return Ok(Vec::new());
    };
    let pins = bazel_pins(pool, tool.pinned.as_deref(), checkouts);
    if !pins.complete() {
        return Ok(Vec::new());
    }
    bazelisk::unpinned(&tool.home, &pins.known, host.now())
}

#[derive(Debug, Default)]
pub(super) struct Pins {
    pub known: Vec<Pin>,
    pub unresolved: Vec<String>,
}

impl Pins {
    fn add(&mut self, pin: Option<Pin>, named_by: impl FnOnce() -> String) {
        match pin {
            Some(pin) => self.known.push(pin),
            None => self.unresolved.push(named_by()),
        }
    }

    pub(super) const fn complete(&self) -> bool {
        self.unresolved.is_empty() && !self.known.is_empty()
    }
}

pub(super) fn bazel_pins(
    pool: &Pool,
    pinned: Option<&str>,
    mut own: Option<Result<Vec<Checkout>, WorktreeError>>,
) -> Pins {
    let mut pins = Pins::default();
    if let Some(value) = pinned {
        pins.add(bazelisk::pin(value), || "USE_BAZEL_VERSION".to_owned());
    }
    for found in pool.pools() {
        let listed = found.and_then(|each| {
            own.take_if(|_| each.base == pool.base)
                .unwrap_or_else(|| each.checkouts())
                .map_err(|_error| each.main)
        });
        let checkouts = match listed {
            Ok(checkouts) => checkouts,
            Err(unread) => {
                pins.add(None, || unread.display().to_string());
                continue;
            }
        };
        for checkout in checkouts {
            if !checkout.bare && !is_gone(&checkout.path) {
                pins.add(bazelisk::checkout_pin(&checkout.path), || {
                    checkout.path.display().to_string()
                });
            }
        }
    }
    pins
}

pub(super) fn drop_binary(host: &dyn Host, binary: &Binary) -> io::Result<bool> {
    if !binary.unchanged() {
        return Ok(false);
    }
    host.remove_tree(&binary.dir)?;
    for (file, _) in &binary.metadata {
        dx_atomic_fs::discard_file(file);
    }
    Ok(true)
}

pub(super) fn plan_sources(
    pool: &Pool,
    host: &dyn Host,
    servers: &[Server],
    bases: &[OutputBase],
    trigger: Trigger,
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut rows = Vec::new();
    let mut kept = Vec::new();
    for (dir, read) in source_builds(pool) {
        let Some(checkout) = read else {
            kept.push(PruneKeptBase {
                workspace: dir.join(SOURCE_CHECKOUT_FILE),
                dir,
                owner: BaseOwner::Source,
                reason: Cow::Borrowed("unreadable"),
            });
            continue;
        };
        let live = checkout_live(&checkout);
        if live && trigger == Trigger::LowDisk {
            continue;
        }
        let src = dir.join("src");
        let owned: Vec<&OutputBase> = bases
            .iter()
            .filter(|base| same_path(&base.workspace, &src))
            .collect();
        if !live
            && owned
                .iter()
                .any(|base| unused_secs(host, base).is_some_and(|secs| secs < DAY_SECS))
        {
            continue;
        }
        let keep = |base: &OutputBase, reason: &'static str| PruneKeptBase {
            dir: base.dir.clone(),
            owner: BaseOwner::Source,
            reason: Cow::Borrowed(reason),
            workspace: checkout.clone(),
        };
        let used = if owned.iter().any(|base| base_in_use(servers, base)) {
            Some("server")
        } else {
            owned
                .iter()
                .any(|base| server_hidden(host, base))
                .then_some(HIDDEN)
        };
        if let Some(reason) = used {
            kept.extend(owned.iter().map(|base| keep(base, reason)));
            continue;
        }
        for base in owned {
            if let Some(reason) = base.kept_because() {
                kept.push(keep(base, reason));
                continue;
            }
            rows.push(PruneBase {
                bytes: measure(host, &base.dir)?,
                dir: base.dir.clone(),
                owner: BaseOwner::Source,
                workspace: checkout.clone(),
            });
        }
        if !live {
            rows.push(PruneBase {
                bytes: measure(host, &dir)?,
                dir,
                owner: BaseOwner::Source,
                workspace: checkout,
            });
        }
    }
    Ok((rows, kept))
}

fn source_root(pool: &Pool) -> Option<PathBuf> {
    Some(pool.base.parent()?.parent()?.join(SOURCE_DIR))
}

pub(super) fn is_source_build(pool: &Pool, dir: &Path) -> bool {
    dir.parent() == source_root(pool).as_deref()
}

pub(super) fn source_builds(pool: &Pool) -> Vec<(PathBuf, Option<PathBuf>)> {
    let Some(root) = source_root(pool) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut builds: Vec<(PathBuf, Option<PathBuf>)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|dir| {
            dir.is_dir()
                && !source_build_running(dir)
                && source_entries(dir).map_or(true, |found| !found.is_empty())
        })
        .map(|dir| {
            let checkout = source_checkout(&dir);
            (dir, checkout)
        })
        .collect();
    builds.sort();
    builds
}

fn source_checkout(dir: &Path) -> Option<PathBuf> {
    path_io::read_to_string_if_exists(&dir.join(SOURCE_CHECKOUT_FILE))
        .ok()
        .map(|path| path.map(PathBuf::from).unwrap_or_default())
}

fn checkout_live(checkout: &Path) -> bool {
    checkout.is_absolute() && !is_gone(&checkout.join(".git"))
}

fn source_entries(dir: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.retain(|entry| entry.file_name() != SOURCE_LOCK_FILE);
    Ok(entries)
}

pub(super) fn drop_source_build(host: &dyn Host, dir: &Path) -> io::Result<bool> {
    let Ok(Some(lock)) = try_lock_file(&dir.join(SOURCE_LOCK_FILE), true) else {
        return Ok(false);
    };
    let emptied = empty_source_build(host, dir);
    let _released = lock.unlock();
    emptied
}

fn empty_source_build(host: &dyn Host, dir: &Path) -> io::Result<bool> {
    if source_checkout(dir).is_none_or(|checkout| checkout_live(&checkout)) {
        return Ok(false);
    }
    let mut emptied = Ok(());
    for entry in source_entries(dir)? {
        let removed = if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            host.remove_tree(&entry.path())
        } else {
            fs::remove_file(entry.path())
        };
        emptied = emptied.and(removed);
    }
    emptied.map(|()| true)
}

pub(super) fn source_build_running(dir: &Path) -> bool {
    File::open(dir.join(SOURCE_LOCK_FILE)).is_ok_and(|lock| match lock.try_lock() {
        Ok(()) => lock.unlock().is_err(),
        Err(error) => matches!(error, fs::TryLockError::WouldBlock),
    })
}

pub(super) fn plan_listed(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    trigger: Trigger,
    slots: &[PruneSlot],
) -> Result<(Vec<PruneBase>, Vec<PruneKeptBase>), WorktreeError> {
    let mut listed_bases = Vec::new();
    let mut kept = Vec::new();
    if trigger == Trigger::OnDemand {
        for record in pool.records().into_iter().filter(|record| !record.held) {
            let path = pool.slot_path(record.slot);
            kept.extend(
                bases
                    .iter()
                    .filter(|base| same_path(&base.workspace, &path))
                    .filter_map(|base| {
                        Some(PruneKeptBase {
                            dir: base.dir.clone(),
                            owner: BaseOwner::Slot(record.slot),
                            reason: Cow::Borrowed(base.kept_because()?),
                            workspace: base.workspace.clone(),
                        })
                    }),
            );
        }
    }
    for (slot, owned) in free_slot_bases(pool, host, bases, &[], trigger, |record| {
        slots.iter().any(|planned| planned.slot == record.slot)
    }) {
        for base in owned {
            listed_bases.push(PruneBase {
                bytes: measure(host, &base.dir)?,
                dir: base.dir.clone(),
                owner: BaseOwner::Slot(slot),
                workspace: base.workspace.clone(),
            });
        }
    }
    Ok((listed_bases, kept))
}

pub(super) fn plan_caches(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
    slots: &[PruneSlot],
) -> Result<Vec<PruneCache>, WorktreeError> {
    let mut caches = Vec::new();
    let mut free: Vec<Record> = pool
        .records()
        .into_iter()
        .filter(|record| !record.held && !slots.iter().any(|slot| slot.slot == record.slot))
        .collect();
    free.sort_by_key(|record| (record.last_used, record.slot));
    for record in free {
        for path in cache::slot_caches(&pool.slot_path(record.slot)) {
            if trigger == Trigger::LowDisk && !disk_low(host, &path) {
                continue;
            }
            caches.push(PruneCache {
                bytes: measure(host, &path)?,
                path,
                slot: record.slot,
            });
        }
    }
    Ok(caches)
}

#[cfg(test)]
pub(crate) fn prune_plan(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
) -> Result<PrunePlan, WorktreeError> {
    plan_with_age(pool, host, trigger, STALE_AFTER_SECS, pool.checkouts())
}

pub(super) fn plan_with_age(
    pool: &Pool,
    host: &dyn Host,
    trigger: Trigger,
    download_age: u64,
    checkouts: Result<Vec<Checkout>, WorktreeError>,
) -> Result<PrunePlan, WorktreeError> {
    let now = host.now();
    let servers = host.servers();
    let roots = host.output_roots(&servers);
    let bases = scan_output_bases(&roots);
    let slots = plan_slots(pool, host, &bases, now)?;
    let releases = plan_releases(pool, host, &servers, &bases)?;
    let default = Refs::read(&pool.main, &[])
        .and_then(|refs| refs.default_base())
        .ok()
        .map(|base| base.commit);
    let (externals, kept_externals) = plan_externals(
        pool,
        host,
        checkouts.as_deref().unwrap_or_default(),
        &bases,
        default.as_deref(),
    )?;
    let (mut base_rows, mut kept_bases) = plan_orphans(host, &servers, &bases)?;
    let (installs, kept_installs) = plan_installs(host, &servers, &roots)?;
    base_rows.extend(installs);
    kept_bases.extend(kept_installs);
    let (sources, kept_sources) = plan_sources(pool, host, &servers, &bases, trigger)?;
    base_rows.extend(sources);
    kept_bases.extend(kept_sources);
    let downloads = stale_downloads(
        host,
        &download_stores(host, &roots, &bases),
        now,
        download_age,
    )?;
    let (listed, kept_listed) = plan_listed(pool, host, &bases, trigger, &slots)?;
    base_rows.extend(listed);
    kept_bases.extend(kept_listed);
    let configs = plan_configs(pool, host, &bases, &base_rows, &slots, &releases)?;
    base_rows.extend(configs);
    let (binaries, kept_binaries) = plan_bazel(pool, host, checkouts)?;
    base_rows.extend(binaries);
    kept_bases.extend(kept_binaries);
    let caches = plan_caches(pool, host, trigger, &slots)?;
    Ok(PrunePlan {
        bases: base_rows,
        caches,
        downloads,
        externals,
        kept_bases,
        kept_externals,
        releases,
        slots,
    })
}

pub(super) fn plan_configs(
    pool: &Pool,
    host: &dyn Host,
    bases: &[OutputBase],
    listed: &[PruneBase],
    slots: &[PruneSlot],
    releases: &[PruneRelease],
) -> Result<Vec<PruneBase>, WorktreeError> {
    let Some(servers) = host.servers_checked() else {
        return Ok(Vec::new());
    };
    let now = host.now();
    let mut rows = Vec::new();
    for record in pool.records() {
        let gone = slots.iter().any(|slot| slot.slot == record.slot)
            || releases.iter().any(|slot| slot.slot == record.slot);
        let path = pool.slot_path(record.slot);
        if gone || server_in(&servers, &path) {
            continue;
        }
        for base in bases_of(bases, &path) {
            if base_in_use(&servers, base) || listed.iter().any(|row| row.dir == base.dir) {
                continue;
            }
            for dir in stale_configs(base, now) {
                rows.push(PruneBase {
                    bytes: measure(host, &dir)?,
                    dir,
                    owner: BaseOwner::Config(record.slot),
                    workspace: base.workspace.clone(),
                });
            }
        }
    }
    Ok(rows)
}

pub(super) fn drop_config(
    pool: &Pool,
    host: &dyn Host,
    slot: u32,
    base: &OutputBase,
    dir: &Path,
) -> io::Result<Option<&'static str>> {
    pool.while_quiet(slot, || {
        let path = pool.slot_path(slot);
        let lock = lock_output_base(&base.dir);
        if !matches!(lock, Ok(Some(_)))
            || host
                .servers_checked()
                .is_none_or(|servers| server_in(&servers, &path) || base_in_use(&servers, base))
            || occupied(host, base)
        {
            Ok(Some("server"))
        } else if !still_stale(base, dir, host.now()) {
            Ok(Some("recent"))
        } else {
            host.remove_tree(dir).map(|()| None)
        }
    })
    .unwrap_or(Ok(Some("busy")))
}

// Why: a container's server names its own path; an install base is named after its content, so the name still tells.
fn install_base_in_use(servers: &[Server], dir: &Path) -> bool {
    servers.iter().any(|server| {
        server
            .install_base
            .as_deref()
            .is_none_or(|used| install_name(used) == install_name(dir) || same_path(used, dir))
    })
}

pub(super) fn install_occupied(
    host: &dyn Host,
    servers: &[Server],
    processes: &Snapshot<'_>,
    dir: &Path,
) -> Option<bool> {
    if install_base_in_use(servers, dir) {
        return Some(true);
    }
    if host.unseen_servers() != UnseenServers::None {
        return None;
    }
    processes.inside(dir)
}

fn idle_install_bases(
    host: &dyn Host,
    servers: &[Server],
    roots: &[PathBuf],
) -> Vec<(PathBuf, Option<bool>)> {
    let builds = last_builds(host, &scan_output_bases(roots));
    let processes = Snapshot::new(host);
    scan_install_bases(&host.install_roots(servers))
        .into_iter()
        .filter(|dir| {
            last_build(dir, &builds).is_none_or(|used| {
                host.now().saturating_sub(used) >= INSTALL_BASE_MIN_AGE.as_secs()
            })
        })
        .map(|dir| {
            let used = install_occupied(host, servers, &processes, &dir);
            (dir, used)
        })
        .collect()
}

pub(super) fn unused_install_bases(
    host: &dyn Host,
    servers: &[Server],
    roots: &[PathBuf],
) -> Vec<PathBuf> {
    idle_install_bases(host, servers, roots)
        .into_iter()
        .filter(|(_, used)| *used == Some(false))
        .map(|(dir, _)| dir)
        .collect()
}

fn unused_secs(host: &dyn Host, base: &OutputBase) -> Option<u64> {
    let used = host.base_last_used(&base.dir)?;
    Some(host.now().saturating_sub(used))
}

fn unused_for(host: &dyn Host, base: &OutputBase, min_unused: u64) -> bool {
    unused_secs(host, base).is_some_and(|secs| secs >= min_unused)
}

pub(super) fn orphaned(host: &dyn Host, base: &OutputBase, min_unused: u64) -> bool {
    is_gone(&base.workspace)
        && unused_for(host, base, min_unused)
        && orphan_kept_because(host, base).is_none()
}

// Why: a workspace that is gone here can be a path inside a container.
pub(super) fn orphan_kept_because(host: &dyn Host, base: &OutputBase) -> Option<&'static str> {
    base.kept_because().or_else(|| {
        let contained =
            host.unseen_servers() != UnseenServers::None && named_server(base).is_some();
        (contained || server_hidden(host, base)).then_some(HIDDEN)
    })
}

pub(super) fn occupied(host: &dyn Host, base: &OutputBase) -> bool {
    server_hidden(host, base) || Snapshot::new(host).inside(&base.dir) == Some(true)
}

fn server_hidden(host: &dyn Host, base: &OutputBase) -> bool {
    let hidden = |text: &str| {
        text.trim()
            .parse()
            .ok()
            .is_none_or(|pid| host.process_hidden(pid))
    };
    let on_linux = || !is_gone(&base.dir.join("server").join("server.starttime"));
    named_server(base).is_some_and(|text| match host.unseen_servers() {
        UnseenServers::Any => true,
        UnseenServers::InLinuxContainers => on_linux() || hidden(&text),
        UnseenServers::None => hidden(&text),
    })
}

// Why: a Bazel server halts once this file no longer holds its process ID, so each running server has one.
fn named_server(base: &OutputBase) -> Option<String> {
    path_io::read_to_string_if_exists(&base.dir.join("server").join("server.pid.txt"))
        .unwrap_or_else(|_unread| Some(String::new()))
}

pub(super) fn base_in_use(servers: &[Server], base: &OutputBase) -> bool {
    servers.iter().any(|server| {
        server.output_base.as_deref().is_some_and(|dir| {
            same_path(dir, &base.dir) || (dir.file_name() == base.dir.file_name() && !dir.exists())
        })
    })
}
