use alloc::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use dx_adopt::{AdoptError, SourceTree};
use dx_path::label::Label;

use crate::plan::QUALITY_COMMANDS;

use super::ResolvedScope;
use super::checks::opt_out_tag;
use super::exclude::covered;

const TREE_WILDCARD: &str = "/...";

const ALIAS: &str = "alias";

const FILEGROUP: &str = "filegroup";

const ALIAS_ATTRIBUTE: &str = "actual";

const PASSING_CLASSES: [&str; 2] = [ALIAS, FILEGROUP];

const NEVER_PLACING_CLASSES: [&str; 2] = [ALIAS, "genrule"];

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
    pub(super) inert: bool,
    pub(super) name: &'rule str,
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

    fn places(&self) -> bool {
        if self.class == FILEGROUP {
            return QUALITY_COMMANDS
                .into_iter()
                .all(|command| self.tags.contains(opt_out_tag(command).as_str()));
        }
        !self.inert && !NEVER_PLACING_CLASSES.contains(&self.class)
    }
}

#[inline]
pub fn unplaced_files(
    tree: &SourceTree,
    resolved: &ResolvedScope,
    placed: &BTreeSet<String>,
) -> Result<Vec<String>, AdoptError> {
    let trees: Vec<String> = resolved
        .targets
        .iter()
        .filter(|target| target.starts_with("//") && target.ends_with(TREE_WILDCARD))
        .cloned()
        .collect();
    if trees.is_empty() {
        return Ok(Vec::new());
    }
    dx_adopt::placeable_files(tree, &|path, label| {
        !placed.contains(path) && covered(&trees, label) && !covered(&resolved.excluded, label)
    })
}

#[derive(Debug, Default)]
pub(super) struct Holders {
    passing: BTreeMap<String, BTreeSet<String>>,
    placing: BTreeSet<String>,
}

impl Holders {
    pub(super) fn add(&mut self, other: Self) {
        self.passing.extend(other.passing);
        self.placing.extend(other.placing);
    }

    pub(super) fn files(&self) -> BTreeSet<String> {
        let mut reached = BTreeSet::new();
        let mut pending: Vec<&String> = self.placing.iter().collect();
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
        if PASSING_CLASSES.contains(&holder.class) {
            drop(self.passing.insert(holder.name.to_owned(), held));
        }
    }
}
