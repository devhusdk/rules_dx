use alloc::collections::{BTreeMap, BTreeSet};

use dx_path::label::Label;
use dx_path::pattern::pattern_covers;

use super::exclude::covered;
use super::{ResolveError, ResolvedScope};
use crate::args::Command;
use crate::plan::QUALITY_COMMANDS;

pub(super) const CHECK_TAG: &str = "dx-check";

const OWNER_TAG: &str = "dx-has-checks";

const MANUAL_OWNER_TAG: &str = "dx-manual-owner";

const PUBLIC_NAME_PREFIX: &str = "dx-public-";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Check {
    command: Command,
    manual_owner: bool,
    owner: String,
    target: String,
}

pub(super) struct Noted<'rule> {
    pub(super) name: &'rule str,
    pub(super) owner: Option<&'rule str>,
    pub(super) tags: BTreeSet<&'rule str>,
    pub(super) target: Option<&'rule str>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Checks {
    found: BTreeMap<String, Check>,
    leads_to: BTreeMap<String, BTreeSet<String>>,
    opt_outs: BTreeMap<String, BTreeSet<String>>,
    unsure: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SelectedChecks {
    pub manual: BTreeSet<String>,
    pub opted_out: BTreeSet<String>,
    pub owners: BTreeMap<String, String>,
}

impl SelectedChecks {
    #[must_use]
    #[inline]
    pub fn labels(&self) -> Vec<String> {
        self.owners.keys().cloned().collect()
    }
}

#[must_use]
#[inline]
pub fn opt_out_tag(command: Command) -> String {
    format!("no-{}", command.name())
}

struct Wanted<'scope>(&'scope ResolvedScope);

impl Wanted<'_> {
    fn by_name(&self, label: &str) -> bool {
        self.0
            .targets
            .iter()
            .any(|target| pattern_covers(target, label) && pattern_covers(label, target))
    }

    fn by_pattern(&self, label: &str) -> bool {
        covered(&self.0.targets, label) && !covered(&self.0.excluded, label)
    }
}

impl Checks {
    pub(super) fn add(&mut self, other: Self) {
        self.found.extend(other.found);
        self.opt_outs.extend(other.opt_outs);
        self.unsure.extend(other.unsure);
        for (name, owners) in other.leads_to {
            self.leads_to.entry(name).or_default().extend(owners);
        }
    }

    pub(super) fn mark_partial(&mut self) {
        self.unsure.extend(self.opt_outs.keys().cloned());
    }

    pub(super) fn note(&mut self, rule: &Noted<'_>) -> Result<bool, String> {
        let Noted {
            name,
            owner,
            tags,
            target,
        } = rule;
        let Some(label) = Label::parse(name).filter(|_| name.starts_with("//")) else {
            return Ok(false);
        };
        let in_package = |short: &str| format!("//{}:{short}", label.package);
        if tags.contains(CHECK_TAG) {
            let command = QUALITY_COMMANDS
                .into_iter()
                .find(|command| tags.contains(format!("dx-{}", command.name()).as_str()))
                .ok_or_else(|| format!("check target {name} has no tag that names its command"))?;
            let owner = owner.ok_or_else(|| format!("check target {name} names no owner"))?;
            let target = target.ok_or_else(|| format!("check target {name} names no target"))?;
            drop(self.found.insert(
                (*name).to_owned(),
                Check {
                    command,
                    manual_owner: tags.contains(MANUAL_OWNER_TAG),
                    owner: in_package(owner),
                    target: target.to_owned(),
                },
            ));
            return Ok(true);
        }
        if tags.contains(OWNER_TAG) {
            let opted_out = QUALITY_COMMANDS
                .into_iter()
                .map(opt_out_tag)
                .filter(|tag| tags.contains(tag.as_str()))
                .collect();
            drop(self.opt_outs.insert((*name).to_owned(), opted_out));
            for public in tags
                .iter()
                .filter_map(|tag| tag.strip_prefix(PUBLIC_NAME_PREFIX))
            {
                self.reach(&in_package(public), name);
            }
        }
        Ok(false)
    }

    pub(super) fn owners_at(&self, name: &str) -> Vec<String> {
        let own = self.opt_outs.get_key_value(name).map(|(owner, _)| owner);
        self.leads_to
            .get(name)
            .into_iter()
            .flatten()
            .chain(own)
            .cloned()
            .collect()
    }

    pub(super) fn reach(&mut self, name: &str, owner: &str) {
        if name != owner {
            let _owner = self
                .leads_to
                .entry(name.to_owned())
                .or_default()
                .insert(owner.to_owned());
        }
    }

    #[inline]
    pub fn select(
        &self,
        resolved: &ResolvedScope,
        command: Command,
    ) -> Result<SelectedChecks, ResolveError> {
        let wanted = Wanted(resolved);
        let mut reached_from: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
        for (name, owners) in &self.leads_to {
            for owner in owners {
                reached_from.entry(owner).or_default().push(name);
            }
        }
        let leading_here = |owner: &String| reached_from.get(owner).into_iter().flatten();
        let named = |owner: &String| {
            wanted.by_name(owner) || leading_here(owner).any(|name| wanted.by_name(name))
        };
        let in_patterns = |owner: &String| {
            !covered(&resolved.excluded, owner)
                && (wanted.by_pattern(owner)
                    || leading_here(owner).any(|name| wanted.by_pattern(name)))
        };
        let mut selected = SelectedChecks::default();
        let mut checked = BTreeSet::new();
        for (label, check) in &self.found {
            let Check { owner, target, .. } = check;
            if check.command != command {
                continue;
            }
            checked.extend([owner, target]);
            if wanted.by_name(label) || named(owner) || named(target) {
                drop(selected.owners.insert(label.clone(), owner.clone()));
            } else if in_patterns(owner) {
                if check.manual_owner {
                    let _manual = selected.manual.insert(owner.clone());
                } else {
                    drop(selected.owners.insert(label.clone(), owner.clone()));
                }
            }
        }
        let tag = opt_out_tag(command);
        for (owner, opted_out) in &self.opt_outs {
            if checked.contains(owner) || !(named(owner) || in_patterns(owner)) {
                continue;
            }
            if opted_out.contains(&tag) {
                let _opted_out = selected.opted_out.insert(owner.clone());
            } else if !self.unsure.contains(owner) {
                return Err(ResolveError::MissingCheck {
                    kind: command.name(),
                    label: owner.clone(),
                });
            }
        }
        Ok(selected)
    }
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod tests;
