use super::RuleGraph;
use super::scope::{apparent_repo_matches, is_pattern, matches_scope};
use std::collections::HashSet;

impl RuleGraph {
    pub(crate) fn dependents_of_kind(
        &self,
        label: &str,
        kind: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let seeds = self.seeds_for(label);
        self.keep(self.reach(&seeds), |rule| {
            self.kinds.get(rule).is_some_and(|class| kind(class))
        })
    }

    pub(crate) fn wildcard_rules_of_kind(&self, kind: impl Fn(&str) -> bool) -> Vec<String> {
        let mut rules: Vec<String> = self
            .kinds
            .iter()
            .filter(|&(rule, class)| !self.manual.contains(rule) && kind(class))
            .map(|(rule, _)| rule.clone())
            .collect();
        rules.sort();
        rules
    }

    pub(crate) fn external_inputs(&self) -> impl Iterator<Item = &str> {
        self.users
            .keys()
            .map(String::as_str)
            .filter(|label| label.starts_with("@@"))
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

    pub(super) fn reach<'a>(&'a self, targets: &'a [String]) -> HashSet<&'a str> {
        let mut pending: Vec<&str> = Vec::new();
        let patterns: Vec<&str> = targets
            .iter()
            .map(String::as_str)
            .filter(|scope| is_pattern(scope))
            .collect();
        for scope in targets {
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
}
