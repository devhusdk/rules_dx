use super::backends::{NpmBackend, npm_backend};
use super::file_checks::{in_dir, parent_dirs, read_failed};
use super::types::{DependencySetsError, ResolvedSet};
use super::{NPM_LOCK, PNPM_WORKSPACE, YARN_LOCK};
use crate::lock_hubs::lock_of;
use crate::module_pin::listed_text;
use dx_ecosystems::Ecosystem;
use std::path::Path;

pub(super) fn check_npm_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    let lock = in_dir(&set.dir, lock_of("npm")?);
    let unsupported = |detail: String| DependencySetsError::UnsupportedNpmLayout {
        detail,
        dir: set.dir.clone(),
        name: set.name.clone(),
    };
    let backend = npm_backend(set)?.ok_or_else(|| {
        unsupported(format!(
            "locks must include {lock}, {}, or {}",
            in_dir(&set.dir, YARN_LOCK),
            in_dir(&set.dir, NPM_LOCK)
        ))
    })?;
    if backend != NpmBackend::Pnpm {
        return Ok(());
    }
    match nearest_parent_pnpm_workspace(workspace, set)? {
        None | Some((_, true)) => Ok(()),
        Some((config, false)) => Err(unsupported(format!(
            "{config} makes pnpm write the parent workspace lock"
        ))),
    }
}

fn nearest_parent_pnpm_workspace(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<Option<(String, bool)>, DependencySetsError> {
    if workspace.join(in_dir(&set.dir, PNPM_WORKSPACE)).is_file() {
        return Ok(None);
    }
    for dir in parent_dirs(&set.dir).into_iter().skip(1) {
        let config = in_dir(dir, PNPM_WORKSPACE);
        if let Some(text) = listed_text(&workspace.join(&config)).map_err(read_failed(&config))? {
            let root_only = pnpm_workspace_packages(&text) == [".".to_owned()];
            return Ok(Some((config, root_only)));
        }
    }
    Ok(None)
}

#[inline]
pub fn npm_ignore_workspace(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<bool, DependencySetsError> {
    Ok(set.ecosystem == Ecosystem::Npm
        && npm_backend(set)? == Some(NpmBackend::Pnpm)
        && nearest_parent_pnpm_workspace(workspace, set)?.is_some_and(|(_, root_only)| root_only))
}

fn pnpm_workspace_packages(text: &str) -> Vec<String> {
    let clean = |item: &str| {
        item.split(" #")
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|ch| ch == '"' || ch == '\'')
            .to_owned()
    };
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("packages:") else {
            continue;
        };
        let rest_text = rest.split(" #").next().unwrap_or("").trim();
        if let Some(inline) = rest_text.strip_prefix('[') {
            let items = inline.trim_end_matches(']');
            out.extend(items.split(',').map(clean).filter(|item| !item.is_empty()));
            break;
        }
        for item in lines.by_ref() {
            let trimmed = item.trim();
            match trimmed.strip_prefix("- ") {
                Some(entry) => out.push(clean(entry)),
                None if !trimmed.is_empty() && !trimmed.starts_with('#') => break,
                None => {}
            }
        }
        break;
    }
    out
}
