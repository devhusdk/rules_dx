use alloc::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use dx_adopt::SourceTree;
use dx_path::label::Label;

use crate::plan::QUALITY_COMMANDS;

use super::checks::{OWNER_TAG, Unchecked, opt_out_tag, opt_outs};
use super::config_scope::EVERYTHING;
use super::exclude::covered;
use super::inert::{query_inert, rule_file};
use super::{QueryRunner, ResolveError, ResolvedScope};

const TREE_WILDCARD: &str = "/...";

const ALIAS: &str = "alias";

const FILEGROUP: &str = "filegroup";

const MANUAL_TAG: &str = "manual";

const ALIAS_ATTRIBUTE: &str = "actual";

const PASSING_CLASSES: [&str; 2] = [ALIAS, FILEGROUP];

const NEVER_PLACING_CLASSES: [&str; 4] = [ALIAS, "dart_config", "dx_tool_config", "genrule"];

const HOLDING_ATTRIBUTES: [&str; 10] = [
    "crate_root",
    "hdrs",
    "html",
    "main",
    "moc_hdrs",
    "refs",
    "sig",
    "src",
    "srcs",
    "values",
];

fn holding_attributes() -> &'static BTreeSet<String> {
    static NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        dx_ecosystems::class_attributes()
            .iter()
            .cloned()
            .chain(HOLDING_ATTRIBUTES.map(str::to_owned))
            .collect()
    })
}

pub(super) fn read_attributes() -> impl Iterator<Item = &'static str> {
    holding_attributes()
        .iter()
        .map(String::as_str)
        .chain([ALIAS_ATTRIBUTE])
}

pub(super) struct Holder<'rule> {
    pub(super) class: &'rule str,
    pub(super) class_key: &'rule str,
    pub(super) inert: bool,
    pub(super) name: &'rule str,
    pub(super) rules_dx_root: bool,
    pub(super) tags: &'rule BTreeSet<&'rule str>,
}

impl Holder<'_> {
    pub(super) fn holds(&self, attribute: &str) -> bool {
        if self.class == ALIAS {
            attribute == ALIAS_ATTRIBUTE
        } else {
            holding_attributes().contains(attribute)
        }
    }

    fn has_rules_dx_rule(&self) -> bool {
        self.class_key
            .split_once('%')
            .and_then(|(file, _)| rule_file(file, self.rules_dx_root))
            .is_some_and(|file| file.starts_with("//"))
    }

    fn places(&self) -> bool {
        if self.class == FILEGROUP {
            return QUALITY_COMMANDS
                .into_iter()
                .all(|command| self.tags.contains(opt_out_tag(command).as_str()));
        }
        !self.inert
            && !self.tags.contains(MANUAL_TAG)
            && !NEVER_PLACING_CLASSES.contains(&self.class)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Placed {
    pub(super) complete: bool,
    pub(super) files: BTreeSet<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unplaced {
    pub files: Vec<String>,
    pub is_uncertain: bool,
}

#[inline]
pub fn unplaced_files(
    tree: &SourceTree,
    resolved: &ResolvedScope,
    placed: &Placed,
    runner: &dyn QueryRunner,
    startup_options: &[String],
) -> Result<Unplaced, ResolveError> {
    let trees: Vec<String> = resolved
        .targets
        .iter()
        .filter(|target| target.starts_with("//") && target.ends_with(TREE_WILDCARD))
        .cloned()
        .collect();
    if trees.is_empty() {
        return Ok(Unplaced::default());
    }
    let mut files = dx_adopt::placeable_files(tree, &|path| {
        let label = path.rsplit_once('/').map_or_else(
            || format!("//:{path}"),
            |(dir, name)| format!("//{dir}:{name}"),
        );
        !placed.files.contains(path)
            && covered(&trees, &label)
            && !covered(&resolved.excluded, &label)
    })
    .map_err(|error| ResolveError::adopt(&error))?;
    if files.is_empty() {
        return Ok(Unplaced::default());
    }
    if trees.iter().any(|scope| scope == EVERYTHING) {
        return Ok(Unplaced {
            files,
            is_uncertain: !placed.complete,
        });
    }
    let ask = |patterns: &[String]| -> Result<Placed, ResolveError> {
        Ok(query_inert(patterns, tree.root(), runner, startup_options)?.placed)
    };
    let near: Vec<String> = dx_adopt::holder_packages(tree, &files)
        .map_err(|error| ResolveError::adopt(&error))?
        .into_iter()
        .map(|package| format!("//{package}:all"))
        .filter(|package| !covered(&trees, package))
        .collect();
    let nearby = ask(&near)?;
    files.retain(|file| !nearby.files.contains(file));
    if files.is_empty() {
        return Ok(Unplaced::default());
    }
    let everywhere = ask(&[EVERYTHING.to_owned()])?;
    files.retain(|file| !everywhere.files.contains(file));
    Ok(Unplaced {
        files,
        is_uncertain: !everywhere.complete,
    })
}

#[derive(Debug, Default)]
pub(super) struct Holders {
    checked: BTreeSet<String>,
    passing: BTreeMap<String, BTreeSet<String>>,
    placing: BTreeSet<String>,
    unchecked: BTreeMap<String, Unchecked>,
}

impl Holders {
    pub(super) fn add(&mut self, other: Self) {
        self.checked.extend(other.checked);
        self.passing.extend(other.passing);
        self.placing.extend(other.placing);
        self.unchecked.extend(other.unchecked);
    }

    pub(super) fn checked_files(&self) -> BTreeSet<String> {
        self.files(&self.checked)
    }

    pub(super) fn placed(&self, complete: bool) -> Placed {
        Placed {
            complete,
            files: self.files(&self.placing),
        }
    }

    pub(super) fn unchecked(&self) -> BTreeMap<String, Unchecked> {
        self.unchecked
            .iter()
            .map(|(name, found)| {
                let unchecked = Unchecked {
                    files: self.files(&found.files),
                    opted_out: found.opted_out.clone(),
                };
                (name.clone(), unchecked)
            })
            .collect()
    }

    fn files(&self, held: &BTreeSet<String>) -> BTreeSet<String> {
        let mut reached = BTreeSet::new();
        let mut pending: Vec<&String> = held.iter().collect();
        while let Some(label) = pending.pop() {
            if reached.insert(label) {
                pending.extend(self.passing.get(label).into_iter().flatten());
            }
        }
        reached
            .into_iter()
            .filter_map(|label| Label::parse(label))
            .map(|label| label.file_path())
            .collect()
    }

    pub(super) fn note<'held>(
        &mut self,
        holder: &Holder<'_>,
        held: impl Iterator<Item = &'held str>,
    ) {
        let held: BTreeSet<String> = held
            .filter(|label| label.starts_with("//"))
            .map(str::to_owned)
            .collect();
        if holder.places() {
            self.placing.extend(held.iter().cloned());
        }
        if holder.tags.contains(OWNER_TAG) {
            self.checked.extend(held.iter().cloned());
        } else if holder.places() && holder.has_rules_dx_rule() {
            let unchecked = Unchecked {
                files: held.clone(),
                opted_out: opt_outs(holder.tags),
            };
            drop(self.unchecked.insert(holder.name.to_owned(), unchecked));
        }
        if PASSING_CLASSES.contains(&holder.class) {
            drop(self.passing.insert(holder.name.to_owned(), held));
        }
    }
}
