use crate::AdoptError;
use crate::module_pin::read_build_file;
use std::fs;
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

pub(crate) fn root_match(root: &Path, pattern: &str) -> Option<String> {
    let Some(suffix) = pattern.strip_prefix('*') else {
        return root.join(pattern).is_file().then(|| pattern.to_owned());
    };
    let mut names: Vec<String> = fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(suffix) && name != suffix)
        .collect();
    names.sort();
    names.into_iter().next()
}
