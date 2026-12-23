use crate::AdoptError;
use crate::module_pin::read_build_file;
use dx_atomic_fs::path_io::if_exists;
use std::fs;
use std::io;
use std::path::Path;

fn clean_rel(path: &str) -> &str {
    let mut rest = path.trim_matches('/');
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped.trim_start_matches('/');
    }
    if rest.is_empty() { "." } else { rest }
}

pub(super) fn dir_label(dir: &str, file: &str) -> String {
    format!("//{dir}:{file}")
}

#[inline]
pub fn gazelle_excludes(root: &Path, dir: &str) -> Result<Vec<String>, AdoptError> {
    let Some((_, build)) = read_build_file(root, dir)? else {
        return Ok(Vec::new());
    };
    Ok(build
        .lines()
        .filter_map(|line| line.trim().strip_prefix("# gazelle:exclude"))
        .filter_map(|rest| rest.split_whitespace().next().map(clean_rel))
        .map(|target| {
            if dir.is_empty() {
                target.to_owned()
            } else {
                format!("{dir}/{target}")
            }
        })
        .collect())
}

pub(super) fn root_label(file: &str) -> String {
    format!("//:{file}")
}

pub(crate) fn root_match(root: &Path, pattern: &str) -> io::Result<Option<String>> {
    let Some(suffix) = pattern.strip_prefix('*') else {
        let found = if_exists(fs::metadata(root.join(pattern)))?;
        return Ok(found
            .is_some_and(|meta| meta.is_file())
            .then(|| pattern.to_owned()));
    };
    let Some(entries) = if_exists(fs::read_dir(root))? else {
        return Ok(None);
    };
    let mut names = Vec::new();
    for listed in entries {
        let entry = listed?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(suffix) && name != suffix && entry.file_type()?.is_file() {
            names.push(name);
        }
    }
    Ok(names.into_iter().min())
}
