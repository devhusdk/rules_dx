use crate::audit_locks::lock_texts_for_configured;
use crate::audit_uncovered::FoundFiles;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_adopt::dependency_sets::{DependencySet, Ecosystem, GO_CONFIG_REPOSITORY, ResolvedSet};
use dx_audit::locks::{GoBuild, GoBuilds, GoRequirements, go_requirements};
use dx_error::DxError;
use dx_exec_core::repo_definitions::{RepoDefinition, show_repos};
use dx_exec_core::repo_mapping::RepoMapping;
use dx_plan::resolve::{QueryRunner, ResolveError};
use std::path::Path;

pub(crate) fn read_go_builds<'registry>(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    sets: impl Iterator<Item = &'registry DependencySet>,
    found: &mut FoundFiles,
) -> BTreeMap<String, GoBuilds> {
    let show = |names: &[String]| show_repos(workspace, runner, startup_options, names);
    let mut mapping = None;
    let mut read = BTreeMap::new();
    for set in sets.filter(|set| set.ecosystem == Ecosystem::Go) {
        let Some(modules) = modules_of(workspace, set) else {
            continue;
        };
        if set.hub.imports.is_empty() {
            found.unchecked.add_go_set(&set.name);
            continue;
        }
        let builds = mapping
            .get_or_insert_with(|| RepoMapping::read(workspace, runner, startup_options))
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|mapping| {
                set.hub
                    .imports
                    .iter()
                    .find_map(|import| mapping.extension_prefix(import))
                    .map(|prefix| builds_in(prefix, &modules, show))
                    .transpose()
            });
        match builds {
            Ok(Some(builds)) => {
                let own: BTreeSet<&String> = modules.iter().map(|file| &file.module).collect();
                for module in modules.iter().flat_map(|file| &file.required) {
                    if !builds.contains_key(module) && !own.contains(module) {
                        found.unchecked.add_go_module(module, &set.name);
                    }
                }
                let _earlier = read.insert(set.name.clone(), builds);
            }
            Ok(None) => found.unchecked.add_go_set(&set.name),
            Err(error) => found
                .broken
                .push(DxError::failure(error.to_string()).with_context(format!(
                    "cannot tell which Go versions Bazel builds for {}",
                    set.name
                ))),
        }
    }
    read
}

fn modules_of(workspace: &Path, set: &DependencySet) -> Option<Vec<GoRequirements>> {
    lock_texts_for_configured(workspace, &ResolvedSet::of(set))
        .ok()?
        .iter()
        .map(|entry| go_requirements(&entry.1).ok())
        .collect()
}

fn builds_in(
    prefix: &str,
    modules: &[GoRequirements],
    show: impl Fn(&[String]) -> Result<Vec<RepoDefinition>, ResolveError>,
) -> Result<GoBuilds, ResolveError> {
    let required: BTreeSet<&str> = modules
        .iter()
        .flat_map(|file| &file.required)
        .map(String::as_str)
        .collect();
    let config = show(&[format!("{prefix}{GO_CONFIG_REPOSITORY}")])?;
    let (names, paths): (Vec<String>, Vec<&str>) = config
        .iter()
        .flat_map(|definition| definition.entries("importpaths"))
        .filter(|&(_repo, path)| required.contains(path))
        .map(|(repo, path)| (format!("{prefix}{repo}"), path))
        .unzip();
    Ok(show(&names)?
        .iter()
        .zip(paths)
        .filter_map(|(definition, path)| Some((path.to_owned(), build_of(definition, path)?)))
        .collect())
}

fn build_of(definition: &RepoDefinition, path: &str) -> Option<GoBuild> {
    if let Some(directory) = definition.text("local_path") {
        return Some(GoBuild::Directory(directory.to_owned()));
    }
    if let Some(version) = definition.text("version") {
        return Some(GoBuild::Module {
            module: definition.text("replace").unwrap_or(path).to_owned(),
            version: version.to_owned(),
        });
    }
    definition
        .texts("urls")
        .next()
        .map(|url| GoBuild::Url(url.to_owned()))
}
