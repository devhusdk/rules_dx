use std::fs;
use std::io;
use std::path::Path;

#[inline]
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|error| failed(from, to, &error))?;
    }
    copy_entry(from, to)
}

fn failed(from: &Path, to: &Path, error: &io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("copy {} to {}: {error}", from.display(), to.display()),
    )
}

fn copy_entry(from: &Path, to: &Path) -> io::Result<()> {
    let at = |error: io::Error| failed(from, to, &error);
    if !fs::metadata(from).map_err(at)?.is_dir() {
        return copy_file(from, to).map_err(at);
    }
    fs::create_dir_all(to).map_err(at)?;
    for entry in fs::read_dir(from).map_err(at)? {
        let name = entry.map_err(at)?.file_name();
        copy_entry(&from.join(&name), &to.join(&name))?;
    }
    Ok(())
}

fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok_and(|found| !found.is_dir()) {
        #[cfg(windows)]
        crate::fs::make_writable(to);
        fs::remove_file(to)?;
    }
    fs::copy(from, to).map(drop)
}
