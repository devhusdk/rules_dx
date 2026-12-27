use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::name_matches;
use dx_lock::Error;
use dx_lockfiles::cabal::project_packages;

const CABAL_FILES: &str = "*.cabal";

pub(crate) fn cabal_files(dir: &Path) -> Result<Vec<String>, Error> {
    let manifest = &dx_families::hub("cabal")
        .ok_or_else(|| Error::new("cabal has no registry entry"))?
        .manifest;
    let path = dir.join(manifest);
    let project = if_exists(fs::read_to_string(&path))
        .map_err(|error| Error::new(format!("{}: {error}", path.display())))?
        .unwrap_or_default();
    let mut found = Vec::new();
    for package in project_packages(&project) {
        found.extend(matches(dir, package)?);
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn matches(dir: &Path, package: &str) -> Result<Vec<String>, Error> {
    let mut parts: Vec<&str> = package
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if package.starts_with('/') || package.contains("://") || parts.contains(&"..") {
        return Ok(Vec::new());
    }
    if Path::new(package)
        .extension()
        .is_none_or(|ext| ext != "cabal")
    {
        parts.push(CABAL_FILES);
    }
    let Some((file, folders)) = parts.split_last() else {
        return Ok(Vec::new());
    };
    let mut members = vec![String::new()];
    for folder in folders {
        members = below(dir, &members, folder, true)?;
    }
    members.retain(|member| !member.is_empty());
    below(dir, &members, file, false)
}

fn below(
    dir: &Path,
    folders: &[String],
    pattern: &str,
    want_dir: bool,
) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    for folder in folders {
        let path = dir.join(folder);
        let failed = |error| Error::new(format!("{}: {error}", path.display()));
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                continue;
            }
            Err(error) => return Err(failed(error)),
        };
        for entry in entries {
            let entry = entry.map_err(failed)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name_matches(pattern, &name) && entry.path().is_dir() == want_dir {
                found.push(if folder.is_empty() {
                    name
                } else {
                    format!("{folder}/{name}")
                });
            }
        }
    }
    Ok(found)
}
