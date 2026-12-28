use std::ffi::OsString;
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

const REPOSITORY: &str = "packages/hackage.haskell.org";

const COMPRESSED: &str = "01-index.tar.gz";

#[inline]
#[must_use]
pub fn shared_index(env_get: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let cache = set("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.has_root())
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .or_else(|| set("LOCALAPPDATA").map(PathBuf::from))?;
    Some(cache.join("dx/update/cabal").join(COMPRESSED))
}

pub(crate) fn tar(cabal_dir: &Path) -> PathBuf {
    cabal_dir.join(REPOSITORY).join("01-index.tar")
}

fn compressed(cabal_dir: &Path) -> PathBuf {
    cabal_dir.join(REPOSITORY).join(COMPRESSED)
}

pub(crate) fn reuse(shared: &Path, cabal_dir: &Path) {
    match dx_atomic_fs::copy_scratch(shared, &compressed(cabal_dir)) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            warn("cannot read", shared, &error);
        }
        _ => {}
    }
}

pub(crate) fn keep(shared: &Path, cabal_dir: &Path) {
    dx_atomic_fs::remove_stale_staging(shared);
    if let Err(error) = replace(&compressed(cabal_dir), shared) {
        warn("cannot keep", shared, &error);
    }
}

fn replace(new: &Path, shared: &Path) -> io::Result<()> {
    let wanted = dx_digest::blake3_file(new)?;
    if dx_digest::blake3_file(shared).is_ok_and(|held| held == wanted) {
        return Ok(());
    }
    dx_atomic_fs::copy_scratch(new, shared)
}

fn warn(what: &str, shared: &Path, error: &io::Error) {
    drop(writeln!(
        io::stderr(),
        "haskell_lock: {what} the copy of the Hackage index, so the next lock downloads all of it: {}: {error}",
        shared.display()
    ));
}
