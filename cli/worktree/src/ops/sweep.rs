use crate::bazelisk;
use crate::host::{
    Host, OutputBase, Snapshot, download_stores, is_aside, scan_downloads, scan_output_bases,
};
use crate::pool::Pool;
use core::hash::Hash;
use dx_error::notice::NoticeCode;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::apply::drop_download;
use super::plan::{
    bazel_pins, drop_binary, free_slot_bases, orphaned, unpinned_bazel, unused_install_bases,
};
use super::reclaim::{drop_base, drop_install_base, drop_unused_bases, slot_numbers};
use super::{DAY_SECS, STALE_AFTER_SECS, Trigger, Warning};

const UNUSED_AFTER_SECS: u64 = 7 * DAY_SECS;
const REPLACED_AFTER_SECS: u64 = DAY_SECS;
const SWEEP_EVERY_SECS: u64 = DAY_SECS;
const SWEEP_STAMP: &str = "bazel-sweep";

type RootLabel = (PathBuf, String);

pub(crate) fn sweep(pool: &Pool, host: &dyn Host) -> Option<Warning> {
    let now = host.now();
    if !due(&pool.base.parent()?.join(SWEEP_STAMP), now) {
        return None;
    }
    let servers = host.servers_checked()?;
    let pins = bazel_pins(
        pool,
        host.bazelisk().and_then(|tool| tool.pinned).as_deref(),
    );
    let roots = host.output_roots(&servers);
    let bases = scan_output_bases(&roots);
    let builds = last_builds(host, &bases);
    let installed = install_uses(&roots, &builds);
    let newest_in_root = newest(installed.iter().cloned());
    let labels = newest(
        installed
            .into_iter()
            .map(|((_, label), used)| (label, used)),
    );
    let unused = |used: u64| now.saturating_sub(used) >= UNUSED_AFTER_SECS;
    let known: Vec<String> = labels.keys().cloned().collect();
    let pinned = bazelisk::pinned_labels(&pins.known, &known);
    let mut installs = 0usize;
    let mut replaced = 0usize;
    let mut finished = 0usize;
    for dir in unused_install_bases(host, &servers, &roots) {
        if is_aside(&dir) {
            if host.interrupted().is_none() && drop_install_base(host, &dir) {
                finished = finished.saturating_add(1);
            }
            continue;
        }
        let Some(used) = install_used(&dir, &builds) else {
            continue;
        };
        let key = root_label(&dir);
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
        if host.interrupted().is_none() && drop_install_base(host, &dir) {
            *counter = counter.saturating_add(1);
        }
    }
    let mut versions = 0usize;
    for binary in unpinned_bazel(pool, host) {
        if host.interrupted().is_none()
            && unused(bazelisk::last_used(&binary, &labels))
            && drop_binary(host, &binary)
        {
            versions = versions.saturating_add(1);
        }
    }
    let mut downloads = 0usize;
    let stores = download_stores(host, &roots, &bases);
    for entry in scan_downloads(&stores, &|| host.interrupted()) {
        if host.interrupted().is_none()
            && now.saturating_sub(entry.used) >= STALE_AFTER_SECS
            && drop_download(host, &entry)
        {
            downloads = downloads.saturating_add(1);
        }
    }
    let snapshot = Snapshot::new(host);
    let mut orphans = 0usize;
    for base in &bases {
        if host.interrupted().is_none()
            && orphaned(host, base, UNUSED_AFTER_SECS)
            && snapshot.inside(&base.dir) == Some(false)
            && drop_base(host, base, None)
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
            "kept the unused Bazel versions, because dx cannot resolve the one named by {}",
            pins.unresolved.join(", ")
        ));
    }
    (!parts.is_empty()).then(|| Warning {
        code: NoticeCode::BazelUnused,
        message: parts.join("; "),
    })
}

fn due(stamp: &Path, now: u64) -> bool {
    let recent = fs::read_to_string(stamp)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .is_some_and(|last| last <= now && now.saturating_sub(last) < SWEEP_EVERY_SECS);
    !recent && fs::write(stamp, now.to_string()).is_ok()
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

fn install_uses(roots: &[PathBuf], builds: &HashMap<PathBuf, u64>) -> Vec<(RootLabel, u64)> {
    roots
        .iter()
        .filter_map(|root| fs::read_dir(root.join("install")).ok())
        .flatten()
        .filter_map(|entry| {
            let dir = entry.ok()?.path();
            Some((root_label(&dir)?, install_used(&dir, builds)?))
        })
        .collect()
}

fn root_label(install: &Path) -> Option<RootLabel> {
    if is_aside(install) {
        return None;
    }
    let text = fs::read_to_string(install.join("build-label.txt")).ok()?;
    let label = text.trim();
    (!label.is_empty()).then_some((install.parent()?.to_path_buf(), label.to_owned()))
}

fn modified(path: &Path) -> Option<u64> {
    let time = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs())
}
