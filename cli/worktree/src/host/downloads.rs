use super::disk_usage::walk_bytes;
use super::{Download, Host, OutputBase};
use std::fs;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time;

pub(super) fn download_store(root: &Path) -> PathBuf {
    root.join("cache")
        .join("repos")
        .join("v1")
        .join("content_addressable")
}

pub(crate) fn download_stores(
    host: &dyn Host,
    roots: &[PathBuf],
    bases: &[OutputBase],
) -> Vec<PathBuf> {
    let mut stores: Vec<PathBuf> = roots.iter().map(|root| download_store(root)).collect();
    let mut workspaces: Vec<&Path> = Vec::new();
    for base in bases {
        let workspace = base.workspace.as_path();
        if workspaces.contains(&workspace) || !workspace.is_dir() {
            continue;
        }
        workspaces.push(workspace);
        for cache in host.repository_caches(workspace) {
            let store = cache.join("content_addressable");
            if !stores.contains(&store) {
                stores.push(store);
            }
        }
    }
    stores
}

pub(crate) fn download_used(dir: &Path) -> Option<u64> {
    let entries = fs::read_dir(dir).ok()?;
    let mut newest = None;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        newest = newest.max(Some(seconds(&meta)));
    }
    newest
}

pub(super) fn seconds(meta: &Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(time::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_secs())
}

pub(crate) fn scan_downloads(stores: &[PathBuf], stop: &dyn Fn() -> Option<i32>) -> Vec<Download> {
    let mut downloads: Vec<Download> = Vec::new();
    let mut seen: Vec<&PathBuf> = Vec::new();
    for cache in stores {
        if seen.contains(&cache) {
            continue;
        }
        seen.push(cache);
        let Ok(algos) = fs::read_dir(cache) else {
            continue;
        };
        for algo in algos.flatten() {
            if !algo.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Ok(keys) = fs::read_dir(algo.path()) else {
                continue;
            };
            for key in keys.flatten() {
                if stop().is_some() {
                    return downloads;
                }
                if !key.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let dir = key.path();
                let Some(used) = download_used(&dir) else {
                    continue;
                };
                downloads.push(Download {
                    bytes: walk_bytes(&dir, stop),
                    dir,
                    cache: cache.clone(),
                    used,
                });
            }
        }
    }
    downloads.sort_by(|left, right| left.dir.cmp(&right.dir));
    downloads.dedup_by(|left, right| left.dir == right.dir);
    downloads
}
