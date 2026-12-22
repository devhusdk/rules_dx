use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};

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

#[inline]
pub fn files(root: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    add_folder("", root, &mut found)?;
    Ok(found)
}

#[inline]
pub fn files_as(name: &str, path: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    add(name.to_owned(), path.to_path_buf(), &mut found)?;
    Ok(found)
}

fn unlisted(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn add(name: String, path: PathBuf, found: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    let metadata = fs::metadata(&path).map_err(|error| unlisted(&path, &error))?;
    if metadata.is_dir() {
        return add_folder(&format!("{name}/"), &path, found);
    }
    found.push((name, path));
    Ok(())
}

fn add_folder(prefix: &str, folder: &Path, found: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    let at = |error: io::Error| unlisted(folder, &error);
    let mut entries = fs::read_dir(folder)
        .map_err(at)?
        .collect::<io::Result<Vec<_>>>()
        .map_err(at)?;
    entries.sort_by_key(DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            let error = io::Error::new(io::ErrorKind::InvalidData, "the name is not UTF-8");
            return Err(unlisted(&path, &error));
        };
        add(format!("{prefix}{name}"), path, found)?;
    }
    Ok(())
}
