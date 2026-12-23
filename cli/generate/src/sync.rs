#[cfg(test)]
#[path = "sync_tests.rs"]
mod sync_tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::time::Duration;
use dx_atomic_fs::lease;
use dx_atomic_fs::path_io::PathIoError;
use dx_config::config;
use dx_error::{DxError, Location};
use dx_path::state;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::tools_gen::TOOL_CONFIGS;
use dx_config::LoadProblem;

use crate::{GenerateError, Inputs, ShippedConfigs, bases_dir, references, render};

type Detect<'run> = dyn FnMut() -> Result<BTreeSet<String>, PathIoError> + 'run;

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
    #[error("{0}")]
    Load(#[from] LoadProblem),
    #[error(transparent)]
    Module(#[from] PathIoError),
    #[error("{}: dx keeps no files here, but an outdated dx on your PATH may still write some; install the current dx, move out what you need, then delete it", path.display())]
    NotDxState { path: PathBuf },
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
            Self::Load(problem) => return problem.into(),
            Self::Module(ref error) => Location::within(root, error.path()),
        };
        DxError::failure(self.to_string()).with_location(Some(place))
    }
}

struct Stale<'input> {
    keep: &'input BTreeSet<&'input str>,
    kept_dirs: &'input [String],
}

impl Stale<'_> {
    fn keeps(&self, rel: &str) -> bool {
        self.keep.contains(rel) || self.kept_dirs.iter().any(|dir| rel.starts_with(dir))
    }
}

struct Snapshot {
    config: Option<Vec<u8>>,
    dx_refs: BTreeMap<String, Vec<String>>,
    repo: String,
    root_files: BTreeSet<String>,
}

struct Tree<'input> {
    planned: &'input BTreeMap<String, String>,
    root: &'input Path,
}

impl Tree<'_> {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>, SyncError> {
        let path = self.root.join(name);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if is_absent(&error) => {
                Ok(self.planned.get(name).map(|text| text.clone().into_bytes()))
            }
            Err(error) => Err(io_error(&path)(error)),
        }
    }

    fn repo(&self) -> Result<String, SyncError> {
        match self.planned.get("MODULE.bazel") {
            Some(text) if !self.root.join("MODULE.bazel").exists() => {
                Ok(dx_module_bazel::rules_dx_repo_of(text))
            }
            _ => Ok(dx_module_bazel::rules_dx_repo(self.root)?),
        }
    }

    fn names(&self) -> Result<BTreeSet<String>, SyncError> {
        let mut names = match root_names(self.root) {
            Err(SyncError::Io { source, .. }) if is_absent(&source) => BTreeSet::new(),
            listed => listed?,
        };
        names.extend(
            self.planned
                .keys()
                .filter_map(|path| path.split('/').next())
                .map(str::to_owned),
        );
        Ok(names)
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
        let root = tree.root;
        let config = tree.read("dx.toml")?;
        let root_files = tree.names()?;
        let mut dx_refs = BTreeMap::new();
        for name in TOOL_CONFIGS
            .iter()
            .flat_map(|tool| tool.files.iter())
            .filter(|name| !name.contains('*'))
        {
            if dx_refs.contains_key(*name) || !root.join(name).is_file() {
                continue;
            }
            let path = root.join(name);
            let text = match fs::read_to_string(&path) {
                Err(error) if error.kind() == io::ErrorKind::InvalidData => continue,
                read => read.map_err(io_error(&path))?,
            };
            let paths = references::dx_paths(&text);
            if !paths.is_empty() {
                let _unused4 = dx_refs.insert((*name).to_owned(), paths);
            }
        }
        Ok(Self {
            config,
            dx_refs,
            repo: tree.repo()?,
            root_files,
        })
    }
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> SyncError {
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
    let files = plan_from(root, &snapshot, configs, detect)?;
    write_files(root, &snapshot, &files, report)?;
    Ok(files)
}

#[inline]
pub fn plan(
    root: &Path,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    plan_from(root, &Snapshot::take(root)?, configs, detect)
}

#[inline]
pub fn plan_with(
    root: &Path,
    planned: &BTreeMap<String, String>,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    let tree = Tree { planned, root };
    plan_from(root, &Snapshot::take_with(&tree)?, configs, detect)
}

fn plan_from(
    root: &Path,
    snapshot: &Snapshot,
    configs: ShippedConfigs<'_>,
    detect: &mut Detect<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, SyncError> {
    let config = match &snapshot.config {
        None => None,
        Some(bytes) => {
            let text = core::str::from_utf8(bytes).map_err(|error| LoadProblem::Read {
                path: root.join("dx.toml").display().to_string(),
                message: error.to_string(),
            })?;
            Some(config::parse(text)?)
        }
    };
    let inputs = Inputs {
        config,
        repo: snapshot.repo.clone(),
        families: detect()?,
        root_files: snapshot.root_files.clone(),
    };
    Ok(render(&inputs, configs)?)
}

fn write_files(
    root: &Path,
    snapshot: &Snapshot,
    files: &BTreeMap<String, Vec<u8>>,
    report: &mut SyncReport,
) -> Result<(), SyncError> {
    refuse_old_state(root)?;
    let mut keep: BTreeSet<&str> = files.keys().map(String::as_str).collect();
    let mut kept_dirs = Vec::new();
    for (file, paths) in &snapshot.dx_refs {
        for path in paths {
            let under = format!("{path}/");
            if files.contains_key(path) || files.keys().any(|rendered| rendered.starts_with(&under))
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
    let stale = Stale {
        keep: &keep,
        kept_dirs: &kept_dirs,
    };
    for rel in [state::DX_DIR, &bases_dir()] {
        let _unused2 = remove_stale(&root.join(rel), rel, &stale, &mut report.deleted)?;
    }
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

fn is_not_found(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
}

fn is_absent(error: &io::Error) -> bool {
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
        } else {
            match fs::remove_file(&path) {
                Ok(()) => deleted.push(child),
                Err(error) if is_not_found(&error) => {}
                Err(error) => return Err(io_error(&path)(error)),
            }
        }
    }
    if empty && !top {
        return match fs::remove_dir(dir) {
            Ok(()) => Ok(true),
            Err(error) if is_not_found(&error) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(false),
            Err(error) => Err(io_error(dir)(error)),
        };
    }
    Ok(false)
}

fn root_names(root: &Path) -> Result<BTreeSet<String>, SyncError> {
    fs::read_dir(root)
        .map_err(io_error(root))?
        .map(|entry| {
            entry
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .map_err(io_error(root))
        })
        .collect()
}
