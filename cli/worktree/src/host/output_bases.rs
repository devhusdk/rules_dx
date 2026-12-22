use super::downloads::seconds;
use super::paths::{resolved, same_path};
use super::{INSTALL_BASE_MIN_AGE, OutputBase};
use core::iter;
use dx_os_sys::fs::is_link;
use dx_os_sys::host;
use std::fs;
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};

const INSTALL_BASE_FILE: &str = "A-server.jar";
const OWNER_FILE: &str = "DO_NOT_BUILD_HERE";

fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

pub(crate) fn has_owner(dir: &Path) -> bool {
    dir.join(OWNER_FILE).exists()
}

fn read_output_base(dir: PathBuf) -> Option<OutputBase> {
    let shaped = dir.join("lock").is_file() || real_dir(&dir.join("execroot"));
    if !shaped {
        return None;
    }
    let text = fs::read_to_string(dir.join(OWNER_FILE)).ok()?;
    let workspace = PathBuf::from(text.trim());
    workspace
        .is_absolute()
        .then_some(OutputBase { dir, workspace })
}

fn push_new(bases: &mut Vec<OutputBase>, base: OutputBase) {
    if !bases.iter().any(|known| known.dir == base.dir) {
        bases.push(base);
    }
}

pub(crate) fn scan_output_bases(roots: &[PathBuf]) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for base in entries
            .flatten()
            .filter_map(|entry| read_output_base(entry.path()))
        {
            push_new(&mut bases, base);
        }
    }
    let targets = link_targets(roots);
    bases.retain(|base| is_link(&base.dir) || !targets.contains(&resolved(&base.dir)));
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

pub(super) fn link_targets(roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .filter_map(|root| fs::read_dir(root).ok())
        .flat_map(Iterator::flatten)
        .map(|entry| entry.path())
        .filter(|path| is_link(path))
        .map(|path| resolved(&path))
        .collect()
}

pub(crate) fn find_output_bases(roots: &[PathBuf], depth: usize) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> = roots.iter().map(|root| (root.clone(), 1)).collect();
    while let Some((dir, level)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            match read_output_base(path.clone()) {
                Some(base) => push_new(&mut bases, base),
                None if level < depth => pending.push((path, level.saturating_add(1))),
                None => {}
            }
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

pub(crate) fn linked_output_bases(workspaces: &[PathBuf]) -> Vec<OutputBase> {
    let mut bases: Vec<OutputBase> = Vec::new();
    for workspace in workspaces {
        let Ok(entries) = fs::read_dir(workspace) else {
            continue;
        };
        let physical = fs::canonicalize(workspace).ok();
        let tops: Vec<&Path> = iter::once(workspace.as_path())
            .chain(physical.as_deref())
            .collect();
        for entry in entries.flatten() {
            let linked = entry.file_name().to_string_lossy().starts_with("bazel-")
                && entry.file_type().is_ok_and(|kind| kind.is_symlink());
            let Some(target) = linked.then(|| fs::read_link(entry.path()).ok()).flatten() else {
                continue;
            };
            let target = workspace.join(target);
            if target.components().any(|part| part == Component::ParentDir) {
                continue;
            }
            let base = target
                .ancestors()
                .find(|dir| dir.file_name().is_some_and(|name| name == "execroot"))
                .and_then(Path::parent)
                .filter(|dir| real_dirs_below(&tops, dir))
                .and_then(|dir| read_output_base(dir.to_path_buf()));
            if let Some(found) = base {
                push_new(&mut bases, found);
            }
        }
    }
    bases.sort_by(|left, right| left.dir.cmp(&right.dir));
    bases
}

fn real_dirs_below(tops: &[&Path], dir: &Path) -> bool {
    let stop = tops
        .iter()
        .copied()
        .find(|top| dir.starts_with(top))
        .or_else(|| dir.parent());
    stop.is_some_and(|stop| {
        dir != stop
            && dir
                .ancestors()
                .take_while(|step| *step != stop)
                .all(real_dir)
    })
}

pub(crate) fn scan_install_bases(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut installs: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root.join("install")) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let settled = entry
                .metadata()
                .ok()
                .filter(Metadata::is_dir)
                .and_then(|meta| meta.modified().ok())
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age >= INSTALL_BASE_MIN_AGE);
            if settled && dir.join(INSTALL_BASE_FILE).is_file() && !installs.contains(&dir) {
                installs.push(dir);
            }
        }
    }
    installs.sort();
    installs
}

#[must_use]
#[inline]
pub fn has_output_base(roots: &[PathBuf], workspace: &Path) -> bool {
    scan_output_bases(roots)
        .iter()
        .any(|base| same_path(&base.workspace, workspace))
}

pub(super) fn output_base_idle(base: &Path) -> Option<bool> {
    host::server_idle(&base.join("lock"))
}

pub(super) fn output_base_used(base: &Path) -> Option<u64> {
    ["lock", "command.log"]
        .iter()
        .filter_map(|name| fs::metadata(base.join(name)).ok())
        .map(|meta| seconds(&meta))
        .max()
}
