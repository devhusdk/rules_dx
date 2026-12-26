use dx_atomic_fs::path_io::{PathIoError, if_exists};
use dx_path::state;
use std::fs;
use std::io;
use std::path::Path;

#[inline]
pub fn tree_paths(root: &Path) -> Result<Vec<String>, PathIoError> {
    walk(root, true, &["node_modules"])
}

#[inline]
pub fn walk(root: &Path, links: bool, skipped: &[&str]) -> Result<Vec<String>, PathIoError> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let list = |source: io::Error| PathIoError::List {
            path: dir.clone(),
            source,
        };
        let Some(entries) = if_exists(fs::read_dir(&dir)).map_err(list)? else {
            continue;
        };
        for entry in entries {
            let Some(entry) = if_exists(entry).map_err(list)? else {
                continue;
            };
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Some(kind) = if_exists(entry.file_type()).map_err(list)? else {
                continue;
            };
            let rel = format!("{prefix}{name}");
            match (
                kind.is_dir(),
                kind.is_file() || (links && kind.is_symlink()),
            ) {
                (true, _) => {
                    if name != ".git"
                        && !state::is_dx_dir(&entry.path())
                        && !name.starts_with("bazel-")
                        && !skipped.contains(&name.as_str())
                    {
                        pending.push((entry.path(), format!("{rel}/")));
                    }
                }
                (false, true) => files.push(rel),
                (false, false) => {}
            }
        }
    }
    Ok(files)
}
