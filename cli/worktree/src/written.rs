use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write as _};
use std::path::Path;

use dx_path::state;
use dx_tree_digest::digest_table::StatCache;

use super::git;

const COPIES: &str = "dx-copies";

pub(crate) type Copies = BTreeMap<String, String>;

pub(crate) fn copies(checkout: &Path) -> Copies {
    git::admin_dir(checkout)
        .and_then(|admin| fs::read_to_string(admin.join(COPIES)).ok())
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once("  "))
        .map(|(digest, name)| (name.to_owned(), digest.to_owned()))
        .collect()
}

struct Tee {
    source: File,
    target: File,
}

impl Read for Tee {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.source.read(buf)?;
        self.target.write_all(buf.get(..read).unwrap_or_default())?;
        Ok(read)
    }
}

pub(crate) fn create(file: &Path) -> io::Result<Option<File>> {
    match File::create_new(file) {
        Ok(created) => Ok(Some(created)),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn replace(file: &Path, before: &str, after: &str) -> io::Result<bool> {
    if !dx_atomic_fs::holds(file, before.as_bytes()) {
        return Ok(false);
    }
    if before != after {
        dx_atomic_fs::write_scratch(file, after.as_bytes())?;
    }
    Ok(true)
}

pub(crate) fn copy(from: &Path, to: &Path) -> io::Result<Option<String>> {
    let source = File::open(from)?;
    let Some(target) = create(to)? else {
        return Ok(None);
    };
    target.set_permissions(source.metadata()?.permissions())?;
    dx_digest::sha256_reader_hex(Tee { source, target }).map(Some)
}

pub(crate) fn remember(checkout: &Path, files: &[(&str, String)]) -> io::Result<()> {
    let Some(admin) = git::admin_dir(checkout).filter(|_| !files.is_empty()) else {
        return Ok(());
    };
    let mut known = copies(checkout);
    for (name, digest) in files {
        let _before = known.insert((*name).to_owned(), digest.clone());
    }
    let text: String = known
        .iter()
        .map(|(name, digest)| dx_digest::sha256sum_line(digest, name))
        .collect();
    dx_atomic_fs::write_scratch(&admin.join(COPIES), text.as_bytes())
}

// Why: a dx from before `.cache/dx` still writes its state to `.dx/local`, where people may keep files too.
pub(crate) fn old_state(checkout: &Path, relative: &str) -> bool {
    let Some(inside) = relative
        .strip_prefix(state::KEPT_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    let file = checkout.join(relative);
    if !fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let Ok(bytes) = fs::read(&file) else {
        return false;
    };
    match inside {
        state::DX_BUILD => is_build_record(&bytes),
        state::SYNC_LOCK => bytes.is_empty(),
        state::DIGEST_STAT_CACHE | state::INPUT_STAT_CACHE | state::STAMP_STAT_CACHE => {
            StatCache::is_stored_form(&bytes)
        }
        state::QUALITY_SET => checkout
            .parent()
            .is_some_and(|pool| fs::read(pool.join(relative)).is_ok_and(|kept| kept == bytes)),
        _ => inside.split_once('/').is_some_and(|(dir, key)| {
            dir == state::OVERRIDE_STAT_CACHES
                && dx_digest::is_sha256_hex(key)
                && StatCache::is_stored_form(&bytes)
        }),
    }
}

fn is_build_record(bytes: &[u8]) -> bool {
    let Ok(text) = str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text.split('\n');
    let (Some(key), Some(binary), Some(stamp), None) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return false;
    };
    dx_digest::is_sha256_hex(key)
        && Path::new(binary).is_absolute()
        && stamp
            .split([' ', '.'])
            .all(|number| number.parse::<u128>().is_ok())
}
