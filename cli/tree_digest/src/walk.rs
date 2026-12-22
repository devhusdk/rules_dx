use dx_path::state;
use std::fs;
use std::path::Path;

#[must_use]
#[inline]
pub fn tree_paths(root: &Path) -> Vec<String> {
    walk(root, true, &["node_modules"])
}

#[must_use]
#[inline]
pub fn walk(root: &Path, links: bool, skipped: &[&str]) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(kind) = entry.file_type() else {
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
    files
}
