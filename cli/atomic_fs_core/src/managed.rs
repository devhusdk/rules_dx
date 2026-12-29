use dx_host::Os;
use dx_os_sys_core::fs::{is_link, link_dir, link_file};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Directory,
    File,
    Link,
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkPolicy {
    LinkOrCopy,
    RequireLink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mechanism {
    Copied,
    Linked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PointerKind {
    Directory,
    File,
}

#[inline]
pub fn classify(path: &Path) -> io::Result<EntryKind> {
    match fs::symlink_metadata(path) {
        Ok(_) if is_link(path) => Ok(EntryKind::Link),
        Ok(meta) if meta.is_dir() => Ok(EntryKind::Directory),
        Ok(_) => Ok(EntryKind::File),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(EntryKind::Missing),
        Err(err) => Err(err),
    }
}

#[inline]
pub fn materialize_file(
    source: &Path,
    destination: &Path,
    policy: LinkPolicy,
) -> io::Result<Mechanism> {
    materialize_file_with(source, destination, policy, &link_file)
}

#[inline]
pub fn materialize_file_with(
    source: &Path,
    destination: &Path,
    policy: LinkPolicy,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<Mechanism> {
    match classify(source)? {
        EntryKind::File | EntryKind::Link => {}
        EntryKind::Missing => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("source {} does not exist", source.display()),
            ));
        }
        EntryKind::Directory => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("source {} is a directory", source.display()),
            ));
        }
    }
    match classify(destination)? {
        EntryKind::Missing | EntryKind::File => {}
        EntryKind::Link => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "destination {} is a link; refusing to write through it",
                    destination.display()
                ),
            ));
        }
        EntryKind::Directory => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "destination {} is a directory; refusing to replace a tree",
                    destination.display()
                ),
            ));
        }
    }
    if matches!(policy, LinkPolicy::LinkOrCopy) {
        match link(source, destination) {
            Ok(()) => return Ok(Mechanism::Linked),
            Err(_) => return copy_file(source, destination),
        }
    }
    link(source, destination)?;
    Ok(Mechanism::Linked)
}

#[inline]
pub fn remove_managed(path: &Path) -> io::Result<()> {
    match classify(path)? {
        EntryKind::Missing => Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} does not exist", path.display()),
        )),
        EntryKind::Directory => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is a directory; remove the tree deliberately instead",
                path.display()
            ),
        )),
        EntryKind::File => fs::remove_file(path),
        EntryKind::Link => unlink_entry(path),
    }
}

fn copy_file(source: &Path, destination: &Path) -> io::Result<Mechanism> {
    let input = crate::open_source(source)?;
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(&crate::staging_prefix(destination))
        .suffix(crate::STAGING_SUFFIX)
        .tempfile_in(parent)?;
    crate::persist_copy(input, staging, destination, crate::Durability::Unsynced)
        .map(|()| Mechanism::Copied)
}

#[inline]
pub fn create_pointer(target: &Path, pointer: &Path, kind: PointerKind) -> io::Result<()> {
    match kind {
        PointerKind::File => file_pointer(target, pointer, cfg!(windows)),
        PointerKind::Directory => link_dir(target, pointer),
    }
}

fn file_pointer(target: &Path, pointer: &Path, hard: bool) -> io::Result<()> {
    if !hard {
        return link_file(target, pointer);
    }
    let named = pointer
        .parent()
        .map_or_else(|| target.to_path_buf(), |parent| parent.join(target));
    let resolved = fs::canonicalize(named)?;
    fs::hard_link(&resolved, pointer).or_else(|_| fs::copy(&resolved, pointer).map(drop))
}

#[derive(Debug)]
pub enum LeafError {
    Replace(io::Error),
    Link(io::Error),
}

#[inline]
pub fn link_leaf(artifact: &Path, leaf: &Path, os: Os) -> Result<(), LeafError> {
    let prior = fs::symlink_metadata(leaf).is_ok();
    if prior && leaf_current(artifact, leaf, os) {
        return Ok(());
    }
    let parent = leaf
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix(&crate::staging_prefix(leaf))
        .suffix(crate::STAGING_SUFFIX)
        .make_in(parent, |path| {
            file_pointer(artifact, path, os == Os::Windows)
        })
        .and_then(|made| {
            let ((), stage) = made.keep()?;
            Ok(stage)
        })
        .map_err(if prior {
            LeafError::Replace
        } else {
            LeafError::Link
        })?;
    fs::rename(&stage, leaf).map_err(|error| {
        drop(remove_managed(&stage));
        LeafError::Replace(error)
    })
}

fn leaf_current(artifact: &Path, leaf: &Path, os: Os) -> bool {
    if os == Os::Windows {
        matches!((fs::read(leaf), fs::read(artifact)), (Ok(left), Ok(right)) if left == right)
    } else {
        fs::read_link(leaf).is_ok_and(|current| current == artifact)
    }
}

#[inline]
pub fn replace_pointer(target: &Path, pointer: &Path, kind: PointerKind) -> io::Result<()> {
    let parent = pointer
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    crate::create_dirs(parent)?;
    let ((), stage) = tempfile::Builder::new()
        .prefix(&crate::staging_prefix(pointer))
        .suffix(crate::STAGING_SUFFIX)
        .make_in(crate::long_path(parent)?, |path| {
            create_pointer(target, path, kind)
        })?
        .keep()?;
    publish_pointer(&stage, pointer, kind, cfg!(windows))
}

#[inline]
pub fn publish_pointer(
    stage: &Path,
    pointer: &Path,
    kind: PointerKind,
    clear_directory_link: bool,
) -> io::Result<()> {
    publish_pointer_with(stage, pointer, kind, clear_directory_link, &|from, to| {
        fs::rename(from, to)
    })
}

#[inline]
pub fn publish_pointer_with(
    stage: &Path,
    pointer: &Path,
    kind: PointerKind,
    clear_directory_link: bool,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    set_aside(pointer, kind, clear_directory_link, rename)
        .and_then(|aside| {
            let published = rename(stage, pointer);
            let Some(aside) = aside else {
                return published;
            };
            match published {
                Ok(()) => {
                    drop(unlink_entry(&aside));
                    Ok(())
                }
                Err(error) => match rename(&aside, pointer) {
                    Ok(()) => Err(error),
                    Err(restore) => Err(io::Error::new(
                        error.kind(),
                        format!(
                            "{error}; cannot restore the prior pointer from {}: {restore}",
                            aside.display()
                        ),
                    )),
                },
            }
        })
        .inspect_err(|_| {
            drop(remove_managed(stage));
        })
}

fn set_aside(
    pointer: &Path,
    kind: PointerKind,
    clear_directory_link: bool,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<Option<PathBuf>> {
    if !clear_directory_link
        || kind != PointerKind::Directory
        || classify(pointer)? != EntryKind::Link
    {
        return Ok(None);
    }
    let mut name = pointer.as_os_str().to_owned();
    name.push(".prior");
    let aside = PathBuf::from(name);
    if classify(&aside)? == EntryKind::Link {
        unlink_entry(&aside)?;
    }
    rename(pointer, &aside)?;
    Ok(Some(aside))
}

fn unlink_entry(path: &Path) -> io::Result<()> {
    remove_link(path, is_directory_entry(path)?)
}

#[cfg(windows)]
fn is_directory_entry(path: &Path) -> io::Result<bool> {
    use std::os::windows::fs::MetadataExt as _;

    const DIRECTORY_ATTRIBUTE: u32 = 0x10;
    Ok(fs::symlink_metadata(path)?.file_attributes() & DIRECTORY_ATTRIBUTE != 0)
}

#[cfg(unix)]
fn is_directory_entry(path: &Path) -> io::Result<bool> {
    Ok(fs::symlink_metadata(path)?.is_dir())
}

fn remove_link(path: &Path, directory: bool) -> io::Result<()> {
    if directory {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
#[path = "managed_tests.rs"]
mod tests;
