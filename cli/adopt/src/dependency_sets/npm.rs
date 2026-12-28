use super::PNPM_WORKSPACE;
use super::discovery::{GLOB_META, glob_dirs, present};
use super::file_checks::{in_dir, parent_dirs, read_failed};
use super::types::{DependencySetsError, ResolvedSet};
use super::validation::{beside, manifest_dir};
use crate::module_pin::listed_text;
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use globset::GlobBuilder;
use std::collections::BTreeSet;
use std::io;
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

fn package_folder(pattern: &str) -> &str {
    pattern.trim_start_matches("./").trim_end_matches('/')
}

fn covers(pattern: &str, member: &str) -> bool {
    let name = Ecosystem::Npm.manifest_name();
    GlobBuilder::new(&in_dir(package_folder(pattern), name))
        .literal_separator(true)
        .build()
        .is_ok_and(|glob| glob.compile_matcher().is_match(in_dir(member, name)))
}

impl ParentWorkspace {
    fn has_member(&self, dir: &str) -> bool {
        let rel = if self.dir == "." {
            Some(dir)
        } else {
            dir.strip_prefix(&self.dir)
                .and_then(|rest| rest.strip_prefix('/'))
        };
        rel.is_some_and(|member| {
            !self.leaves_out(member) && self.packages.iter().any(|pattern| covers(pattern, member))
        })
    }

    fn leaves_out(&self, member: &str) -> bool {
        self.packages
            .iter()
            .filter_map(|pattern| pattern.strip_prefix('!'))
            .any(|pattern| covers(pattern, member))
    }

    fn is_root_only(&self) -> bool {
        self.packages == ["."]
    }
}

pub(super) fn npm_member_manifests(
    manifest: &str,
    read: &dyn Fn(&str) -> io::Result<String>,
    dirs: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<BTreeSet<String>, DependencySetsError> {
    let config = beside(manifest, PNPM_WORKSPACE);
    let Some(text) = if_exists(read(&config)).map_err(read_failed(&config))? else {
        return Ok(BTreeSet::new());
    };
    let root = ParentWorkspace {
        dir: manifest_dir(&[manifest.to_owned()]),
        packages: yaml_list(&text, "packages:"),
    };
    let packages = |dir: &str| {
        let mut names = dirs(dir)?;
        names.retain(|name| {
            !name.starts_with('.') && name != "node_modules" && name != "bower_components"
        });
        Ok(names)
    };
    let mut found = BTreeSet::new();
    for pattern in root
        .packages
        .iter()
        .filter(|pattern| !pattern.starts_with('!'))
    {
        let folder = package_folder(pattern);
        let mut folders = Vec::new();
        for part in [Some(folder), folder.strip_suffix("/**")]
            .into_iter()
            .flatten()
        {
            if !part.contains(GLOB_META) {
                folders.push(part.to_owned());
            } else if let Ok(glob) = GlobBuilder::new(part).literal_separator(true).build() {
                folders.extend(glob_dirs(&root.dir, &glob, &packages)?);
            }
        }
        for member in folders {
            let Some(dir) = dx_path_core::join_relative(&root.dir, &member) else {
                continue;
            };
            let listed = in_dir(&dir, Ecosystem::Npm.manifest_name());
            if listed != manifest && !root.leaves_out(&member) && present(read, &listed) {
                let _new = found.insert(listed);
            }
        }
    }
    Ok(found)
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
