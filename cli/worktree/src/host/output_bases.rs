use super::downloads::seconds;
use super::paths::{resolved, same_path};
use super::{INSTALL_BASE_MIN_AGE, OutputBase};
use core::iter;
use dx_atomic_fs::path_io;
use dx_os_sys::fs::is_link;
use dx_os_sys::host;
use dx_path::host::Os;
use std::ffi::OsStr;
use std::fs;
use std::fs::Metadata;
use std::path::{Component, Path, PathBuf};
use std::process;

const INSTALL_BASE_FILE: &str = "A-server.jar";
const INSTALL_DIR: &str = "install";
const MOVED: &str = "moved";
const SET_ASIDE: &str = "deleted";
const OWNER_FILE: &str = "DO_NOT_BUILD_HERE";

fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

pub(crate) fn has_owner(dir: &Path) -> bool {
    dir.join(OWNER_FILE).exists()
}

impl OutputBase {
    // Why: Bazel reports only the target of a link and saves the path it was given nowhere, so a link or other files may use a directory that Bazel did not place.
    pub(crate) fn kept_because(&self) -> Option<&'static str> {
        if is_link(&self.dir) {
            return Some("link");
        }
        let in_workspace = resolved(&self.dir).starts_with(resolved(&self.workspace));
        (!in_workspace && !placed_by_bazel(&self.dir)).then_some("custom path")
    }
}

fn placed_by_bazel(dir: &Path) -> bool {
    dir.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| names_a_workspace(name, Os::host()))
        && dir.with_file_name(INSTALL_DIR).is_dir()
}

// Why: Bazel names an output base after the MD5 of the workspace path, in 32 hex digits, or in 8 base-32 digits on Windows.
pub(super) fn names_a_workspace(name: &str, os: Os) -> bool {
    if os == Os::Windows {
        name.len() == 8
            && name
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7'))
    } else {
        is_md5(name)
    }
}

fn is_md5(name: &str) -> bool {
    name.len() == 32
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_output_base(dir: PathBuf) -> Option<OutputBase> {
    let shaped = dir.join("lock").is_file() || real_dir(&dir.join("execroot"));
    if !shaped {
        return None;
    }
    let text = path_io::read_to_string(&dir.join(OWNER_FILE)).ok()?;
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

pub(crate) fn moved_path(install: &Path, now: u64) -> PathBuf {
    install.with_extension(format!("{now}-{}.{MOVED}", process::id()))
}

pub(crate) fn aside_path(moved: &Path) -> PathBuf {
    moved.with_extension(SET_ASIDE)
}

pub(crate) fn is_moved(install: &Path) -> bool {
    is_left_as(install, MOVED)
}

pub(crate) fn is_aside(install: &Path) -> bool {
    is_left_as(install, SET_ASIDE)
}

fn is_left_as(install: &Path, end: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let parts = install
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(|name| name.split_once('.'))
        .and_then(|(name, rest)| Some((name, rest.strip_suffix(end)?.strip_suffix('.')?)));
    parts.is_some_and(|(name, run)| {
        is_md5(name)
            && run
                .split_once('-')
                .is_some_and(|(time, pid)| number(time) && number(pid))
    })
}

// Why: Bazel names an install after an MD5 on every platform. Any other name is that of a file somebody else keeps there.
pub(crate) fn is_install(dir: &Path) -> bool {
    dir.file_name().and_then(OsStr::to_str).is_some_and(is_md5)
}

pub(crate) fn install_name(install: &Path) -> Option<&str> {
    install.file_name()?.to_str()?.split('.').next()
}

pub(crate) fn scan_install_bases(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut installs: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root.join(INSTALL_DIR)) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let Some(meta) = entry.metadata().ok().filter(Metadata::is_dir) else {
                continue;
            };
            let settled = || {
                is_install(&dir)
                    && dir.join(INSTALL_BASE_FILE).is_file()
                    && meta
                        .modified()
                        .ok()
                        .and_then(|time| time.elapsed().ok())
                        .is_some_and(|age| age >= INSTALL_BASE_MIN_AGE)
            };
            if (is_aside(&dir) || is_moved(&dir) || settled()) && !installs.contains(&dir) {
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
