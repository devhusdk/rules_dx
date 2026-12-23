use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use dx_digest::{Fields, to_hex};
use dx_path::state;

use super::cache::slot_caches;
use super::git;
use super::host::Host;
use super::keep::rebuilt_local_name;

pub(crate) fn fingerprint(
    host: &dyn Host,
    checkout: &Path,
    left_out: &[PathBuf],
) -> Option<String> {
    let stop = || host.interrupted();
    let mut fields = Fields::new();
    if fs::symlink_metadata(checkout.join(".git")).is_ok() {
        for part in git::head_index_and_operation(checkout, &stop).ok()? {
            fields.field(&part);
        }
        let submodules = git::admin_dir(checkout)?.join("modules");
        if fs::symlink_metadata(&submodules).is_ok() {
            add_files(&mut fields, &submodules, &|_| false, &stop).ok()?;
        }
    }
    let local = state::local_dir(checkout);
    let caches = slot_caches(checkout);
    let deletable_without_consent = |path: &Path| {
        path.parent() == Some(local.as_path())
            && (caches.iter().any(|cache| cache == path)
                || path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| rebuilt_local_name(&local, name)))
    };
    let skip =
        |path: &Path| left_out.iter().any(|dir| dir == path) || deletable_without_consent(path);
    add_files(&mut fields, checkout, &skip, &stop).ok()?;
    Some(to_hex(&fields.blake3()))
}

fn add_files(
    fields: &mut Fields,
    root: &Path,
    skip: &dyn Fn(&Path) -> bool,
    stop: &dyn Fn() -> Option<i32>,
) -> io::Result<()> {
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        if stop().is_some() {
            return Err(ErrorKind::Interrupted.into());
        }
        let mut children = fs::read_dir(&dir)?
            .map(|child| child.map(|found| found.path()))
            .collect::<io::Result<Vec<_>>>()?;
        children.sort();
        for path in children {
            if skip(&path) {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.is_dir() {
                open.push(path);
                continue;
            }
            fields.field(path.as_os_str().as_encoded_bytes());
            fields.field(&metadata.len().to_le_bytes());
            if metadata.is_symlink() {
                fields.field(fs::read_link(&path)?.as_os_str().as_encoded_bytes());
            } else {
                let changed = dx_os_sys::fs::change(&path, &metadata)?.ctime_nanos;
                fields.field(&changed.to_le_bytes());
            }
        }
    }
    Ok(())
}
