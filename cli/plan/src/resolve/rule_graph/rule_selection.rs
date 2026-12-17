use super::scope::{is_pattern, local_label};
use super::{CLIENT_ENV, RuleDigests, RuleGraph, UNCACHED_TEST_TAGS, UNCHECKED_KINDS};
use alloc::collections::{BTreeMap, BTreeSet};
use core::ops::Bound;
use dx_baseline_store::env_digest;
use dx_path::label::{Label, Repo};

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
        let prefix = format!("//{package}:");
        self.inputs
            .range::<str, _>((Bound::Included(prefix.as_str()), Bound::Unbounded))
            .map_while(|(rule, _)| rule.strip_prefix(prefix.as_str()).map(|name| (rule, name)))
            .filter(|&(rule, name)| {
                names.contains(name)
                    || self
                        .generators
                        .get(rule)
                        .is_some_and(|call| names.contains(call))
            })
            .map(|(rule, _)| rule.clone())
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn rule_digests(&self) -> RuleDigests {
        let local = |rule: &&String| rule.starts_with("//");
        let mut env_inherit: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let inherits = self
            .env_inherit
            .iter()
            .flat_map(|(test, names)| names.iter().map(move |name| (name, test)));
        for (name, test) in inherits {
            let _new = env_inherit
                .entry(name.clone())
                .or_default()
                .insert(test.clone());
        }
        let uncached: BTreeSet<String> = self
            .test_tags
            .iter()
            .filter(|(_, tags)| {
                tags.iter()
                    .any(|tag| UNCACHED_TEST_TAGS.contains(&tag.as_str()))
            })
            .map(|(test, _)| test.clone())
            .collect();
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
            uncached: uncached.clone(),
            manual: uncached
                .into_iter()
                .chain(env_inherit.values().flatten().cloned())
                .filter(|test| !self.still_selects(test))
                .collect(),
            env_inherit,
            env: BTreeMap::new(),
        }
    }

    #[must_use]
    #[inline]
    pub fn tests(&self) -> BTreeSet<String> {
        self.test_tags
            .keys()
            .filter(|test| test.starts_with("//"))
            .cloned()
            .collect()
    }

    #[must_use]
    #[inline]
    pub fn still_runs(&self, test: &str, named: &BTreeSet<String>) -> bool {
        self.still_selects(test) || (self.has_rule(test) && named.contains(test))
    }

    #[must_use]
    #[inline]
    pub fn named(&self, targets: &[String]) -> BTreeSet<String> {
        let mut named = BTreeSet::new();
        for label in targets.iter().filter_map(|target| main_repo_target(target)) {
            if let Some((rule, _)) = self.kinds.get_key_value(label.as_str()) {
                named.extend(
                    self.expand_tests(rule, None, &mut Vec::new())
                        .into_iter()
                        .map(str::to_owned),
                );
            }
            let _new = named.insert(label);
        }
        named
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
                    label.repo == Repo::Local && !label.relative && packages.contains(label.package)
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

    pub(crate) fn of_kind<'a>(
        &'a self,
        rules: &'a [String],
        kind: &'a str,
    ) -> impl Iterator<Item = &'a String> {
        rules.iter().filter(move |rule| self.is_kind(rule, kind))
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
}

impl RuleDigests {
    #[must_use]
    #[inline]
    pub fn with_env(mut self, env: &BTreeMap<String, String>) -> Self {
        self.env = self
            .env_inherit
            .keys()
            .map(|name| (name.clone(), inherited_digest(name, env)))
            .collect();
        self
    }

    #[must_use]
    #[inline]
    pub fn reruns(&self, env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut reruns: BTreeMap<String, String> = self
            .uncached
            .iter()
            .map(|test| (test.clone(), "Bazel never caches its result".to_owned()))
            .collect();
        for (name, tests) in &self.env_inherit {
            if self.env.get(name) != Some(&inherited_digest(name, env)) {
                let reason = if name == CLIENT_ENV {
                    "the client environment its rule may inherit changed".to_owned()
                } else {
                    format!("{name} in its env_inherit changed")
                };
                for test in tests {
                    let _kept = reruns.entry(test.clone()).or_insert_with(|| reason.clone());
                }
            }
        }
        reruns
    }
}

fn inherited_digest(name: &str, env: &BTreeMap<String, String>) -> String {
    if name == CLIENT_ENV {
        let whole: Vec<String> = env
            .iter()
            .map(|(var, value)| format!("{}:{var}={value}", var.len()))
            .collect();
        env_digest(Some(&whole.join("\0")))
    } else {
        env_digest(env.get(name).map(String::as_str))
    }
}

fn main_repo_target(target: &str) -> Option<String> {
    let label = Label::parse(target)?;
    let main = match label.repo {
        Repo::Local => !label.relative,
        Repo::Apparent(name) | Repo::Canonical(name) => name.is_empty(),
    };
    let wildcard = matches!(label.name, "all" | "*" | "all-targets")
        || label.package.ends_with("...")
        || label.name.ends_with("...");
    (main && !wildcard).then(|| format!("//{}:{}", label.package, label.name))
}
