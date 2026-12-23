use super::discovery::{file_names, member_dirs, subdirs};
use super::file_checks::in_dir;
use super::layouts::project_packages;
use super::npm::yaml_list;
use super::types::{DependencySet, Registry};
use dx_ecosystems::{Ecosystem, name_matches};
use std::fs;
use std::io;
use std::path::Path;

const CABAL_FILES: &str = "*.cabal";

#[must_use]
#[inline]
pub fn locked_members(workspace: &Path, registry: &Registry) -> Vec<String> {
    registry
        .sets
        .iter()
        .filter_map(|set| members_of(workspace, set))
        .flatten()
        .collect()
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
        Ecosystem::Uv => {
            let lock = table(set.locks.first()?)?;
            let sources: Vec<&str> = lock
                .get("package")?
                .as_array()?
                .iter()
                .filter_map(|package| {
                    let source = package.get("source")?;
                    ["editable", "virtual", "directory"]
                        .into_iter()
                        .find_map(|kind| source.get(kind)?.as_str())
                })
                .collect();
            Some(at(&dir, &sources, manifest))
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
                let (member, file) = if entry.ends_with(".cabal") {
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
        Ecosystem::Ansible
        | Ecosystem::Bazel
        | Ecosystem::Cargo
        | Ecosystem::Composer
        | Ecosystem::Cpan
        | Ecosystem::Dub
        | Ecosystem::Fpm
        | Ecosystem::Go
        | Ecosystem::Hex
        | Ecosystem::Maven
        | Ecosystem::Nuget
        | Ecosystem::Opam
        | Ecosystem::PowerShell
        | Ecosystem::Ruby
        | Ecosystem::SwiftPm
        | Ecosystem::Zig => None,
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn at(dir: &str, members: &[&str], manifest: &str) -> Vec<String> {
    members
        .iter()
        .filter_map(|member| {
            dx_path_core::join_relative(dir, &in_dir(member, file_name(manifest)))
        })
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
