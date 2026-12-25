#[cfg(test)]
#[path = "sync_tests.rs"]
mod sync_tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::path_io::PathIoError;
use dx_error::{DxError, Location};
use dx_module_bazel::MODULE_BAZEL;
use dx_path::state;
use dx_settings::Settings;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::roots::{Roots, made_by_dx, planned_configs};
use crate::tools_gen::TOOL_CONFIGS;
use crate::{
    Detected, GITLAB_CI, GenerateError, Inputs, ShippedConfigs, base_path, bases_dir, references,
    render, selected_configs,
};

type Detect<'run> = dyn FnMut() -> Result<Detected, PathIoError> + 'run;

const LOCK_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub deleted: Vec<String>,
    pub warnings: Vec<String>,
    pub written: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Generate(#[from] GenerateError),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Module(#[from] PathIoError),
    #[error("{}: dx keeps no files here, but an outdated dx on your PATH may still write some; install the current dx, move out what you need, then delete it", path.display())]
    NotDxState { path: PathBuf },
    #[error("{0}")]
    Settings(DxError),
}

impl SyncError {
    #[inline]
    #[must_use]
    pub fn in_workspace(self, root: &Path) -> DxError {
        let place = match self {
            Self::Generate(problem) => return problem.into(),
            Self::Io { ref path, .. } | Self::NotDxState { ref path } => {
                Location::within(root, path)
            }
            Self::Settings(problem) => return problem,
            Self::Module(ref error) => Location::within(root, error.path()),
        };
        DxError::failure(self.to_string()).with_location(Some(place))
    }
}

struct Stale<'input> {
    erase: bool,
    keep: &'input BTreeSet<&'input str>,
    kept_dirs: &'input [String],
}

impl Stale<'_> {
    fn keeps(&self, rel: &str) -> bool {
        self.keep.contains(rel) || self.kept_dirs.iter().any(|dir| rel.starts_with(dir))
    }
}

struct Snapshot {
    dx_refs: BTreeMap<String, Vec<String>>,
    planned_configs: BTreeSet<String>,
    repo: String,
    settings: Settings,
}

struct Tree<'input> {
    planned: &'input BTreeMap<String, String>,
    root: &'input Path,
}

impl Tree<'_> {
    fn planned_module(&self) -> Option<&str> {
        self.planned
            .get(MODULE_BAZEL)
            .filter(|_| !self.root.join(MODULE_BAZEL).exists())
            .map(String::as_str)
    }

    fn repo(&self) -> Result<String, SyncError> {
        match self.planned_module() {
            Some(text) => Ok(dx_module_bazel::rules_dx_repo_of(text)),
            None => Ok(dx_module_bazel::rules_dx_repo(self.root)?),
        }
    }

    fn settings(&self) -> Result<Settings, SyncError> {
        match self.planned_module() {
            Some(text) => dx_settings::parse(text),
            None => dx_settings::load(self.root),
        }
        .map_err(SyncError::Settings)
    }
}

impl Snapshot {
    fn take(root: &Path) -> Result<Self, SyncError> {
        Self::take_with(&Tree {
            planned: &BTreeMap::new(),
            root,
        })
    }

    fn take_with(tree: &Tree<'_>) -> Result<Self, SyncError> {
        Ok(Self {
            dx_refs: dx_refs(tree.root)?,
            planned_configs: planned_configs(tree.planned).collect(),
            repo: tree.repo()?,
            settings: tree.settings()?,
        })
    }
}

fn dx_refs(root: &Path) -> Result<BTreeMap<String, Vec<String>>, SyncError> {
    let made = made_by_dx(root)?;
    let mut refs = BTreeMap::new();
    for name in TOOL_CONFIGS
        .iter()
        .flat_map(|tool| tool.files.iter())
        .filter(|name| !name.contains('*'))
    {
        if refs.contains_key(*name) || made.contains(name) || !root.join(name).is_file() {
            continue;
        }
        let path = root.join(name);
        let text = match fs::read_to_string(&path) {
            Err(error) if error.kind() == io::ErrorKind::InvalidData => continue,
            read => read.map_err(io_error(&path))?,
        };
        let paths = references::dx_paths(&text);
        if !paths.is_empty() {
            let _unused4 = refs.insert((*name).to_owned(), paths);
        }
    }
    Ok(refs)
}

pub(crate) fn io_error(path: &Path) -> impl FnOnce(io::Error) -> SyncError {
    let path = path.to_path_buf();
    move |source| SyncError::Io { path, source }
}

#[inline]
pub fn sync(
    root: &Path,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<SyncReport, SyncError> {
    let mut report = SyncReport::default();
    drop(sync_files(root, configs, detect, &mut report)?);
    Ok(report)
}

#[inline]
pub fn sync_files(
    root: &Path,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
    report: &mut SyncReport,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    let lock_path = state::sync_lock_path(root);
    let _lock =
        lease::acquire_exclusive_at(&lock_path, LOCK_TIMEOUT).map_err(io_error(&lock_path))?;
    let snapshot = Snapshot::take(root)?;
    let (files, roots) = plan_from(root, &snapshot, configs, detect)?;
    refuse_old_state(root)?;
    roots.apply(root, true, report)?;
    write_files(root, &snapshot, &files, report)?;
    Ok(files)
}

#[inline]
pub fn plan(
    root: &Path,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    plan_from(root, &Snapshot::take(root)?, configs, detect).map(all_files)
}

#[inline]
pub fn plan_with(
    root: &Path,
    planned: &BTreeMap<String, String>,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    let tree = Tree { planned, root };
    plan_from(root, &Snapshot::take_with(&tree)?, configs, detect).map(all_files)
}

fn all_files((mut files, roots): (BTreeMap<String, Vec<u8>>, Roots)) -> BTreeMap<String, Vec<u8>> {
    files.extend(
        roots
            .files()
            .map(|(name, text)| (name.to_owned(), text.as_bytes().to_vec())),
    );
    files
}

#[inline]
pub fn plan_changes(
    root: &Path,
    planned: &BTreeMap<String, String>,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<SyncReport, SyncError> {
    let mut report = SyncReport::default();
    let snapshot = Snapshot::take_with(&Tree { planned, root })?;
    let (files, roots) = plan_from(root, &snapshot, configs, detect)?;
    roots.apply(root, false, &mut report)?;
    let rendered = files.keys().map(String::as_str).collect();
    delete_stale(root, &snapshot.dx_refs, &rendered, false, &mut report)?;
    report.written.extend(
        files
            .iter()
            .filter(|(rel, bytes)| !dx_atomic_fs::holds(&root.join(rel), bytes))
            .map(|(rel, _)| rel.clone()),
    );
    Ok(report)
}

fn plan_from(
    root: &Path,
    snapshot: &Snapshot,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<(BTreeMap<String, Vec<u8>>, Roots), SyncError> {
    let mut detected = detect()?;
    detected
        .configs
        .extend(snapshot.planned_configs.iter().cloned());
    let selected = selected_configs(&snapshot.settings, &detected.families);
    let roots = Roots::plan(root, detected.configs, &selected)?;
    let inputs = Inputs {
        configs: roots.listed.clone(),
        families: detected.families,
        gitlab: root.join(GITLAB_CI).exists(),
        repo: snapshot.repo.clone(),
        settings: snapshot.settings.clone(),
    };
    let mut files = render(&inputs, configs)?;
    files.extend(roots.records());
    Ok((files, roots))
}

fn delete_stale(
    root: &Path,
    dx_refs: &BTreeMap<String, Vec<String>>,
    rendered: &BTreeSet<&str>,
    erase: bool,
    report: &mut SyncReport,
) -> Result<(), SyncError> {
    let mut keep = rendered.clone();
    let mut kept_dirs = Vec::new();
    for (file, paths) in dx_refs {
        for path in paths {
            let under = format!("{path}/");
            if rendered.contains(path.as_str())
                || rendered.iter().any(|rel| rel.starts_with(&under))
            {
                continue;
            }
            let on_disk = root.join(path);
            if on_disk.is_dir() {
                kept_dirs.push(under);
            } else if on_disk.is_file() {
                let _unused1 = keep.insert(path);
                if let Some((dir, _)) = path.rsplit_once('/')
                    && dir != state::DX_DIR
                {
                    kept_dirs.push(format!("{dir}/"));
                }
            } else {
                report.warnings.push(format!(
                    "dx: warning: {file} references {path}, which does not exist"
                ));
                continue;
            }
            report.warnings.push(format!(
                "dx: warning: {file} references {path}, which dx does not render; kept it"
            ));
        }
    }
    let packages: Vec<String> = TOOL_CONFIGS
        .iter()
        .filter_map(base_path)
        .filter(|base| rendered.contains(base.as_str()))
        .filter_map(|base| {
            let (dir, _) = base.rsplit_once('/')?;
            Some(format!("{dir}/{}", state::NODE_MODULES))
        })
        .collect();
    keep.extend(packages.iter().map(String::as_str));
    let stale = Stale {
        erase,
        keep: &keep,
        kept_dirs: &kept_dirs,
    };
    for rel in [state::DX_DIR, &bases_dir()] {
        let _unused2 = remove_stale(&root.join(rel), rel, &stale, &mut report.deleted)?;
    }
    Ok(())
}

fn write_files(
    root: &Path,
    snapshot: &Snapshot,
    files: &BTreeMap<String, Vec<u8>>,
    report: &mut SyncReport,
) -> Result<(), SyncError> {
    let rendered = files.keys().map(String::as_str).collect();
    delete_stale(root, &snapshot.dx_refs, &rendered, true, report)?;
    let mut pending = Vec::new();
    for (rel, bytes) in files {
        let path = root.join(rel);
        if dx_atomic_fs::holds(&path, bytes) {
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_error(parent))?;
        }
        pending.push((path, bytes.as_slice(), rel));
    }
    let batch: Vec<(&Path, &[u8])> = pending
        .iter()
        .map(|(path, bytes, _)| (path.as_path(), *bytes))
        .collect();
    let outcome = dx_atomic_fs::write_atomic_all(&batch);
    report.written.extend(
        pending
            .iter()
            .filter(|(path, bytes, _)| outcome.is_ok() || dx_atomic_fs::holds(path, bytes))
            .map(|&(_, _, rel)| rel.clone()),
    );
    outcome.map_err(|(path, source)| SyncError::Io { path, source })
}

fn remove_file_or_link(path: &Path) -> io::Result<()> {
    let removed = fs::remove_file(path);
    #[cfg(windows)]
    let removed = match removed {
        Err(error) if fs::remove_dir(path).is_err() => Err(error),
        Ok(()) | Err(_) => Ok(()),
    };
    removed
}

fn is_not_found(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
}

pub(crate) fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

fn refuse_old_state(root: &Path) -> Result<(), SyncError> {
    let path = root.join(state::KEPT_DIR);
    let is_dir = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata.is_dir(),
        Err(error) if is_absent(&error) => return Ok(()),
        Err(error) => return Err(io_error(&path)(error)),
    };
    if is_dir
        && fs::read_dir(&path)
            .map_err(io_error(&path))?
            .next()
            .is_none()
    {
        return Ok(());
    }
    Err(SyncError::NotDxState { path })
}

fn remove_stale(
    dir: &Path,
    rel: &str,
    keep: &Stale<'_>,
    deleted: &mut Vec<String>,
) -> Result<bool, SyncError> {
    let top = rel == state::DX_DIR;
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) if is_not_found(&error) => return Ok(true),
        Err(error) => return Err(io_error(dir)(error)),
    };
    let mut entries: Vec<(String, PathBuf)> = listing
        .map(|entry| {
            entry
                .map(|entry| {
                    (
                        entry.file_name().to_string_lossy().into_owned(),
                        entry.path(),
                    )
                })
                .map_err(io_error(dir))
        })
        .collect::<Result<_, _>>()?;
    entries.sort();
    let mut empty = true;
    for (name, path) in entries {
        let child = format!("{rel}/{name}");
        let is_dir = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata.is_dir(),
            Err(error) if is_not_found(&error) => continue,
            Err(error) => return Err(io_error(&path)(error)),
        };
        if is_dir {
            empty &= remove_stale(&path, &child, keep, deleted)?;
        } else if keep.keeps(&child) {
            empty = false;
        } else if !keep.erase {
            deleted.push(child);
        } else {
            match remove_file_or_link(&path) {
                Ok(()) => deleted.push(child),
                Err(error) if is_not_found(&error) => {}
                Err(error) => return Err(io_error(&path)(error)),
            }
        }
    }
    if empty && !top && keep.erase {
        return match fs::remove_dir(dir) {
            Ok(()) => Ok(true),
            Err(error) if is_not_found(&error) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(false),
            Err(error) => Err(io_error(dir)(error)),
        };
    }
    Ok(empty && !top)
}
