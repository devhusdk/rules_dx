use super::RuleGraph;
use alloc::sync::Arc;
use dx_path::label::{Label, Repo};
use std::collections::{HashMap, HashSet};

fn users_in<'graph>(
    edges: &'graph HashMap<String, Vec<Arc<str>>>,
    rule: &str,
) -> impl Iterator<Item = &'graph Arc<str>> {
    edges.get(rule).into_iter().flatten()
}

impl RuleGraph {
    fn direct_users<'a>(&'a self, rules: &HashSet<&str>) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = rules
            .iter()
            .filter_map(|rule| self.users.get(*rule))
            .flatten()
            .map(|name| &**name)
            .collect();
        let mut users: HashSet<&str> = HashSet::new();
        while let Some(user) = pending.pop() {
            if users.insert(user) && self.is_kind(user, "alias") {
                pending.extend(
                    self.users
                        .get(user)
                        .into_iter()
                        .flatten()
                        .map(|name| &**name),
                );
            }
        }
        users
    }

    #[must_use]
    #[inline]
    pub fn main_repo_input_paths(&self) -> HashSet<String> {
        self.users
            .keys()
            .filter_map(|label| Label::parse(label))
            .filter(|label| label.repo == Repo::Local && !label.relative)
            .map(|label| label.file_path())
            .collect()
    }

    pub(crate) fn near_test_candidates(&self, owners: &[String]) -> Vec<String> {
        let owner_set: HashSet<&str> = owners.iter().map(String::as_str).collect();
        let packages: HashSet<&str> = owners
            .iter()
            .filter_map(|owner| owner.rsplit_once(':').map(|(package, _)| package))
            .collect();
        let mut near = self.direct_users(&owner_set);
        near.extend(owner_set.iter().copied());
        near.extend(self.inputs.keys().map(String::as_str).filter(|rule| {
            rule.rsplit_once(':')
                .is_some_and(|(package, _)| packages.contains(package))
        }));
        self.keep(near, |label| {
            !self.manual.contains(label) || owner_set.contains(label)
        })
    }

    fn carries_only_through_aspect(&self, rule: &str, input: &str) -> bool {
        self.aspect_only
            .get(rule)
            .is_some_and(|inputs| inputs.iter().any(|carried| &**carried == input))
    }

    pub(crate) fn file_owners(&self, labels: &[String]) -> Vec<String> {
        let mut owners: Vec<String> = Vec::new();
        for label in labels {
            let users = self.users.get(label).into_iter().flatten();
            let (fixtures, direct): (Vec<&str>, Vec<&str>) = users
                .map(|user| &**user)
                .partition(|user| self.carries_only_through_aspect(user, label));
            let chosen = if direct.is_empty() { fixtures } else { direct };
            owners.extend(chosen.into_iter().map(str::to_owned));
        }
        owners.sort();
        owners.dedup();
        owners
    }

    pub(crate) fn with_source_users(&self, mut owners: Vec<String>) -> Vec<String> {
        let mut pending: Vec<(&str, bool)> =
            owners.iter().map(|owner| (owner.as_str(), false)).collect();
        let mut seen: HashSet<(&str, bool)> = HashSet::new();
        while let Some((rule, compiles)) = pending.pop() {
            if !seen.insert((rule, compiles)) {
                continue;
            }
            pending.extend(users_in(&self.source_users, rule).map(|user| (&**user, true)));
            pending.extend(users_in(&self.upstream_users, rule).map(|user| (&**user, compiles)));
            pending.extend(
                users_in(&self.users, rule)
                    .filter(|user| self.is_kind(user, "alias"))
                    .map(|user| (&**user, compiles)),
            );
        }
        let reached: HashSet<&str> = seen
            .into_iter()
            .filter_map(|(rule, compiles)| compiles.then_some(rule))
            .collect();
        let found = self.keep(reached, |rule| {
            !self.manual.contains(rule) && !self.is_kind(rule, "alias")
        });
        owners.extend(found);
        owners.sort();
        owners.dedup();
        owners
    }

    pub(crate) fn bundling(&self, owners: &[String]) -> Vec<String> {
        let mut bundles: Vec<String> = owners
            .iter()
            .flat_map(|owner| {
                users_in(&self.upstream_users, owner)
                    .map(|wrapper| &**wrapper)
                    .chain([owner.as_str()])
            })
            .flat_map(|app| users_in(&self.app_users, app))
            .map(|bundle| (**bundle).to_owned())
            .collect();
        bundles.sort();
        bundles.dedup();
        bundles
    }

    pub(crate) fn without_forwarded(&self, mut owners: Vec<String>) -> Vec<String> {
        let upstreams_of = |owner: &String| self.upstreams.get(owner).into_iter().flatten();
        let gives_way =
            |owner: &String| self.manual.contains(owner) && !self.sets_min_os.contains(owner);
        let forwarded: HashSet<String> = owners
            .iter()
            .filter(|owner| !gives_way(owner))
            .flat_map(upstreams_of)
            .cloned()
            .collect();
        owners.retain(|owner| {
            !gives_way(owner)
                || !(forwarded.contains(owner)
                    || upstreams_of(owner).any(|upstream| forwarded.contains(upstream)))
        });
        owners
    }
}
