use crate::lock_files::{LockFiles, LockFilesError, UsedRepository, UsedSet, lock_files};
use alloc::collections::BTreeMap;
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{DependencySet, Registry, ResolvedTarget, Selectors, select};
use dx_audit::DEFAULT_SCOPE;
use dx_plan::resolve::exclude::{covered, load};
use dx_plan::resolve::{
    OfflineScope, QueryRunner, ResolveError, ResolvedScope, UsedRepositoriesError, resolve_offline,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockScopeError {
    #[error("cannot tell which lock files the scope uses: {error}")]
    Locks {
        error: Box<LockFilesError>,
        scopes: Vec<String>,
    },
    #[error("no target matches {}{}", scopes.join(" "), other_scopes(sets))]
    NoTarget {
        scopes: Vec<String>,
        sets: Vec<String>,
    },
    #[error("{error}{}", other_scopes(sets))]
    Scope {
        error: Box<ResolveError>,
        sets: Vec<String>,
    },
}

fn other_scopes(sets: &[String]) -> String {
    if sets.is_empty() {
        return format!("; use {DEFAULT_SCOPE} for the whole repository");
    }
    format!(
        "; use {DEFAULT_SCOPE} for the whole repository, or name a dependency set: {}",
        sets.join(", ")
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockScope<'registry> {
    pub empty_scopes: Vec<String>,
    pub excluded: Vec<String>,
    pub lockless: Vec<String>,
    pub names_sets: bool,
    pub selected: Vec<ResolvedTarget>,
    pub targets: Vec<String>,
    pub unlocked: Vec<UsedRepository>,
    pub unmapped: Vec<&'registry DependencySet>,
    pub unread: Vec<UsedRepository>,
    pub unused: Vec<&'registry DependencySet>,
    pub used: Vec<UsedSet<'registry>>,
}

#[inline]
pub fn lock_scope<'registry>(
    tree: &SourceTree,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &'registry Registry,
    selectors: Selectors<'registry>,
) -> Result<LockScope<'registry>, LockScopeError> {
    let Selectors {
        packages,
        scopes,
        mut sets,
    } = selectors;
    let names_sets = !sets.is_empty() || !packages.is_empty();
    if scopes.is_empty() {
        return Ok(LockScope {
            names_sets,
            selected: select(registry, &sets, packages),
            ..LockScope::default()
        });
    }
    let known = || registry.names().into_iter().map(str::to_owned).collect();
    let locks = |error: LockFilesError| LockScopeError::Locks {
        error: Box::new(error),
        scopes: scopes.clone(),
    };
    let OfflineScope {
        not_loaded,
        resolved,
    } = resolve_offline(&scopes, tree, runner, startup_options).map_err(|error| match error {
        UsedRepositoriesError::Query(problem)
            if !matches!(
                problem,
                ResolveError::Config(_) | ResolveError::QueryFailed { .. }
            ) =>
        {
            LockScopeError::Scope {
                error: Box::new(problem),
                sets: known(),
            }
        }
        UsedRepositoriesError::DownloadNeeded { ref excluded, .. } => {
            let needed = core::iter::once(DEFAULT_SCOPE.to_owned())
                .chain(excluded.iter().cloned())
                .collect();
            LockScopeError::Locks {
                error: Box::new(error.into()),
                scopes: needed,
            }
        }
        failure => locks(failure.into()),
    })?;
    if resolved
        .targets
        .iter()
        .any(|target| target == DEFAULT_SCOPE)
    {
        sets.extend(registry.names());
        return Ok(LockScope {
            names_sets,
            selected: select(registry, &sets, BTreeMap::new()),
            targets: core::iter::once(DEFAULT_SCOPE.to_owned())
                .chain(resolved.kept)
                .collect(),
            ..LockScope::default()
        });
    }
    let excludes = load(tree).map_err(|error| locks(LockFilesError::Mapping(error)))?;
    sets.extend(
        registry
            .sets
            .iter()
            .filter(|set| labels_in(&resolved, set).any(|label| covered(&excludes, &label)))
            .map(|set| set.name.as_str()),
    );
    let LockFiles {
        empty_scopes,
        locked_scopes,
        unlocked,
        mut unmapped,
        unread,
        used,
    } = lock_files(tree.root(), runner, startup_options, registry, &resolved).map_err(locks)?;
    let targets: Vec<String> = resolved
        .targets
        .iter()
        .filter(|target| !empty_scopes.contains(target))
        .cloned()
        .collect();
    if targets.is_empty() && sets.is_empty() && packages.is_empty() {
        return Err(LockScopeError::NoTarget {
            scopes: empty_scopes,
            sets: known(),
        });
    }
    sets.extend(used.iter().map(|found| found.set.name.as_str()));
    let is_chosen = |set: &DependencySet| {
        sets.contains(set.name.as_str()) || packages.contains_key(set.name.as_str())
    };
    unmapped.retain(|set| !is_chosen(set));
    let unused = registry
        .sets
        .iter()
        .filter(|set| !is_chosen(set) && !unmapped.contains(set))
        .filter(|set| labels_in(&resolved, set).next().is_some())
        .collect();
    let mut unchecked = resolved.excluded.clone();
    unchecked.extend(not_loaded);
    unchecked.retain(|folder| !covered(&resolved.kept, folder));
    unchecked.sort();
    unchecked.dedup();
    Ok(LockScope {
        empty_scopes,
        excluded: unchecked,
        lockless: targets
            .iter()
            .filter(|target| !locked_scopes.contains(target))
            .cloned()
            .collect(),
        names_sets,
        selected: select(registry, &sets, packages),
        targets,
        unlocked,
        unmapped,
        unread,
        unused,
        used,
    })
}

fn labels_in<'scope>(
    resolved: &'scope ResolvedScope,
    set: &'scope DependencySet,
) -> impl Iterator<Item = String> + 'scope {
    set.locks
        .iter()
        .chain(&set.manifests)
        .map(|file| {
            let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
            format!("//{folder}:{name}")
        })
        .filter(|label| covered(&resolved.targets, label))
}

#[cfg(test)]
#[path = "lock_scope_tests.rs"]
mod tests;
