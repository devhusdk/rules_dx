use super::PNPM_WORKSPACE;
use super::file_checks::{in_dir, parent_dirs, read_failed};
use super::types::{DependencySetsError, ResolvedSet};
use crate::module_pin::listed_text;
use dx_ecosystems::Ecosystem;
use globset::GlobBuilder;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PnpmLayout {
    Member(String),
    Outside,
    Own,
}

struct ParentWorkspace {
    dir: String,
    packages: Vec<String>,
}

impl ParentWorkspace {
    fn has_member(&self, dir: &str) -> bool {
        let rel = if self.dir == "." {
            Some(dir)
        } else {
            dir.strip_prefix(&self.dir)
                .and_then(|rest| rest.strip_prefix('/'))
        };
        let matches = |pattern: &str| {
            GlobBuilder::new(pattern.trim_start_matches("./").trim_end_matches('/'))
                .literal_separator(true)
                .build()
                .is_ok_and(|glob| rel.is_some_and(|path| glob.compile_matcher().is_match(path)))
        };
        let is_left_out = self
            .packages
            .iter()
            .filter_map(|pattern| pattern.strip_prefix('!'))
            .any(matches);
        !is_left_out && self.packages.iter().any(|pattern| matches(pattern))
    }

    fn is_root_only(&self) -> bool {
        self.packages == ["."]
    }
}

pub(super) fn check_npm_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    match nearest_parent_pnpm_workspace(workspace, &set.dir)? {
        Some(parent) if !parent.is_root_only() => Err(DependencySetsError::UnsupportedNpmLayout {
            detail: format!(
                "{} makes pnpm write the parent workspace lock",
                in_dir(&parent.dir, PNPM_WORKSPACE)
            ),
            dir: set.dir.clone(),
            name: set.name.clone(),
        }),
        _ => Ok(()),
    }
}

pub(crate) fn shares_pnpm_lock(workspace: &Path, dir: &str) -> Result<bool, DependencySetsError> {
    Ok(nearest_parent_pnpm_workspace(workspace, dir)?.is_some_and(|parent| !parent.is_root_only()))
}

fn nearest_parent_pnpm_workspace(
    workspace: &Path,
    set_dir: &str,
) -> Result<Option<ParentWorkspace>, DependencySetsError> {
    if workspace.join(in_dir(set_dir, PNPM_WORKSPACE)).is_file() {
        return Ok(None);
    }
    for dir in parent_dirs(set_dir).into_iter().skip(1) {
        let config = in_dir(dir, PNPM_WORKSPACE);
        if let Some(text) = listed_text(&workspace.join(&config)).map_err(read_failed(&config))? {
            return Ok(Some(ParentWorkspace {
                dir: dir.to_owned(),
                packages: yaml_list(&text, "packages:"),
            }));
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
        && nearest_parent_pnpm_workspace(workspace, &set.dir)?
            .is_some_and(|parent| parent.is_root_only()))
}

#[inline]
pub fn pnpm_layout(workspace: &Path, folder: &str) -> Result<PnpmLayout, DependencySetsError> {
    let dir = if folder.is_empty() { "." } else { folder };
    Ok(match nearest_parent_pnpm_workspace(workspace, dir)? {
        None => PnpmLayout::Own,
        Some(parent) if !parent.has_member(dir) => PnpmLayout::Outside,
        Some(parent) if parent.dir == "." => PnpmLayout::Member(String::new()),
        Some(parent) => PnpmLayout::Member(parent.dir),
    })
}

pub(super) fn yaml_list(text: &str, key: &str) -> Vec<String> {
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
        let Some(rest) = line.strip_prefix(key) else {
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
