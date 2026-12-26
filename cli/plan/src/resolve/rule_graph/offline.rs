use super::RuleGraph;
use super::direct_inputs::{Load, UsedRepositoriesError};
use super::probe::Probe;
use crate::resolve::classify::FileScope;
use crate::resolve::entry::expand_files;
use crate::resolve::{
    QueryResult, QueryRunner, ResolveError, ResolvedScope, exclude, no_owner_error,
};
use alloc::collections::BTreeSet;
use core::{iter, slice};
use dx_adopt::SourceTree;
use dx_path::label::Label;
use dx_process::{Scope, SettinglessVerb};
use std::io;
use std::path::Path;

pub(crate) const OFFLINE_FLAG: &str = "--repository_disable_download";

struct OfflineQuery<'runner> {
    inner: &'runner dyn QueryRunner,
}

impl QueryRunner for OfflineQuery<'_> {
    fn inner(&self) -> Option<&dyn QueryRunner> {
        Some(self.inner)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let verb = SettinglessVerb::Query.name();
        let mut offline = argv.to_vec();
        if let Some(at) = argv.iter().position(|arg| arg == verb) {
            offline.insert(at.saturating_add(1), OFFLINE_FLAG.to_owned());
        }
        self.inner.run_query(&offline, cwd)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineScope {
    pub not_loaded: Vec<String>,
    pub resolved: ResolvedScope,
}

#[inline]
pub fn resolve_offline(
    scopes: &[String],
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<OfflineScope, UsedRepositoriesError> {
    let excludes = exclude::load(tree)?;
    let mut not_loaded = Vec::new();
    let resolved = expand_files(scopes, tree.root(), |files| {
        let probe = Probe {
            runner: &OfflineQuery { inner: runner },
            startup_options,
            workspace: tree.root(),
        };
        let mut graph = RuleGraph::load_main(probe.workspace, probe.runner, startup_options)?;
        let (owners, folders) = every_owner(files, &mut graph, excludes.clone(), &probe)?;
        not_loaded = folders;
        Ok::<_, UsedRepositoriesError>(graph.without_forwarded(owners))
    })?;
    let named = resolved.targets.clone();
    Ok(OfflineScope {
        not_loaded,
        resolved: exclude::apply(resolved, &excludes, &named)?,
    })
}

fn every_owner(
    files: &[FileScope],
    graph: &mut RuleGraph,
    excludes: Vec<String>,
    probe: &Probe<'_>,
) -> Result<(Vec<String>, Vec<String>), UsedRepositoriesError> {
    let labels: Vec<String> = files.iter().map(|file| file.label.clone()).collect();
    let scope = ResolvedScope {
        excluded: excludes,
        scope: Scope::Repository,
        targets: iter::once("//...".to_owned())
            .chain(labels.iter().cloned())
            .collect(),
        kept: labels,
    };
    let mut load = None;
    let mut not_loaded = Vec::new();
    if let Some(unloaded) = graph.unloaded.take() {
        let failure = ResolveError::query(&unloaded.expression, unloaded.failure);
        let partial = Load::of_scope(Some(unloaded.errors), failure.clone(), &scope, probe)?;
        not_loaded = partial.excluded_folders();
        if not_loaded.is_empty() {
            return Err(failure.into());
        }
        load = Some(partial);
    }
    let is_loaded = |owner: &String| {
        !load.as_ref().is_some_and(|partial| {
            Label::parse(owner).is_some_and(|label| partial.is_broken(label.package))
        })
    };
    let mut owners = BTreeSet::new();
    let mut missing = Vec::new();
    for file in files {
        let mut found = graph.file_owners(slice::from_ref(&file.label));
        found.retain(is_loaded);
        if found.is_empty() {
            missing.push(file.clone());
        }
        owners.extend(found);
    }
    if missing.is_empty() {
        return Ok((owners.into_iter().collect(), not_loaded));
    }
    if let Some(partial) = load {
        partial.check_packages(|_| true)?;
    }
    Err(no_owner_error(&missing).into())
}

#[cfg(test)]
#[path = "offline_tests.rs"]
mod tests;
