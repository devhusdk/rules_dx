use super::scope::Scopes;
use super::{FORWARDING_KINDS, RuleGraph};
use dx_path::label::{Label, Repo};
use std::collections::HashSet;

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

    pub(crate) fn inputs_of(&self, rules: &[String]) -> HashSet<&str> {
        rules
            .iter()
            .filter_map(|rule| self.inputs.get(rule))
            .flatten()
            .map(|name| &**name)
            .collect()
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

    #[must_use]
    #[inline]
    pub fn own_sources<'a>(&self, scopes: impl Into<Scopes<'a>>) -> Vec<String> {
        self.keep(self.owned(scopes.into()), |rule| {
            !self.manual.contains(rule)
        })
    }

    #[must_use]
    #[inline]
    pub fn own_sources_and_direct_users<'a>(&self, scopes: impl Into<Scopes<'a>>) -> Vec<String> {
        let mut reached = self.owned(scopes.into());
        reached.extend(self.direct_users(&reached));
        self.keep(reached, |rule| !self.manual.contains(rule))
    }

    fn owned(&self, scopes: Scopes<'_>) -> HashSet<&str> {
        let mut pending: Vec<&str> = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| scopes.contains(rule))
            .collect();
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(rule) = pending.pop() {
            if !seen.insert(rule) {
                continue;
            }
            if let Some(readers) = self.source_readers.get(rule) {
                pending.extend(readers.iter().map(String::as_str));
            }
            let forwards = FORWARDING_KINDS.iter().any(|kind| self.is_kind(rule, kind));
            pending.extend(
                self.users
                    .get(rule)
                    .into_iter()
                    .flatten()
                    .map(|name| &**name)
                    .filter(|user| forwards || self.is_kind(user, "alias")),
            );
        }
        seen
    }

    pub(crate) fn owners_of(&self, labels: &[String]) -> Vec<String> {
        let mut owners: Vec<String> = labels
            .iter()
            .filter_map(|label| self.users.get(label))
            .flatten()
            .map(ToString::to_string)
            .collect();
        owners.sort();
        owners.dedup();
        owners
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
}
