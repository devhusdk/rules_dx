use super::PagesFile;
use super::error::PagesError;
use dx_atomic_fs::path_io;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

pub(super) const MAX_FILES: usize = 20_000;
pub(super) const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
const REJECTED_ROOTS: [(&str, &str); 3] = [
    ("_worker.js", "an executable Pages worker"),
    ("functions", "executable Pages Functions"),
    ("_routes.json", "Pages Functions routing"),
];
const SKIPPED_NAMES: [&str; 2] = [".git", "node_modules"];

fn pages_component_error(rel: &str, name: &str) -> Option<PagesError> {
    if name.is_empty() || name == "." || name == ".." || name.contains('\\') {
        return Some(PagesError::UnsafePath {
            rel: rel.to_owned(),
            control: false,
        });
    }
    if name.chars().any(char::is_control) {
        return Some(PagesError::UnsafePath {
            rel: rel.to_owned(),
            control: true,
        });
    }
    None
}

pub(super) fn pages_entry_name(dir: &Path, raw: OsString) -> Result<String, PagesError> {
    raw.into_string().map_err(|raw_owned| PagesError::NotUtf8 {
        dir: dir.to_path_buf(),
        name: raw_owned.to_string_lossy().into_owned(),
    })
}

fn pages_walk(dir: &Path, prefix: &str, files: &mut Vec<PagesFile>) -> Result<(), PagesError> {
    for path in path_io::read_dir(dir).map_err(PagesError::List)? {
        let raw = path.file_name().unwrap_or_default().to_owned();
        let name = pages_entry_name(dir, raw)?;
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if let Some(error) = pages_component_error(&rel, &name) {
            return Err(error);
        }
        if prefix.is_empty() {
            for (reject, what) in REJECTED_ROOTS {
                if name == reject {
                    return Err(PagesError::Executable { rel, what });
                }
            }
        }
        if SKIPPED_NAMES.contains(&name.as_str()) {
            return Err(PagesError::Skipped { rel });
        }
        let link = match fs::symlink_metadata(&path) {
            Ok(link) => link,
            Err(source) => return Err(PagesError::Stat { rel, source }),
        };
        let meta = if link.file_type().is_symlink() {
            let target = match fs::metadata(&path) {
                Ok(target) => target,
                Err(source) => return Err(PagesError::BrokenSymlink { rel, source }),
            };
            if !target.is_file() {
                return Err(PagesError::SymlinkNotFile { rel });
            }
            target
        } else {
            link
        };
        if meta.is_dir() {
            pages_walk(&path, &rel, files)?;
        } else if meta.is_file() {
            if meta.len() > MAX_FILE_BYTES {
                return Err(PagesError::TooLarge {
                    rel,
                    bytes: meta.len(),
                });
            }
            files.push(PagesFile {
                path: rel,
                source: path,
                size: meta.len(),
            });
        } else {
            return Err(PagesError::Special { rel });
        }
        if files.len() > MAX_FILES {
            return Err(PagesError::TooManyFiles);
        }
    }
    Ok(())
}

pub(crate) fn pages_scan_site(root: &Path) -> Result<Vec<PagesFile>, PagesError> {
    let meta = fs::metadata(root).map_err(|source| PagesError::SiteMissing {
        root: root.to_path_buf(),
        source,
    })?;
    if !meta.is_dir() {
        return Err(PagesError::SiteNotDir {
            root: root.to_path_buf(),
        });
    }
    let mut files = Vec::new();
    pages_walk(root, "", &mut files)?;
    if files.is_empty() {
        return Err(PagesError::SiteEmpty {
            root: root.to_path_buf(),
        });
    }
    if !files.iter().any(|file| file.path == "index.html") {
        return Err(PagesError::NoIndex {
            root: root.to_path_buf(),
        });
    }
    Ok(files)
}
