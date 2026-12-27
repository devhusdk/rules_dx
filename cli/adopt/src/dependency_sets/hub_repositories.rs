use super::discovery::go_set_name;
use super::file_checks::read_failed;
use super::hubs::load_modules;
use super::types::{DependencySet, DependencySetsError};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location};
use dx_module_bazel::{ModuleError, ModuleFile};
use std::fs;
use std::path::Path;

const NPM_LINKS: &str = "__links";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HubRepositories {
    AllBut(BTreeSet<String>),
    Only(BTreeSet<String>),
}

impl HubRepositories {
    #[inline]
    pub fn read(workspace: &Path, set: &DependencySet) -> Result<Self, DependencySetsError> {
        if set.ecosystem == Ecosystem::Go {
            go_repositories(workspace, set).map(Self::Only)
        } else if set.ecosystem == Ecosystem::Npm {
            npm_imports(workspace).map(Self::AllBut)
        } else {
            Ok(Self::AllBut(BTreeSet::new()))
        }
    }

    #[must_use]
    #[inline]
    pub fn holds(&self, repo: &str) -> bool {
        match self {
            Self::AllBut(repos) => !repos.contains(repo),
            Self::Only(repos) => repos.contains(repo),
        }
    }
}

fn refused(detail: DxError) -> DependencySetsError {
    DependencySetsError::Module { detail }
}

fn unreadable(error: &ModuleError) -> DependencySetsError {
    refused(DxError::failure(error.to_string()))
}

fn npm_imports(workspace: &Path) -> Result<BTreeSet<String>, DependencySetsError> {
    let mut found = BTreeSet::new();
    for module in load_modules(workspace, &refused)? {
        for name in module.npm_imports().map_err(|error| unreadable(&error))? {
            found.extend([name.to_owned(), format!("{name}{NPM_LINKS}")]);
        }
    }
    Ok(found)
}

fn go_repositories(
    workspace: &Path,
    set: &DependencySet,
) -> Result<BTreeSet<String>, DependencySetsError> {
    let modules = load_modules(workspace, &refused)?;
    let names: BTreeMap<&str, &str> = of_modules(&modules, ModuleFile::go_deps_repo_names)?
        .into_iter()
        .filter(|entry| go_set_name(entry.isolated) == set.name)
        .map(|entry| (entry.path, entry.name))
        .collect();
    let mut found = BTreeSet::new();
    for manifest in &set.manifests {
        let text = fs::read_to_string(workspace.join(manifest)).map_err(read_failed(manifest))?;
        let file = dx_gomod::parse_mod(&text).map_err(|error| {
            refused(DxError::failure(error).with_location(Some(Location::new(manifest))))
        })?;
        found.extend(file.require.iter().map(|entry| {
            names.get(entry.module.as_str()).map_or_else(
                || dx_gomod::repository_name(&entry.module),
                |name| (*name).to_owned(),
            )
        }));
    }
    Ok(found)
}

fn of_modules<'file, Item>(
    modules: &'file [ModuleFile],
    read: impl Fn(&'file ModuleFile) -> Result<Vec<Item>, ModuleError>,
) -> Result<Vec<Item>, DependencySetsError> {
    let mut found = Vec::new();
    for module in modules {
        found.extend(read(module).map_err(|error| unreadable(&error))?);
    }
    Ok(found)
}
