use super::host::OutputBase;
use std::ffi::OsString;
use std::fs;
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

pub(crate) const STALE_CONFIG_SECS: u64 = 3 * 24 * 60 * 60;

const CONFIG_DEPTH: usize = 4;

/// Config dirs of `base` that no link in its workspace names and nothing inside changed in for `STALE_CONFIG_SECS`.
pub(crate) fn stale_configs(base: &OutputBase, now: u64) -> Vec<PathBuf> {
    candidates(base)
        .into_iter()
        .filter(|dir| untouched(dir, now))
        .collect()
}

/// Whether `dir` is still a stale config dir of `base`.
pub(crate) fn still_stale(base: &OutputBase, dir: &Path, now: u64) -> bool {
    candidates(base).iter().any(|found| found == dir) && untouched(dir, now)
}

/// The output base that holds the config dir `dir`.
pub(crate) fn base_of(dir: &Path, workspace: &Path) -> Option<OutputBase> {
    dir.ancestors().nth(CONFIG_DEPTH).map(|found| OutputBase {
        dir: found.to_path_buf(),
        workspace: workspace.to_path_buf(),
    })
}

fn candidates(base: &OutputBase) -> Vec<PathBuf> {
    let Ok(roots) = fs::read_dir(base.dir.join("execroot")) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for out in roots
        .flatten()
        .map(|entry| entry.path().join("bazel-out"))
        .filter(|out| fs::symlink_metadata(out).is_ok_and(|meta| meta.is_dir()))
    {
        let Some(named) = linked_configs(&base.workspace, &out) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&out) else {
            continue;
        };
        found.extend(
            entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name();
                    entry.file_type().is_ok_and(|kind| kind.is_dir())
                        && !name.to_string_lossy().starts_with('_')
                        && !named.contains(&name)
                })
                .map(|entry| entry.path()),
        );
    }
    found.sort();
    found
}

fn linked_configs(workspace: &Path, out: &Path) -> Option<Vec<OsString>> {
    let real_out = fs::canonicalize(out).ok()?;
    let mut named = Vec::new();
    for entry in fs::read_dir(workspace).ok()?.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
            continue;
        }
        let link = entry.path();
        let Ok(target) = fs::read_link(&link) else {
            continue;
        };
        let target = workspace.join(target);
        let inside = target
            .strip_prefix(out)
            .or_else(|_| target.strip_prefix(&real_out))
            .map(Path::to_path_buf)
            .ok()
            .or_else(|| {
                let real = fs::canonicalize(&link).ok()?;
                real.strip_prefix(&real_out).ok().map(Path::to_path_buf)
            });
        if let Some(Component::Normal(config)) =
            inside.as_deref().and_then(|rest| rest.components().next())
        {
            named.push(config.to_os_string());
        }
    }
    Some(named)
}

fn untouched(dir: &Path, now: u64) -> bool {
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(meta) = fs::symlink_metadata(&next) else {
            return false;
        };
        if !old(&meta, now) {
            return false;
        }
        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(&next) else {
                return false;
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    return false;
                };
                pending.push(entry.path());
            }
        }
    }
    true
}

fn old(meta: &Metadata, now: u64) -> bool {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .is_some_and(|since| now.saturating_sub(since.as_secs()) >= STALE_CONFIG_SECS)
}
