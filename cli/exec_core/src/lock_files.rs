use crate::repo_mapping::RepoMapping;
use core::cell::OnceCell;
use dx_adopt::dependency_sets::{
    DependencySet, DependencySetsError, Ecosystem, HubRepositories, Registry, RepoHub,
    is_go_config_repository, is_lock_repository, lock_extension_imports,
};
use dx_module_bazel::RepoImport;
use dx_path::label::{Label, Repo};
use dx_plan::resolve::{
    QueryRunner, ResolveError, ResolvedScope, UsedRepositoriesError, Visit, used_repositories,
};
use std::path::Path;

const PACKAGE_SEPARATORS: [&str; 2] = ["__", "."];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LockFilesError {
    #[error(transparent)]
    Graph(#[from] UsedRepositoriesError),
    #[error(transparent)]
    Mapping(#[from] ResolveError),
    #[error(transparent)]
    Sets(#[from] DependencySetsError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedSet<'registry> {
    pub set: &'registry DependencySet,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedRepository {
    pub repository: String,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockFiles<'registry> {
    pub empty_scopes: Vec<String>,
    pub locked_scopes: Vec<String>,
    pub unlocked: Vec<UsedRepository>,
    pub unmapped: Vec<&'registry DependencySet>,
    pub unread: Vec<UsedRepository>,
    pub used: Vec<UsedSet<'registry>>,
}

#[inline]
pub fn lock_files<'registry>(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &'registry Registry,
    scope: &ResolvedScope,
) -> Result<LockFiles<'registry>, LockFilesError> {
    let mapping = RepoMapping::read(workspace, runner, startup_options)?;
    let known = lock_extension_imports(workspace)?;
    let owners: Vec<Owner<'_>> = registry.sets.iter().map(Owner::of).collect();
    let visit = |user: &str, repository: &str| {
        let Ok(canonical) = canonical_name(&mapping, repository) else {
            return Visit::Stop;
        };
        if is_go_config_repository(canonical) {
            return Visit::Pass;
        }
        let from = canonical_name(&mapping, user).ok();
        let mut is_beside_a_lock = false;
        let mut is_inside = false;
        for owner in &owners {
            match owner.claim(workspace, &mapping, canonical) {
                Ok(Claim::Beside) => is_beside_a_lock = true,
                Ok(Claim::Holds(_)) if owner.set.ecosystem == Ecosystem::Go => {
                    return Visit::LockedRecord;
                }
                Ok(Claim::Holds(_)) => return Visit::Locked,
                Ok(Claim::Inside) => {
                    is_inside |= from.is_some_and(|name| owner.repo(&mapping, name).is_some());
                }
                Err(_) => return Visit::Stop,
                Ok(Claim::Unrelated) => {}
            }
        }
        if is_beside_a_lock {
            Visit::Record
        } else if is_inside {
            Visit::Inside
        } else if is_lock_repository(canonical)
            || name_in_extension(&mapping, &known, canonical).is_some()
        {
            Visit::Stop
        } else {
            Visit::Pass
        }
    };
    let repositories = used_repositories(workspace, runner, startup_options, scope, &visit)?;
    let mut proofs: Vec<Option<String>> = vec![None; registry.sets.len()];
    let mut unlocked = Vec::new();
    for (repository, target) in repositories.found {
        let canonical = canonical_name(&mapping, &repository)?;
        let claims = owners
            .iter()
            .map(|owner| owner.claim(workspace, &mapping, canonical))
            .collect::<Result<Vec<Claim>, DependencySetsError>>()?;
        let Some(longest) = claims.iter().filter_map(|claim| claim.length()).max() else {
            unlocked.push(UsedRepository { repository, target });
            continue;
        };
        for (proof, claim) in proofs.iter_mut().zip(&claims) {
            if claim.length() == Some(longest)
                && proof.as_ref().is_none_or(|earlier| target < *earlier)
            {
                *proof = Some(target.clone());
            }
        }
    }
    Ok(LockFiles {
        empty_scopes: repositories.empty_scopes,
        locked_scopes: repositories.locked_scopes,
        unlocked,
        unmapped: registry
            .sets
            .iter()
            .filter(|set| !is_mapped(&mapping, &set.hub))
            .collect(),
        unread: repositories
            .unread
            .into_iter()
            .map(|(repository, target)| UsedRepository { repository, target })
            .collect(),
        used: registry
            .sets
            .iter()
            .zip(proofs)
            .filter_map(|(set, proof)| {
                Some(UsedSet {
                    set,
                    target: proof?,
                })
            })
            .collect(),
    })
}

#[derive(Clone, Copy)]
pub(crate) enum Claim {
    Beside,
    Holds(usize),
    Inside,
    Unrelated,
}

impl Claim {
    pub(crate) const fn length(self) -> Option<usize> {
        match self {
            Self::Holds(length) => Some(length),
            Self::Beside | Self::Inside | Self::Unrelated => None,
        }
    }
}

pub(crate) struct Owner<'registry> {
    repositories: OnceCell<Result<HubRepositories, DependencySetsError>>,
    pub(crate) set: &'registry DependencySet,
}

impl<'registry> Owner<'registry> {
    pub(crate) const fn of(set: &'registry DependencySet) -> Self {
        Self {
            repositories: OnceCell::new(),
            set,
        }
    }

    fn repo<'name>(
        &'name self,
        mapping: &RepoMapping,
        canonical: &'name str,
    ) -> Option<&'name str> {
        name_in_extension(mapping, &self.set.hub.imports, canonical)
    }

    pub(crate) fn claim(
        &self,
        workspace: &Path,
        mapping: &RepoMapping,
        canonical: &str,
    ) -> Result<Claim, DependencySetsError> {
        let Some(repo) = self.repo(mapping, canonical) else {
            return Ok(Claim::Unrelated);
        };
        let repositories = self
            .repositories
            .get_or_init(|| HubRepositories::read(workspace, self.set))
            .as_ref()
            .map_err(Clone::clone)?;
        Ok(if repositories.holds(repo) {
            match_length(&self.set.hub, repo).map_or(Claim::Inside, Claim::Holds)
        } else {
            Claim::Beside
        })
    }
}

pub(crate) fn canonical_name<'name>(
    mapping: &'name RepoMapping,
    repository: &'name str,
) -> Result<&'name str, ResolveError> {
    match Label::parse(repository).map(|label| label.repo) {
        Some(Repo::Canonical(name)) => Ok(name),
        Some(Repo::Apparent(name)) => mapping
            .canonical(name)
            .ok_or_else(|| RepoMapping::unreadable(format!("no entry for {repository}"))),
        Some(Repo::Local) | None => Err(RepoMapping::unreadable(format!(
            "{repository} is not a repository"
        ))),
    }
}

fn extension_prefix<'name>(canonical: &'name str, repo: &str) -> Option<&'name str> {
    canonical
        .strip_suffix(repo)
        .filter(|prefix| prefix.ends_with('+'))
}

fn name_in_extension<'name>(
    mapping: &RepoMapping,
    imports: &'name [RepoImport],
    canonical: &'name str,
) -> Option<&'name str> {
    imports.iter().find_map(|import| {
        let imported = mapping.canonical(&import.alias)?;
        if imported == canonical {
            return Some(import.repo.as_str());
        }
        canonical.strip_prefix(extension_prefix(imported, &import.repo)?)
    })
}

#[must_use]
#[inline]
pub fn match_length(hub: &RepoHub, repo: &str) -> Option<usize> {
    let Some(name) = hub.name.as_deref() else {
        return Some(0);
    };
    let rest = repo.strip_prefix(name)?;
    let belongs = rest.is_empty()
        || PACKAGE_SEPARATORS
            .iter()
            .any(|separator| rest.starts_with(separator));
    belongs.then_some(name.len())
}

fn is_mapped(mapping: &RepoMapping, hub: &RepoHub) -> bool {
    hub.imports.iter().any(|import| {
        mapping.canonical(&import.alias).is_some_and(|canonical| {
            extension_prefix(canonical, &import.repo).is_some()
                || hub.name.as_deref() == Some(import.repo.as_str())
        })
    })
}

#[cfg(test)]
#[path = "lock_files_tests.rs"]
mod tests;
