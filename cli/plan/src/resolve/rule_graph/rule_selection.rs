use super::scope::{is_pattern, local_label, matches_scope};
use super::{RuleDigests, RuleGraph, UNCHECKED_KINDS};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::label::{Label, Repo};
use std::collections::HashSet;

impl RuleGraph {
    #[must_use]
    #[inline]
    pub fn buildable(&self, mut rules: Vec<String>, requested: &[String]) -> Vec<String> {
        rules.retain(|rule| {
            !self.manual.contains(rule)
                || self.opt_in.contains(rule)
                || requested.iter().any(|label| label == rule)
        });
        rules
    }

    #[must_use]
    #[inline]
    pub fn checked(&self, mut rules: Vec<String>) -> Vec<String> {
        rules.retain(|rule| !UNCHECKED_KINDS.iter().any(|kind| self.is_kind(rule, kind)));
        rules
    }

    #[must_use]
    #[inline]
    pub fn declared_by(&self, package: &str, names: &BTreeSet<String>) -> Vec<String> {
        let target = |label: &str| {
            Label::parse(label)
                .filter(|label| {
                    label.repo == Repo::Local && !label.relative && label.package == package
                })
                .map(|label| label.name.to_owned())
        };
        let rules = self.inputs.keys().filter(|rule| {
            target(rule).is_some_and(|name| {
                names.contains(&name)
                    || self
                        .generators
                        .get(*rule)
                        .is_some_and(|call| names.contains(call))
            })
        });
        let labels: BTreeSet<&String> = rules.collect();
        labels.into_iter().cloned().collect()
    }

    #[must_use]
    #[inline]
    pub fn rule_digests(&self) -> RuleDigests {
        let local = |rule: &&String| rule.starts_with("//");
        RuleDigests {
            digests: self
                .digests
                .iter()
                .map(|(rule, digest)| (rule.clone(), digest.clone()))
                .collect(),
            toolchains: self
                .kinds
                .iter()
                .filter(|(rule, class)| local(rule) && class.as_str() == "toolchain")
                .map(|(rule, _)| rule.clone())
                .collect(),
            package_groups: None,
        }
    }

    pub(crate) fn has_rule(&self, label: &str) -> bool {
        self.inputs.contains_key(label)
    }

    pub(crate) fn has_digest(&self, label: &str) -> bool {
        self.digests.contains_key(label)
    }

    pub(crate) fn is_unloaded(&self, package: &str) -> bool {
        self.unloaded
            .as_ref()
            .is_some_and(|unloaded| unloaded.packages.contains(package))
    }

    #[must_use]
    #[inline]
    pub fn still_selects(&self, label: &str) -> bool {
        if is_pattern(label) {
            return self.selects_any_rule(label);
        }
        if self.manual.contains(label) && !self.opt_in.contains(label) {
            return false;
        }
        self.has_rule(label)
            || local_label(label).is_some_and(|parsed| self.is_unloaded(parsed.package))
    }

    pub(crate) fn inputs_in(&self, packages: &BTreeSet<&str>) -> Vec<String> {
        if packages.is_empty() {
            return Vec::new();
        }
        let labels: BTreeSet<&str> = self
            .users
            .keys()
            .map(|label| &**label)
            .filter(|label| {
                Label::parse(label).is_some_and(|label| {
                    label.repo == Repo::Local
                        && !label.relative
                        && packages.contains(label.package)
                })
            })
            .collect();
        labels.into_iter().map(str::to_owned).collect()
    }

    pub(crate) fn evaluated_differently(
        &self,
        whole: &BTreeSet<&str>,
        base: &BTreeMap<String, String>,
    ) -> Vec<String> {
        let compared = |label: &str| {
            Label::parse(label).is_some_and(|label| {
                label.repo == Repo::Local && !label.relative && !whole.contains(label.package)
            })
        };
        let changed = self.inputs.keys().filter(|rule| {
            compared(rule)
                && self
                    .digests
                    .get(*rule)
                    .is_none_or(|digest| base.get(*rule) != Some(digest))
        });
        let external = self.digests.iter().filter(|(rule, digest)| {
            Label::parse(rule).is_some_and(|label| label.repo != Repo::Local)
                && base.get(*rule).is_some_and(|known| known != *digest)
        });
        let removed = base
            .keys()
            .filter(|rule| !self.inputs.contains_key(*rule) && compared(rule));
        let labels: BTreeSet<&String> = changed
            .chain(removed)
            .chain(external.map(|entry| entry.0))
            .collect();
        labels.into_iter().cloned().collect()
    }

    pub(super) fn is_kind(&self, rule: &str, kind: &str) -> bool {
        self.kinds.get(rule).is_some_and(|class| class == kind)
    }

    #[must_use]
    #[inline]
    pub fn kinds_reading(&self, reads: impl Fn(&str) -> bool) -> BTreeSet<String> {
        self.inputs
            .iter()
            .filter(|entry| {
                let (rule, inputs) = (&entry.0, &entry.1);
                local_label(rule).is_some()
                    && inputs
                        .iter()
                        .filter_map(|input| local_label(input))
                        .any(|input| reads(input.name.rsplit('/').next().unwrap_or(input.name)))
            })
            .filter_map(|(rule, _)| self.kinds.get(rule).cloned())
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn rules_of_kinds(&self, kinds: &BTreeSet<String>) -> Vec<String> {
        let rules = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| local_label(rule).is_some())
            .filter(|rule| {
                self.kinds
                    .get(*rule)
                    .is_some_and(|kind| kinds.contains(kind))
            })
            .collect();
        self.keep(rules, |rule| !self.manual.contains(rule))
    }

    #[inline]
    pub fn top_level(&self, scopes: &[String]) -> Vec<String> {
        let selected: HashSet<&str> = self
            .inputs
            .keys()
            .map(String::as_str)
            .filter(|rule| {
                let exact = scopes.iter().any(|scope| scope == rule);
                let matched = scopes.iter().any(|scope| matches_scope(scope, rule));
                matched && (exact || !self.manual.contains(*rule))
            })
            .collect();
        let mut covered: HashSet<&str> = HashSet::new();
        let mut pending: Vec<&str> = selected.iter().copied().collect();
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(label) = pending.pop() {
            if !seen.insert(label) {
                continue;
            }
            for input in self.inputs.get(label).into_iter().flatten() {
                if **input != *label && selected.contains(&**input) {
                    let _unused = covered.insert(input);
                }
                pending.push(input);
            }
        }
        let mut top: Vec<String> = selected
            .into_iter()
            .filter(|rule| !covered.contains(rule))
            .map(str::to_owned)
            .collect();
        top.sort();
        top
    }
}
