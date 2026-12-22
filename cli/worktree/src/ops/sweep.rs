use crate::bazelisk;
use crate::host::{Host, Snapshot, download_stores, scan_downloads, scan_output_bases};
use crate::pool::Pool;
use dx_os_sys::fs::remove_install_base;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::apply::drop_download;
use super::plan::{
    bazel_pins, drop_binary, free_slot_bases, orphaned, unpinned_bazel, unused_install_bases,
};
use super::reclaim::{drop_base, drop_unused_bases, slot_numbers};
use super::{DAY_SECS, STALE_AFTER_SECS, Trigger, Warning};

const UNUSED_AFTER_SECS: u64 = 7 * DAY_SECS;
const SWEEP_EVERY_SECS: u64 = DAY_SECS;
const SWEEP_STAMP: &str = "bazel-sweep";

pub(crate) fn sweep(pool: &Pool, host: &dyn Host) -> Option<Warning> {
    let now = host.now();
    if !due(&pool.base.parent()?.join(SWEEP_STAMP), now) {
        return None;
    }
    let servers = host.servers_checked()?;
    let pins = bazel_pins(
        pool,
        host.bazelisk().and_then(|tool| tool.pinned).as_deref(),
    )?;
    let roots = host.output_roots(&servers);
    let labels = install_labels(&roots);
    let unused = |used: u64| now.saturating_sub(used) >= UNUSED_AFTER_SECS;
    let known: Vec<String> = labels.keys().cloned().collect();
    let pinned = bazelisk::pinned_labels(&pins, &known);
    let mut installs = 0usize;
    for dir in unused_install_bases(&servers, &roots) {
        if host.interrupted().is_some()
            || build_label(&dir).is_some_and(|label| pinned.contains(&label))
            || !modified(&dir).is_some_and(unused)
        {
            continue;
        }
        if remove_install_base(&dir, |dir| host.remove_tree(dir)) {
            installs = installs.saturating_add(1);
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
    let bases = scan_output_bases(&roots);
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
    (!parts.is_empty()).then(|| Warning {
        code: "bazel_unused",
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

fn install_labels(roots: &[PathBuf]) -> HashMap<String, u64> {
    let mut labels: HashMap<String, u64> = HashMap::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root.join("install")) else {
            continue;
        };
        for dir in entries.filter_map(Result::ok).map(|entry| entry.path()) {
            if let (Some(label), Some(used)) = (build_label(&dir), modified(&dir)) {
                let newest = labels.entry(label).or_insert(used);
                *newest = (*newest).max(used);
            }
        }
    }
    labels
}

fn build_label(install: &Path) -> Option<String> {
    let text = fs::read_to_string(install.join("build-label.txt")).ok()?;
    let label = text.trim();
    (!label.is_empty()).then(|| label.to_owned())
}

fn modified(path: &Path) -> Option<u64> {
    let time = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs())
}
