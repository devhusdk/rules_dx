use crate::lock_files::{LockFilesError, Owner, canonical_name};
use crate::repo_mapping::RepoMapping;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use dx_adopt::dependency_sets::{DependencySet, DependencySetsError, Ecosystem, Registry};
use dx_path::label::{Label, Repo};
use dx_plan::resolve::{LinkedRule, QueryRunner, linked_rules};
use std::collections::{HashMap, HashSet};
use std::path::Path;

type Users<'graph> = BTreeMap<&'graph str, &'graph str>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixedSets {
    pub ecosystem: Ecosystem,
    pub program: String,
    pub users: BTreeMap<String, String>,
}

impl fmt::Display for MixedSets {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} uses packages from more than one {} dependency set",
            self.program,
            self.ecosystem.name()
        )?;
        for (index, (set, target)) in self.users.iter().enumerate() {
            let separator = if index == 0 { ": " } else { ", " };
            write!(f, "{separator}{set} in {target}")?;
        }
        Ok(())
    }
}

#[inline]
pub fn mixed_sets(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    registry: &Registry,
) -> Result<Vec<MixedSets>, LockFilesError> {
    let owners: Vec<Owner<'_>> = registry
        .sets
        .iter()
        .filter(|set| {
            registry
                .sets
                .iter()
                .any(|other| other.ecosystem == set.ecosystem && other.name != set.name)
        })
        .map(Owner::of)
        .collect();
    if owners.is_empty() {
        return Ok(Vec::new());
    }
    let mapping = RepoMapping::read(workspace, runner, startup_options)?;
    let rules = linked_rules(workspace, runner, startup_options)?;
    let mut sets = HashMap::new();
    for repo in rules
        .iter()
        .flat_map(|rule| &rule.links)
        .filter_map(|link| Label::parse(link))
        .map(|label| label.repo)
        .filter(|repo| *repo != Repo::Local)
        .collect::<BTreeSet<Repo<'_>>>()
    {
        if let Some(set) = set_of(workspace, &mapping, &owners, repo)? {
            let _new = sets.insert(repo, set);
        }
    }
    let links = Links::over(&rules, sets);
    let mut found: BTreeMap<(Ecosystem, Users<'_>), &str> = BTreeMap::new();
    for program in rules.iter().filter(|rule| rule.is_program()) {
        for (ecosystem, users) in links.users(program) {
            if users.len() > 1 {
                let first = found.entry((ecosystem, users)).or_insert(&program.name);
                *first = (*first).min(&program.name);
            }
        }
    }
    Ok(found
        .into_iter()
        .map(|((ecosystem, users), program)| MixedSets {
            ecosystem,
            program: program.to_owned(),
            users: users
                .into_iter()
                .map(|(set, target)| (set.to_owned(), target.to_owned()))
                .collect(),
        })
        .collect())
}

fn set_of<'registry>(
    workspace: &Path,
    mapping: &RepoMapping,
    owners: &[Owner<'registry>],
    repo: Repo<'_>,
) -> Result<Option<&'registry DependencySet>, LockFilesError> {
    let repository = repo.to_string();
    let canonical = canonical_name(mapping, &repository)?;
    let claims = owners
        .iter()
        .map(|owner| {
            let claim = owner.claim(workspace, mapping, canonical)?;
            Ok(claim.length().map(|length| (length, owner.set)))
        })
        .collect::<Result<Vec<_>, DependencySetsError>>()?;
    Ok(claims
        .into_iter()
        .flatten()
        .max_by_key(|claim| claim.0)
        .map(|claim| claim.1))
}

struct Links<'graph> {
    rules: HashMap<&'graph str, &'graph LinkedRule>,
    sets: HashMap<Repo<'graph>, &'graph DependencySet>,
}

impl<'graph> Links<'graph> {
    fn over(
        rules: &'graph [LinkedRule],
        sets: HashMap<Repo<'graph>, &'graph DependencySet>,
    ) -> Self {
        Self {
            rules: rules
                .iter()
                .flat_map(|rule| {
                    rule.outputs
                        .iter()
                        .chain([&rule.name])
                        .map(move |label| (label.as_str(), rule))
                })
                .collect(),
            sets,
        }
    }

    fn users(&self, program: &'graph LinkedRule) -> BTreeMap<Ecosystem, Users<'graph>> {
        let mut users: BTreeMap<Ecosystem, Users<'graph>> = BTreeMap::new();
        let mut seen: HashSet<&str> = HashSet::from([program.name.as_str()]);
        let mut open = vec![program];
        while let Some(rule) = open.pop() {
            for link in &rule.links {
                if let Some(next) = self.rules.get(link.as_str()) {
                    if seen.insert(&next.name) {
                        open.push(next);
                    }
                    continue;
                }
                let set = Label::parse(link).and_then(|label| self.sets.get(&label.repo));
                if let Some(found) = set {
                    let user = users
                        .entry(found.ecosystem)
                        .or_default()
                        .entry(&found.name)
                        .or_insert(&rule.name);
                    *user = (*user).min(&rule.name);
                }
            }
        }
        users
    }
}

#[cfg(test)]
#[path = "mixed_sets_tests.rs"]
mod tests;
