use std::path::Path;

use alloc::collections::{BTreeMap, BTreeSet};

use dx_adopt::SourceTree;
use dx_path::label::Label;
use dx_path::pattern::pattern_covers;

use super::config_scope::{with_target_name, without_file_owners};
use super::exclude::covered;
use super::placed::Holders;
use super::query::run_partial_query_file;
use super::{QueryRunner, ResolveError, ResolvedScope, quote_set};
use crate::args::Command;
use crate::plan::QUALITY_COMMANDS;

pub(super) const CHECK_TAG: &str = "dx-check";

const OUTPUT_TAG: &str = "dx-output";

pub(super) const OWNER_TAG: &str = "dx-has-checks";

const MANUAL_OWNER_TAG: &str = "dx-manual-owner";

const PACKAGE_LABEL: &str = "packages of targets without a check";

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
pub(super) struct Unchecked {
    pub(super) files: BTreeSet<String>,
    pub(super) in_patterns: BTreeSet<String>,
    pub(super) opted_out: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Checks {
    files: BTreeSet<String>,
    found: BTreeMap<String, Check>,
    leads_to: BTreeMap<String, BTreeSet<String>>,
    named: BTreeSet<String>,
    opt_outs: BTreeMap<String, BTreeSet<String>>,
    turned_off: BTreeMap<String, BTreeSet<String>>,
    unchecked: BTreeMap<String, Unchecked>,
    unsure: BTreeSet<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SelectedChecks {
    pub manual: BTreeSet<String>,
    pub opted_out: BTreeSet<String>,
    pub owners: BTreeMap<String, String>,
    pub unchecked: BTreeSet<String>,
    pub unsure: BTreeSet<String>,
    pub without_checks: BTreeSet<String>,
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

pub(super) fn opt_outs(tags: &BTreeSet<&str>) -> BTreeSet<String> {
    QUALITY_COMMANDS
        .into_iter()
        .map(opt_out_tag)
        .filter(|tag| tags.contains(tag.as_str()))
        .collect()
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
        covered(&self.0.kept, label)
            || (covered(&self.0.targets, label) && !covered(&self.0.excluded, label))
    }
}

impl Checks {
    pub(super) fn add(&mut self, other: Self) {
        self.files.extend(other.files);
        self.found.extend(other.found);
        self.named.extend(other.named);
        self.opt_outs.extend(other.opt_outs);
        self.turned_off.extend(other.turned_off);
        self.unchecked.extend(other.unchecked);
        self.unsure.extend(other.unsure);
        for (name, owners) in other.leads_to {
            self.leads_to.entry(name).or_default().extend(owners);
        }
    }

    pub(super) fn hold(&mut self, holders: &Holders) {
        self.files.extend(holders.checked_files());
        self.unchecked.extend(holders.unchecked());
    }

    pub(super) fn settled_files(self) -> BTreeSet<String> {
        let Self {
            mut files,
            found,
            unchecked,
            ..
        } = self;
        let checked: BTreeSet<&String> = found.values().map(|check| &check.target).collect();
        for (name, target) in &unchecked {
            if checked.contains(name) || target.opted_out.len() == QUALITY_COMMANDS.len() {
                files.extend(target.files.iter().cloned());
            }
        }
        files
    }

    #[inline]
    pub fn keep_unchecked_sources(&mut self, tree: &SourceTree) -> Result<(), ResolveError> {
        for check in self.found.values() {
            if let Some(target) = self.unchecked.remove(&check.target) {
                self.files.extend(target.files);
            }
        }
        for target in self.unchecked.values_mut() {
            target.files.retain(|file| !self.files.contains(file));
        }
        self.unchecked.retain(|_, target| !target.files.is_empty());
        if self.unchecked.is_empty() {
            return Ok(());
        }
        let held: BTreeSet<&str> = self
            .unchecked
            .values()
            .flat_map(|target| &target.files)
            .map(String::as_str)
            .collect();
        let sources = dx_adopt::placeable_files(tree, &|path| held.contains(path))
            .map_err(|error| ResolveError::adopt(&error))?;
        let sources: BTreeSet<String> = [sources.generated, sources.programs]
            .concat()
            .into_iter()
            .collect();
        for target in self.unchecked.values_mut() {
            target.files.retain(|file| sources.contains(file));
            target
                .in_patterns
                .retain(|file| target.files.contains(file));
        }
        self.unchecked.retain(|_, target| !target.files.is_empty());
        Ok(())
    }

    pub(super) fn find_unsure(
        &mut self,
        workspace: &Path,
        runner: &dyn QueryRunner,
        startup_options: &[String],
    ) -> Result<(), ResolveError> {
        let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for command in QUALITY_COMMANDS {
            for (owner, opted_out) in self.without_check(command) {
                if !opted_out && let Some(label) = Label::parse(owner) {
                    let _new = packages
                        .entry(format!("//{}:all", label.package))
                        .or_default()
                        .insert(owner.clone());
                }
            }
        }
        for (package, owners) in packages {
            let result = run_partial_query_file(
                &format!("set({})", quote_set(&[package])),
                &[],
                PACKAGE_LABEL,
                workspace,
                runner,
                startup_options,
            )?;
            if result.code != Some(0i32) {
                self.unsure.extend(owners);
            }
        }
        Ok(())
    }

    fn without_check(&self, command: Command) -> impl Iterator<Item = (&String, bool)> {
        let checked: BTreeSet<&String> = self
            .found
            .values()
            .filter(|check| check.command == command)
            .flat_map(|check| [&check.owner, &check.target])
            .collect();
        let tag = opt_out_tag(command);
        self.opt_outs
            .iter()
            .filter(move |(owner, _)| !checked.contains(owner))
            .map(move |(owner, opted_out)| (owner, opted_out.contains(&tag)))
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
        if tags.contains(OUTPUT_TAG) {
            return Ok(true);
        }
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
            drop(self.opt_outs.insert((*name).to_owned(), opt_outs(tags)));
            for public in tags
                .iter()
                .filter_map(|tag| tag.strip_prefix(PUBLIC_NAME_PREFIX))
            {
                self.reach(&in_package(public), name);
            }
        } else {
            let turned_off = opt_outs(tags);
            if !turned_off.is_empty() {
                drop(self.turned_off.insert((*name).to_owned(), turned_off));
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
            .filter(|owner| self.opt_outs.contains_key(*owner))
            .chain(own)
            .cloned()
            .collect()
    }

    pub(super) fn is_unchecked(&self, name: &str) -> bool {
        self.unchecked.contains_key(name)
    }

    pub(super) fn name(&mut self, targets: BTreeSet<String>) {
        self.named.extend(targets);
    }

    fn accounts_for(&self, name: &str, command: Command, selected: &SelectedChecks) -> bool {
        let tag = opt_out_tag(command);
        let leads = self.leads_to.get(name);
        let is_reached =
            |label: &str| label == name || leads.is_some_and(|leads| leads.contains(label));
        self.opt_outs.keys().any(|owner| is_reached(owner))
            || selected.unchecked.iter().any(|target| is_reached(target))
            || self
                .turned_off
                .iter()
                .any(|(target, tags)| tags.contains(&tag) && is_reached(target))
            || self.found.iter().any(|(label, check)| {
                check.command == command
                    && (is_reached(label) || is_reached(&check.owner) || is_reached(&check.target))
            })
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
    pub fn select_for_files(
        &self,
        resolved: &ResolvedScope,
        excludes: &[String],
        command: Command,
        (scopes, files): (&[String], &BTreeSet<String>),
    ) -> Result<SelectedChecks, ResolveError> {
        let mut selected = self.select(resolved, excludes, command)?;
        let by_label = without_file_owners(resolved, scopes);
        if !files.is_empty() {
            let named_otherwise = self.select(&by_label, excludes, command)?.unchecked;
            selected.unchecked.retain(|name| {
                named_otherwise.contains(name)
                    || self
                        .unchecked
                        .get(name)
                        .is_some_and(|target| !target.files.is_disjoint(files))
            });
        }
        selected.without_checks = by_label
            .targets
            .iter()
            .map(|target| with_target_name(target))
            .filter(|target| self.named.contains(target))
            .filter(|target| !self.accounts_for(target, command, &selected))
            .collect();
        Ok(selected)
    }

    #[inline]
    pub fn select(
        &self,
        resolved: &ResolvedScope,
        excludes: &[String],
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
        let led_to = |owner: &String| {
            !covered(excludes, owner) && leading_here(owner).any(|name| wanted.by_pattern(name))
        };
        let in_patterns = |owner: &String| wanted.by_pattern(owner) || led_to(owner);
        let mut selected = SelectedChecks::default();
        for (label, check) in &self.found {
            let Check { owner, target, .. } = check;
            if check.command != command {
                continue;
            }
            if wanted.by_name(label) || named(owner) || named(target) {
                drop(selected.owners.insert(label.clone(), owner.clone()));
            } else if in_patterns(owner) || led_to(target) {
                if check.manual_owner {
                    let _manual = selected.manual.insert(owner.clone());
                } else {
                    drop(selected.owners.insert(label.clone(), owner.clone()));
                }
            }
        }
        let tag = opt_out_tag(command);
        selected.unchecked = self
            .unchecked
            .iter()
            .filter(|(name, target)| {
                !target.opted_out.contains(&tag)
                    && (named(name) || (!target.in_patterns.is_empty() && in_patterns(name)))
            })
            .map(|(name, _)| name.clone())
            .collect();
        for (owner, opted_out) in self.without_check(command) {
            if !(named(owner) || in_patterns(owner)) {
                continue;
            }
            if opted_out {
                let _opted_out = selected.opted_out.insert(owner.clone());
            } else if self.unsure.contains(owner) {
                let _unsure = selected.unsure.insert(owner.clone());
            } else {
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
