use super::RuleGraph;
use super::scope::{Scopes, apparent_repo_matches, is_pattern, matches_scope};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain {
    pub origin: String,
    pub path: Vec<String>,
}

impl RuleGraph {
    #[must_use]
    #[inline]
    pub fn affected<'a>(&'a self, scopes: impl Into<Scopes<'a>>) -> Vec<String> {
        self.keep(self.reach(scopes.into()), |_| true)
    }

    #[must_use]
    #[inline]
    pub fn inputs_declared_by(&self, rule: &str) -> &[Arc<str>] {
        self.inputs.get(rule).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    #[inline]
    pub fn chains<'a>(
        &'a self,
        scopes: impl Into<Scopes<'a>>,
        wanted: &[String],
    ) -> BTreeMap<String, Chain> {
        let scopes = scopes.into();
        let mut roots: BTreeMap<&str, &str> = BTreeMap::new();
        for scope in scopes.targets() {
            let exact = self
                .users
                .get_key_value(scope.as_str())
                .map(|entry| entry.0)
                .or_else(|| {
                    self.inputs
                        .get_key_value(scope.as_str())
                        .map(|entry| entry.0)
                });
            if let Some(label) = exact {
                let _kept = roots.entry(label.as_str()).or_insert(scope.as_str());
            }
        }
        let patterns: Vec<&str> = scopes.patterns().collect();
        for rule in self.inputs.keys() {
            if let Some(pattern) = patterns.iter().find(|scope| matches_scope(scope, rule)) {
                let _kept = roots.entry(rule.as_str()).or_insert(pattern);
            }
        }
        let mut parents: HashMap<&str, Option<&str>> = HashMap::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        for label in roots.keys() {
            let _fresh = parents.insert(label, None);
            queue.push_back(label);
        }
        while let Some(label) = queue.pop_front() {
            let mut users: Vec<&str> = self
                .users
                .get(label)
                .map_or_else(Vec::new, |list| list.iter().map(|name| &**name).collect());
            users.sort_unstable();
            for user in users {
                if !parents.contains_key(user) {
                    let _fresh = parents.insert(user, Some(label));
                    queue.push_back(user);
                }
            }
        }
        let mut chains = BTreeMap::new();
        for target in wanted {
            if !parents.contains_key(target.as_str()) {
                continue;
            }
            let mut path = vec![target.clone()];
            let mut at = target.as_str();
            while let Some(Some(parent)) = parents.get(at) {
                path.push((*parent).to_owned());
                at = parent;
            }
            path.reverse();
            if let Some(origin) = roots.get(at) {
                let _first = chains.insert(
                    target.clone(),
                    Chain {
                        origin: (*origin).to_owned(),
                        path,
                    },
                );
            }
        }
        chains
    }

    pub(crate) fn dependents_of_kind(
        &self,
        label: &str,
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let seeds = self.seeds_for(label);
        self.keep(self.reach(Scopes::from(&seeds)), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    #[must_use]
    #[inline]
    pub fn deployments<'a>(&'a self, scopes: impl Into<Scopes<'a>>) -> Vec<String> {
        let mut rules = self.reached_of_kind(scopes, |kind| kind == "deployment");
        rules.retain(|rule| self.release.contains(rule));
        rules
    }

    pub(crate) fn external_inputs(&self) -> impl Iterator<Item = &str> {
        self.users
            .keys()
            .map(String::as_str)
            .filter(|label| label.starts_with("@@"))
    }

    pub(crate) fn external_labels(&self) -> impl Iterator<Item = &str> {
        self.users
            .keys()
            .map(String::as_str)
            .filter(|label| label.starts_with('@'))
    }

    pub(super) fn keep(
        &self,
        reached: HashSet<&str>,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut rules: Vec<String> = reached
            .into_iter()
            .filter(|label| self.inputs.contains_key(*label) && wanted(label))
            .map(str::to_owned)
            .collect();
        rules.sort();
        rules
    }

    pub(super) fn reach<'a>(&'a self, scopes: Scopes<'a>) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = Vec::new();
        let patterns: Vec<&str> = scopes.patterns().collect();
        for scope in scopes.targets() {
            if self.users.contains_key(scope.as_str()) {
                pending.push(scope);
            }
            if let Some((rule, _)) = self.inputs.get_key_value(scope.as_str()) {
                pending.push(rule);
            }
        }
        if !patterns.is_empty() {
            for rule in self.inputs.keys() {
                if patterns.iter().any(|scope| matches_scope(scope, rule)) {
                    pending.push(rule);
                }
            }
        }
        self.walk_users(pending)
    }

    fn reach_labels<'a>(&'a self, labels: &'a [String]) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = Vec::new();
        for label in labels {
            if self.users.contains_key(label.as_str()) {
                pending.push(label);
            }
            if let Some((rule, _)) = self.inputs.get_key_value(label.as_str()) {
                pending.push(rule);
            }
        }
        self.walk_users(pending)
    }

    fn walk_users<'a>(&'a self, mut pending: Vec<&'a str>) -> HashSet<&'a str> {
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(label) = pending.pop() {
            if !seen.insert(label) {
                continue;
            }
            if let Some(users) = self.users.get(label) {
                pending.extend(users.iter().map(|name| &**name));
            }
        }
        seen
    }

    pub(crate) fn reached_of_kind<'a>(
        &'a self,
        seeds: impl Into<Scopes<'a>>,
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.keep(self.reach(seeds.into()), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    pub(crate) fn reached_rules(&self, labels: &[String]) -> Vec<String> {
        self.keep(self.reach_labels(labels), |_| true)
    }

    pub(crate) fn reached_rules_of_kind(
        &self,
        labels: &[String],
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.keep(self.reach_labels(labels), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    pub(crate) fn readers_of(&self, settings: &[String]) -> Vec<String> {
        let seeds: Vec<String> = settings
            .iter()
            .flat_map(|setting| self.seeds_for(setting))
            .collect();
        self.keep(self.reach_labels(&seeds), |rule| !is_pattern(rule))
    }

    fn seeds_for(&self, label: &str) -> Vec<String> {
        if let Some(rest) = label
            .strip_prefix("@@//")
            .or_else(|| label.strip_prefix("@//"))
        {
            return vec![format!("//{rest}")];
        }
        if label.starts_with("//") || label.starts_with("@@") {
            return vec![label.to_owned()];
        }
        let Some((name, rest)) = label
            .strip_prefix('@')
            .and_then(|apparent| apparent.split_once("//"))
        else {
            return vec![label.to_owned()];
        };
        let mut seeds: Vec<String> = self
            .external_inputs()
            .filter(|input| {
                input
                    .strip_prefix("@@")
                    .and_then(|canonical| canonical.split_once("//"))
                    .is_some_and(|(repo, path)| path == rest && apparent_repo_matches(repo, name))
            })
            .map(str::to_owned)
            .collect();
        if seeds.is_empty() {
            seeds.push(label.to_owned());
        }
        seeds.sort();
        seeds
    }

    pub(crate) fn selects_any_rule(&self, scope: &str) -> bool {
        self.inputs.keys().any(|rule| matches_scope(scope, rule))
    }

    pub(crate) fn users_of<'a>(&'a self, owners: &'a [String]) -> HashSet<&'a str> {
        self.reach(owners.into())
    }
}
