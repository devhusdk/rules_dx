use super::discovery::{file_names, member_dirs, subdirs};
use super::file_checks::in_dir;
use super::layouts::project_packages;
use super::npm::yaml_list;
use super::types::{DependencySet, DependencySetsError};
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::{Ecosystem, name_matches};
use dx_lockfiles::uv;
use std::fs;
use std::io;
use std::path::Path;

const CABAL_FILES: &str = "*.cabal";

#[inline]
#[must_use]
pub fn cabal_packages(set: &DependencySet) -> Option<String> {
    (set.ecosystem == Ecosystem::Cabal).then(|| in_dir(&set.dir(), CABAL_FILES))
}

#[inline]
pub fn locked_members(
    workspace: &Path,
    set: &DependencySet,
) -> Result<Vec<String>, DependencySetsError> {
    if set.ecosystem == Ecosystem::Uv {
        return uv_members(workspace, set);
    }
    Ok(members_of(workspace, set).unwrap_or_default())
}

fn uv_members(workspace: &Path, set: &DependencySet) -> Result<Vec<String>, DependencySetsError> {
    let (Some(rel), Some(manifest)) = (set.locks.first(), set.manifests.first()) else {
        return Ok(Vec::new());
    };
    let Some(text) = if_exists(fs::read_to_string(workspace.join(rel))).map_err(|error| {
        DependencySetsError::Read {
            detail: error.to_string(),
            rel: rel.clone(),
        }
    })?
    else {
        return Ok(Vec::new());
    };
    let lock = uv::lock(&text).map_err(|error| DependencySetsError::InvalidToml {
        detail: error.to_string(),
        line: error.line(),
        rel: rel.clone(),
    })?;
    let sources: Vec<&str> = lock
        .packages
        .iter()
        .filter_map(|package| package.source.source_tree())
        .collect();
    Ok(at(&set.dir(), &sources, manifest))
}

fn members_of(workspace: &Path, set: &DependencySet) -> Option<Vec<String>> {
    let dir = set.dir();
    let manifest = set.manifests.first()?;
    let read = |rel: &str| fs::read_to_string(workspace.join(rel)).ok();
    let table = |rel: &str| toml::from_str::<toml::Table>(&read(rel)?).ok();
    let dirs = subdirs(workspace);
    let files = file_names(workspace);
    let globbed = |members: &[&str], file: &str| -> Option<Vec<String>> {
        let mut found = Vec::new();
        for member in members {
            for rel in member_dirs(manifest, &dir, member, &dirs).ok()? {
                found.extend(matching(&dir, &rel, file, &files)?);
            }
        }
        Some(found)
    };
    match set.ecosystem {
        Ecosystem::Npm => {
            let lock = read(set.locks.first()?)?;
            Some(at(&dir, &pnpm_importers(&lock), manifest))
        }
        Ecosystem::Pub => {
            let text = read(manifest)?;
            let packages = yaml_list(&text, "workspace:");
            let members: Vec<&str> = packages.iter().map(String::as_str).collect();
            globbed(&members, set.ecosystem.manifest_name())
        }
        Ecosystem::Julia => {
            let project = table(manifest)?;
            let projects: Vec<&str> = project
                .get("workspace")?
                .get("projects")?
                .as_array()?
                .iter()
                .filter_map(toml::Value::as_str)
                .collect();
            Some(at(&dir, &projects, manifest))
        }
        Ecosystem::Cabal => {
            let project = read(manifest)?;
            let listed = project_packages(&project);
            let mut found = Vec::new();
            for package in &listed {
                let entry = package.trim_matches(',').trim_end_matches('/');
                let (member, file) = if name_matches(CABAL_FILES, entry) {
                    entry.rsplit_once('/').unwrap_or((".", entry))
                } else {
                    (entry, CABAL_FILES)
                };
                found.extend(globbed(&[member], file)?);
            }
            if listed.is_empty() {
                found = matching(&dir, ".", CABAL_FILES, &files)?;
            }
            Some(found)
        }
        Ecosystem::Bicep | Ecosystem::LuaRocks => matching(&dir, ".", file_name(manifest), &files),
        Ecosystem::Hex => {
            let project = read(manifest)?;
            let apps_path = keyword_value(&project, "apps_path")?
                .strip_prefix('"')?
                .split_once('"')?
                .0;
            let apps = keyword_value(&project, "apps").map_or_else(
                || dirs(&dx_path_core::join_relative(&dir, apps_path)?).ok(),
                atom_list,
            )?;
            let members: Vec<String> = apps
                .iter()
                .map(|app| format!("{apps_path}/{app}"))
                .collect();
            let listed: Vec<&str> = members.iter().map(String::as_str).collect();
            globbed(&listed, set.ecosystem.manifest_name())
        }
        Ecosystem::Ansible
        | Ecosystem::Bazel
        | Ecosystem::Cargo
        | Ecosystem::Composer
        | Ecosystem::Cpan
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Go
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Opam
        | Ecosystem::PowerShell
        | Ecosystem::Ruby
        | Ecosystem::SwiftPm
        | Ecosystem::Uv
        | Ecosystem::Zig => None,
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn at(dir: &str, members: &[&str], manifest: &str) -> Vec<String> {
    members
        .iter()
        .filter_map(|member| dx_path_core::join_relative(dir, &in_dir(member, file_name(manifest))))
        .collect()
}

fn matching(
    dir: &str,
    member: &str,
    pattern: &str,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Option<Vec<String>> {
    let folder = dx_path_core::join_relative(dir, member)?;
    let names = files(&folder).ok()?;
    Some(
        names
            .into_iter()
            .filter(|name| name_matches(pattern, name))
            .filter_map(|name| dx_path_core::join_relative(&folder, &name))
            .collect(),
    )
}

fn keyword_value<'text>(source: &'text str, key: &str) -> Option<&'text str> {
    let (at, _) = source.match_indices(&format!("{key}:")).find(|&(at, _)| {
        let before = source.get(..at).unwrap_or_default();
        let line = before.rsplit('\n').next().unwrap_or_default();
        !line.contains('#') && !before.ends_with(|ch: char| ch.is_alphanumeric() || ch == '_')
    })?;
    Some(source.get(at..)?.split_once(':')?.1.trim_start())
}

fn atom_list(value: &str) -> Option<Vec<String>> {
    let (items, _) = value.strip_prefix('[')?.split_once(']')?;
    items
        .trim_end_matches(|ch: char| ch == ',' || ch.is_whitespace())
        .split(',')
        .map(|item| item.trim().strip_prefix(':').map(str::to_owned))
        .collect()
}

fn pnpm_importers(lock: &str) -> Vec<&str> {
    lock.lines()
        .skip_while(|line| *line != "importers:")
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(' '))
        .filter_map(|line| {
            let key = line.strip_prefix("  ")?;
            if key.starts_with(' ') {
                return None;
            }
            let (name, _) = key.rsplit_once(':')?;
            Some(name.trim_matches('\''))
        })
        .collect()
}
