use super::discovery::{file_names, matching, member_dirs, subdirs};
use super::file_checks::{in_dir, read_failed, toml_table};
use super::npm::yaml_list;
use super::types::{DependencySet, DependencySetsError};
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::{Ecosystem, name_matches};
use dx_lockfiles::cabal::project_packages;
use dx_lockfiles::{Error, pnpm, uv};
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
    set.manifests.first().map_or_else(
        || Ok(Vec::new()),
        |manifest| members_of(workspace, set, manifest),
    )
}

fn read(workspace: &Path, rel: &str) -> Result<Option<String>, DependencySetsError> {
    if_exists(fs::read_to_string(workspace.join(rel))).map_err(read_failed(rel))
}

fn read_lock<'set>(
    workspace: &Path,
    set: &'set DependencySet,
) -> Result<Option<(&'set str, String)>, DependencySetsError> {
    let Some(rel) = set.locks.first() else {
        return Ok(None);
    };
    Ok(read(workspace, rel)?.map(|text| (rel.as_str(), text)))
}

fn unparsed(rel: &str) -> impl Fn(Error) -> DependencySetsError {
    move |error| DependencySetsError::InvalidToml {
        detail: error.to_string(),
        line: error.line(),
        rel: rel.to_owned(),
    }
}

#[inline]
pub fn cabal_manifests(
    workspace: &Path,
    manifest: &str,
) -> Result<Vec<String>, DependencySetsError> {
    let Some(text) = read(workspace, manifest)? else {
        return Ok(Vec::new());
    };
    let dir = manifest.rsplit_once('/').map_or("", |(dir, _)| dir);
    let dirs = subdirs(workspace);
    let files = file_names(workspace);
    let listed = project_packages(&text);
    if listed.is_empty() {
        return matching_in(dir, ".", CABAL_FILES, &files);
    }
    let mut found = Vec::new();
    for package in listed.iter().filter(|package| !package.contains("://")) {
        let entry = package.trim_end_matches('/');
        let (member, file) = if name_matches(CABAL_FILES, entry) {
            entry.rsplit_once('/').unwrap_or((".", entry))
        } else {
            (entry, CABAL_FILES)
        };
        for rel in member_dirs(manifest, dir, member, &dirs)? {
            found.extend(matching_in(dir, &rel, file, &files)?);
        }
    }
    Ok(found)
}

fn members_of(
    workspace: &Path,
    set: &DependencySet,
    manifest: &str,
) -> Result<Vec<String>, DependencySetsError> {
    let dir = set.dir();
    let dirs = subdirs(workspace);
    let files = file_names(workspace);
    let globbed = |members: &[&str], file: &str| {
        let mut found = Vec::new();
        for member in members {
            for rel in member_dirs(manifest, &dir, member, &dirs)? {
                found.extend(matching_in(&dir, &rel, file, &files)?);
            }
        }
        Ok(found)
    };
    match set.ecosystem {
        Ecosystem::Uv => {
            let Some((rel, text)) = read_lock(workspace, set)? else {
                return Ok(Vec::new());
            };
            let lock = uv::lock(&text).map_err(unparsed(rel))?;
            let sources: Vec<&str> = lock
                .packages
                .iter()
                .filter_map(|package| package.source.source_tree())
                .collect();
            Ok(at(&dir, &sources, manifest))
        }
        Ecosystem::Npm => {
            let Some((rel, text)) = read_lock(workspace, set)? else {
                return Ok(Vec::new());
            };
            let lock = pnpm::lock(&text)
                .map_err(unparsed(rel))?
                .unwrap_or_default();
            let importers: Vec<&str> = lock.importers.keys().map(String::as_str).collect();
            Ok(at(&dir, &importers, manifest))
        }
        Ecosystem::Pub => {
            let Some(text) = read(workspace, manifest)? else {
                return Ok(Vec::new());
            };
            let packages = yaml_list(manifest, &text, "workspace")?;
            let members: Vec<&str> = packages.iter().map(String::as_str).collect();
            globbed(&members, set.ecosystem.manifest_name())
        }
        Ecosystem::Julia => {
            let Some(text) = read(workspace, manifest)? else {
                return Ok(Vec::new());
            };
            let project = toml_table(manifest, &text)?;
            let projects: Vec<&str> = project
                .get("workspace")
                .and_then(|table| table.get("projects")?.as_array())
                .into_iter()
                .flatten()
                .filter_map(toml::Value::as_str)
                .collect();
            Ok(at(&dir, &projects, manifest))
        }
        Ecosystem::Cabal => cabal_manifests(workspace, manifest),
        Ecosystem::Hex => {
            let Some(text) = read(workspace, manifest)? else {
                return Ok(Vec::new());
            };
            let Some((apps_path, folder)) = apps_folder(&dir, &text) else {
                return Ok(Vec::new());
            };
            let apps = match keyword_value(&text, "apps") {
                Some(value) => atom_list(value).unwrap_or_default(),
                None => dirs(&folder).map_err(read_failed(&folder))?,
            };
            let members: Vec<String> = apps
                .iter()
                .map(|app| format!("{apps_path}/{app}"))
                .collect();
            let listed: Vec<&str> = members.iter().map(String::as_str).collect();
            globbed(&listed, set.ecosystem.manifest_name())
        }
        Ecosystem::Ansible
        | Ecosystem::Apt
        | Ecosystem::Bazel
        | Ecosystem::Bicep
        | Ecosystem::Terraform
        | Ecosystem::Cargo
        | Ecosystem::Composer
        | Ecosystem::Cpan
        | Ecosystem::Deno
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Go
        | Ecosystem::LuaRocks
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Opam
        | Ecosystem::PowerShell
        | Ecosystem::Ruby
        | Ecosystem::SwiftPm
        | Ecosystem::Zig => Ok(Vec::new()),
    }
}

fn apps_folder<'text>(dir: &str, project: &'text str) -> Option<(&'text str, String)> {
    let (apps_path, _) = keyword_value(project, "apps_path")?
        .strip_prefix('"')?
        .split_once('"')?;
    Some((apps_path, dx_path_core::join_relative(dir, apps_path)?))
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

fn matching_in(
    dir: &str,
    member: &str,
    pattern: &str,
    files: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> Result<Vec<String>, DependencySetsError> {
    match dx_path_core::join_relative(dir, member).as_deref() {
        None => Ok(Vec::new()),
        Some("") => matching(".", pattern, files),
        Some(folder) => matching(folder, pattern, files),
    }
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
