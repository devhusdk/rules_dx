use dx_path::host::Os;
use std::fs;
use std::path::{Path, PathBuf};

#[must_use]
#[inline]
pub fn same_path(left: &Path, right: &Path) -> bool {
    path_key(left) == path_key(right)
}

pub(crate) fn is_gone(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

pub(crate) fn path_key(path: &Path) -> String {
    normalize(&resolved(path), Os::host())
}

pub(crate) fn resolved(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            let tail = path
                .strip_prefix(ancestor)
                .unwrap_or_else(|_| Path::new(""));
            return if tail.as_os_str().is_empty() {
                real
            } else {
                real.join(tail)
            };
        }
    }
    path.to_path_buf()
}

pub(super) fn normalize(path: &Path, os: Os) -> String {
    let text = dx_path::posix(&dx_path::without_verbatim(path));
    let trimmed = text.trim_end_matches('/').to_owned();
    if os == Os::Windows {
        trimmed.to_lowercase()
    } else {
        trimmed
    }
}
