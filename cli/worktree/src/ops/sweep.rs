use crate::bazelisk::{self, modified};
use crate::host::{
    Host, OutputBase, Snapshot, download_stores, is_gone, is_install, scan_downloads,
    scan_output_bases,
};
use crate::pool::Pool;
use core::hash::Hash;
use dx_atomic_fs::lease::try_lock_file;
use dx_atomic_fs::path_io::{self, PathIoError, if_exists};
use dx_error::notice::NoticeCode;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Seek as _, Write as _};
use std::path::{Path, PathBuf};

use super::apply::{Dropped, drop_download};
use super::plan::{
    bazel_pins, drop_binary, free_slot_bases, orphan_kept_because, unpinned_bazel,
    unused_install_bases,
};
use super::reclaim::{drop_base, drop_install_base, drop_unused_bases, slot_numbers};
use super::{DAY_SECS, STALE_AFTER_SECS, Trigger, Warning};

const UNUSED_AFTER_SECS: u64 = 7 * DAY_SECS;
const REPLACED_AFTER_SECS: u64 = DAY_SECS;
const SWEEP_EVERY_SECS: u64 = DAY_SECS;
const SWEEP_STAMP: &str = "bazel-sweep";
const LABEL_FILE: &str = "build-label.txt";

type RootLabel = (PathBuf, String);

#[derive(Default)]
struct Installs {
    unknown: Vec<(PathBuf, Option<u64>)>,
    uses: Vec<(RootLabel, u64)>,
}

pub(crate) fn sweep(pool: &Pool, host: &dyn Host) -> Option<Warning> {
    let stamps = pool.base.parent().filter(|dir| dir.is_dir())?;
    let stamp = try_lock_file(&stamps.join(SWEEP_STAMP), true).ok()??;
    let warning = start(&stamp, host.now()).and_then(|now| sweep_at(pool, host, now));
    let _released = stamp.unlock();
    warning
}

fn sweep_at(pool: &Pool, host: &dyn Host, now: u64) -> Option<Warning> {
    let servers = host.servers_checked()?;
    let pins = bazel_pins(
        pool,
        host.bazelisk().and_then(|tool| tool.pinned).as_deref(),
        None,
    );
    let roots = host.output_roots(&servers);
    let bases = scan_output_bases(&roots);
    let builds = last_builds(host, &bases);
    let installed = installs_in(&roots, &builds);
    let newest_in_root = newest(installed.uses.iter().cloned());
    let labels = newest(
        installed
            .uses
            .into_iter()
            .map(|((_, label), used)| (label, used)),
    );
    let unused = |used: u64| now.saturating_sub(used) >= UNUSED_AFTER_SECS;
    let unknown: Vec<String> = installed
        .unknown
        .into_iter()
        .filter(|&(_, used)| !used.is_some_and(unused))
        .map(|(path, _)| path.display().to_string())
        .collect();
    let known: Vec<String> = labels.keys().cloned().collect();
    let pinned = bazelisk::pinned_labels(&pins.known, &known);
    let mut installs = 0usize;
    let mut replaced = 0usize;
    let mut unread = Vec::new();
    let mut finished = 0usize;
    for dir in unused_install_bases(host, &servers, &roots) {
        if !is_install(&dir) {
            if host.interrupted().is_none() && matches!(drop_install_base(host, &dir), Ok(true)) {
                finished = finished.saturating_add(1);
            }
            continue;
        }
        let Some(used) = install_used(&dir, &builds) else {
            continue;
        };
        let Ok(key) = root_label(&dir) else {
            if unused(used) {
                unread.push(dir.join(LABEL_FILE).display().to_string());
            }
            continue;
        };
        let newer = key
            .as_ref()
            .and_then(|key| newest_in_root.get(key))
            .is_some_and(|last| used < *last);
        let counter = if newer && now.saturating_sub(used) >= REPLACED_AFTER_SECS {
            &mut replaced
        } else if pins.complete()
            && unused(used)
            && !key.is_some_and(|(_, label)| pinned.contains(&label))
        {
            &mut installs
        } else {
            continue;
        };
        if host.interrupted().is_none() && matches!(drop_install_base(host, &dir), Ok(true)) {
            *counter = counter.saturating_add(1);
        }
    }
    let mut versions = 0usize;
    let mut maybe_used = 0usize;
    let binaries = unpinned_bazel(pool, host, None);
    for binary in binaries.iter().flatten() {
        if !unused(bazelisk::last_used(binary, &labels)) {
            continue;
        }
        if !unknown.is_empty() {
            maybe_used = maybe_used.saturating_add(1);
        } else if host.interrupted().is_none() && matches!(drop_binary(host, binary), Ok(true)) {
            versions = versions.saturating_add(1);
        }
    }
    let mut downloads = 0usize;
    let stores = download_stores(host, &roots, &bases);
    for entry in scan_downloads(&stores, &|| host.interrupted()) {
        if host.interrupted().is_none()
            && now.saturating_sub(entry.used) >= STALE_AFTER_SECS
            && matches!(drop_download(host, &entry), Ok(Dropped::Removed))
        {
            downloads = downloads.saturating_add(1);
        }
    }
    let snapshot = Snapshot::new(host);
    let mut orphans = 0usize;
    for base in &bases {
        if host.interrupted().is_none()
            && is_gone(&base.workspace)
            && orphan_kept_because(host, base).is_none()
            && host.base_last_used(&base.dir).is_some_and(unused)
            && snapshot.inside(&base.dir) == Some(false)
            && matches!(drop_base(host, base, None), Ok(true))
        {
            orphans = orphans.saturating_add(1);
        }
    }
    let free: Vec<u32> = free_slot_bases(pool, host, &bases, &[], Trigger::OnDemand, |_| false)
        .into_iter()
        .filter(|(slot, owned)| {
            host.interrupted().is_none()
                && drop_unused_bases(pool, host, *slot, owned, |record| !record.held)
        })
        .map(|(slot, _)| slot)
        .collect();
    let mut removed = Vec::new();
    if installs > 0 {
        removed.push(format!("{installs} Bazel install base(s)"));
    }
    if versions > 0 {
        removed.push(format!("{versions} Bazel version(s)"));
    }
    let mut parts = Vec::new();
    if !removed.is_empty() {
        parts.push(format!(
            "removed {} unused for {} days",
            removed.join(" and "),
            UNUSED_AFTER_SECS / DAY_SECS
        ));
    }
    if replaced > 0 {
        parts.push(format!(
            "removed {replaced} Bazel install base(s) replaced by a newer one of the same version"
        ));
    }
    if finished > 0 {
        parts.push(format!(
            "removed what was left of {finished} Bazel install base(s)"
        ));
    }
    if downloads > 0 {
        parts.push(format!(
            "removed {downloads} repository cache download(s) unused for {} days",
            STALE_AFTER_SECS / DAY_SECS
        ));
    }
    if orphans > 0 {
        parts.push(format!("removed {orphans} orphaned output base(s)"));
    }
    if !free.is_empty() {
        parts.push(format!(
            "removed the output bases of free slot(s) {}",
            slot_numbers(&free)
        ));
    }
    if !pins.unresolved.is_empty() {
        parts.push(format!(
            "kept the Bazel versions and install bases unused for {} days, because dx cannot tell which version these need: {}",
            UNUSED_AFTER_SECS / DAY_SECS,
            pins.unresolved.join(", ")
        ));
    }
    if !unread.is_empty() {
        parts.push(format!(
            "kept {} Bazel install base(s) whose version dx cannot read: {}",
            unread.len(),
            unread.join(", ")
        ));
    }
    if let Err(error) = &binaries {
        parts.push(format!("kept every Bazel version, because dx {error}"));
    }
    if maybe_used > 0 {
        parts.push(format!(
            "kept {maybe_used} Bazel version(s), because dx cannot tell which version these recently used install bases have: {}",
            unknown.join(", ")
        ));
    }
    (!parts.is_empty()).then(|| Warning {
        code: NoticeCode::BazelUnused,
        message: parts.join("; "),
    })
}

fn start(mut stamp: &File, now: u64) -> Option<u64> {
    let last = io::read_to_string(stamp)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|&last| last <= now);
    let due = last.map_or(now, |last| last.saturating_add(SWEEP_EVERY_SECS));
    if due > now {
        return None;
    }
    stamp
        .set_len(0)
        .and_then(|()| stamp.rewind())
        .and_then(|()| stamp.write_all(now.to_string().as_bytes()))
        .ok()?;
    Some(due)
}

fn newest<K: Eq + Hash>(uses: impl IntoIterator<Item = (K, u64)>) -> HashMap<K, u64> {
    let mut newest = HashMap::new();
    for (key, used) in uses {
        let last = newest.entry(key).or_insert(used);
        *last = used.max(*last);
    }
    newest
}

// Why: keyed by name, because the link of an output base that a container also uses can hold the container's path.
pub(super) fn last_builds(host: &dyn Host, bases: &[OutputBase]) -> HashMap<PathBuf, u64> {
    newest(bases.iter().filter_map(|base| {
        let install = fs::read_link(base.dir.join("install")).ok()?;
        Some((
            PathBuf::from(install.file_name()?),
            host.base_last_used(&base.dir)?,
        ))
    }))
}

pub(super) fn last_build(install: &Path, builds: &HashMap<PathBuf, u64>) -> Option<u64> {
    builds.get(Path::new(install.file_name()?)).copied()
}

fn install_used(install: &Path, builds: &HashMap<PathBuf, u64>) -> Option<u64> {
    let linked = modified(install)?;
    Some(last_build(install, builds).map_or(linked, |used| used.max(linked)))
}

fn installs_in(roots: &[PathBuf], builds: &HashMap<PathBuf, u64>) -> Installs {
    let mut found = Installs::default();
    for dir in roots.iter().map(|root| root.join("install")) {
        let Ok(entries) = if_exists(fs::read_dir(&dir)) else {
            found.unknown.push((dir, None));
            continue;
        };
        for entry in entries.into_iter().flatten() {
            let Ok(install) = entry.map(|entry| entry.path()) else {
                found.unknown.push((dir.clone(), None));
                continue;
            };
            if install.is_file() || !is_install(&install) {
                continue;
            }
            match (root_label(&install), install_used(&install, builds)) {
                (Ok(Some(key)), Some(used)) => found.uses.push((key, used)),
                (_, used) => found.unknown.push((install, used)),
            }
        }
    }
    found
}

fn root_label(install: &Path) -> Result<Option<RootLabel>, PathIoError> {
    let text = path_io::read_to_string_if_exists(&install.join(LABEL_FILE))?.unwrap_or_default();
    let label = text.trim();
    Ok(install
        .parent()
        .filter(|_| !label.is_empty())
        .map(|root| (root.to_path_buf(), label.to_owned())))
}
