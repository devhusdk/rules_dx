use super::merge::merge_owned;
use super::{Applied, FileKind, ScaffoldFile};
use crate::AdoptError;
use alloc::borrow::Cow;
use dx_error::DxError;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

#[inline]
pub(crate) fn scaffold_dest_within_root(
    root: &Path,
    relative: &str,
) -> Result<PathBuf, AdoptError> {
    let mut dest = root.to_path_buf();
    let mut pushed = false;
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => {
                dest.push(part);
                pushed = true;
            }
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => {
                return Err(AdoptError::ScaffoldEscapesRoot {
                    path: relative.to_owned(),
                });
            }
        }
    }
    if !pushed {
        return Err(AdoptError::ScaffoldEscapesRoot {
            path: relative.to_owned(),
        });
    }
    ensure_physically_within(root, relative)?;
    Ok(dest)
}

fn ensure_physically_within(root: &Path, relative: &str) -> Result<(), AdoptError> {
    match dx_path_resolve::resolve_target_in_workspace(root, relative) {
        Err(error) if error.kind() == ErrorKind::InvalidInput => {
            Err(AdoptError::ScaffoldEscapesRoot {
                path: relative.to_owned(),
            })
        }
        _ => Ok(()),
    }
}

#[inline]
pub fn preflight_destinations(root: &Path, relatives: &[&str]) -> Result<(), AdoptError> {
    for relative in relatives {
        drop(scaffold_dest_within_root(root, relative)?);
        let parts: Vec<_> = Path::new(relative).components().collect();
        let mut current = root.to_path_buf();
        let mut shown = PathBuf::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            current.push(part);
            shown.push(part);
            match fs::metadata(&current) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    return Err(AdoptError::NotADirectory {
                        path: shown.to_string_lossy().replace('\\', "/"),
                    });
                }
                Err(_) => break,
            }
        }
    }
    Ok(())
}

#[inline]
pub fn apply_scaffold(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    apply_files(root, files, applied, true)
}

#[inline]
pub fn refresh_scaffold(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
) -> Result<(), AdoptError> {
    apply_files(root, files, applied, false)
}

#[inline]
pub fn owned_file_drift(root: &Path, file: &ScaffoldFile) -> Result<bool, DxError> {
    if file.kind == FileKind::WriteOnce {
        return Ok(false);
    }
    let existing = match fs::read_to_string(root.join(&file.path)) {
        Ok(existing) => existing,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(DxError::failure(format!("{}: {error}", file.path))),
    };
    match merge_owned(file.kind, &existing, &file.content) {
        Ok(merged) => Ok(merged != existing),
        Err(error) => Err(DxError::failure(format!("{}: {error}", file.path))),
    }
}

fn apply_files(
    root: &Path,
    files: &[ScaffoldFile],
    applied: &mut Applied,
    create_missing: bool,
) -> Result<(), AdoptError> {
    let relatives: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    preflight_destinations(root, &relatives)?;
    let mut staged = Vec::with_capacity(files.len());
    for file in files {
        staged.push(write_target(scaffold_dest_within_root(root, &file.path)?)?);
    }
    let mut writes: Vec<(&str, &Path, Cow<'_, str>)> = Vec::new();
    for (file, dest) in files.iter().zip(staged.iter()) {
        if dest.exists() {
            if file.kind == FileKind::WriteOnce {
                if create_missing {
                    applied.refused.push(file.path.clone());
                }
                continue;
            }
            match merge_existing(file, dest)? {
                Merge::Same => {}
                Merge::Changed(merged) => {
                    writes.push((&file.path, dest, Cow::Owned(merged)));
                }
                Merge::Refused => applied.refused.push(file.path.clone()),
            }
            continue;
        }
        if !create_missing {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|error| AdoptError::CreateParent {
                detail: error.to_string(),
                parent: parent.display().to_string(),
            })?;
        }
        writes.push((&file.path, dest, Cow::Borrowed(&file.content)));
    }
    let batch: Vec<(&Path, &[u8])> = writes
        .iter()
        .map(|(_, dest, content)| (*dest, content.as_bytes()))
        .collect();
    let outcome = dx_atomic_fs::write_user_files(&batch);
    applied.wrote.extend(
        writes
            .iter()
            .filter(|(_, dest, content)| {
                outcome.is_ok() || dx_atomic_fs::holds(dest, content.as_bytes())
            })
            .map(|(path, ..)| (*path).to_owned()),
    );
    outcome.map_err(|(path, error)| AdoptError::WriteFile {
        detail: error.to_string(),
        path: path.display().to_string(),
    })
}

pub(crate) fn write_target(dest: PathBuf) -> Result<PathBuf, AdoptError> {
    let shown = dest.display().to_string();
    dx_atomic_fs::follow_link(dest).map_err(|error| AdoptError::WriteFile {
        detail: error.to_string(),
        path: shown,
    })
}

enum Merge {
    Changed(String),
    Refused,
    Same,
}

fn merge_existing(file: &ScaffoldFile, dest: &Path) -> Result<Merge, AdoptError> {
    let existing = fs::read_to_string(dest).map_err(|error| AdoptError::ReadFile {
        detail: error.to_string(),
        path: dest.display().to_string(),
    })?;
    Ok(match merge_owned(file.kind, &existing, &file.content) {
        Ok(merged) if merged == existing => Merge::Same,
        Ok(merged) => Merge::Changed(merged),
        Err(_) => Merge::Refused,
    })
}
