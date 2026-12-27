use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::OnceCell;
use core::iter;
use std::sync::OnceLock;

use dx_adopt::SourceTree;
use dx_path::label::Label;

use crate::plan::QUALITY_COMMANDS;

use super::checks::{OWNER_TAG, Unchecked, opt_out_tag, opt_outs};
use super::config_scope::EVERYTHING;
use super::exclude::covered;
use super::inert::{query_inert, query_listed};
use super::{QueryRunner, ResolveError, ResolvedScope};

const TREE_WILDCARD: &str = "/...";

const ALIAS: &str = "alias";

const FILEGROUP: &str = "filegroup";

const MANUAL_TAG: &str = "manual";

const ALIAS_ATTRIBUTE: &str = "actual";

const PASSING_CLASSES: [&str; 2] = [ALIAS, FILEGROUP];

const NEVER_PLACING_CLASSES: [&str; 4] = [ALIAS, "dart_config", "dx_tool_config", "genrule"];

const HOLDING_ATTRIBUTES: [&str; 13] = [
    "additional_compiler_inputs",
    "crate_root",
    "hdrs",
    "html",
    "main",
    "moc_hdrs",
    "pyi_srcs",
    "refs",
    "sig",
    "src",
    "srcs",
    "textual_hdrs",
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

pub(super) struct Links<'rule> {
    pub(super) data: &'rule [String],
    pub(super) inputs: &'rule [String],
    pub(super) upstream: Option<&'rule str>,
}

impl Holder<'_> {
    pub(super) fn holds(&self, attribute: &str) -> bool {
        if self.class == ALIAS {
            attribute == ALIAS_ATTRIBUTE
        } else {
            holding_attributes().contains(attribute)
        }
    }

    fn lists(&self) -> bool {
        if self.class == FILEGROUP {
            return QUALITY_COMMANDS
                .into_iter()
                .all(|command| self.tags.contains(opt_out_tag(command).as_str()));
        }
        !NEVER_PLACING_CLASSES.contains(&self.class)
    }

    fn places(&self) -> bool {
        self.lists()
            && self.carries()
            && (self.class == FILEGROUP || !self.tags.contains(MANUAL_TAG))
    }

    fn carries(&self) -> bool {
        self.class == FILEGROUP || !self.inert
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Placed {
    pub(super) complete: bool,
    pub(super) files: BTreeSet<String>,
    pub(super) unsourced: BTreeMap<String, String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unplaced {
    pub files: Vec<String>,
    pub is_failing: bool,
    pub is_uncertain: bool,
    pub unread: BTreeMap<String, String>,
    pub unsourced: BTreeMap<String, Vec<String>>,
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
    let found = dx_adopt::placeable_files(tree, &|path| {
        let label = path.rsplit_once('/').map_or_else(
            || format!("//:{path}"),
            |(dir, name)| format!("//{dir}:{name}"),
        );
        !placed.files.contains(path)
            && covered(&trees, &label)
            && !covered(&resolved.excluded, &label)
    })
    .map_err(|error| ResolveError::adopt(&error))?;
    let everything = trees.iter().any(|scope| scope == EVERYTHING);
    let generated = if everything {
        Unplaced {
            is_uncertain: !found.generated.is_empty() && !placed.complete,
            files: found.generated,
            ..Unplaced::default()
        }
    } else {
        let near = |package: &str| !covered(&trees, package);
        without_owners(tree, found.generated, &near, &|patterns| {
            Ok(query_inert(patterns, tree.root(), runner, startup_options)?.placed)
        })?
    };
    let whole: OnceCell<Placed> = OnceCell::new();
    let listed = |patterns: &[String]| {
        if patterns != [EVERYTHING] {
            return query_listed(patterns, tree.root(), runner, startup_options);
        }
        if let Some(known) = whole.get() {
            return Ok(known.clone());
        }
        let answer = query_listed(patterns, tree.root(), runner, startup_options)?;
        Ok(whole.get_or_init(|| answer).clone())
    };
    let programs = without_owners(tree, found.programs, &|_| true, &listed)?;
    let is_uncertain = generated.is_uncertain || programs.is_uncertain;
    let (mut files, mut unsourced) = if generated.files.is_empty() || is_uncertain {
        (generated.files, BTreeMap::new())
    } else {
        by_target(generated.files, &listed(&[EVERYTHING.to_owned()])?)
    };
    files.extend(programs.files);
    let has_failing = !files.is_empty() || !unsourced.is_empty();
    files.sort_unstable();
    for (target, sources) in programs.unsourced {
        unsourced.entry(target).or_default().extend(sources);
    }
    Ok(Unplaced {
        files,
        is_failing: has_failing && !is_uncertain,
        is_uncertain,
        unread: found.unread,
        unsourced,
    })
}

fn without_owners(
    tree: &SourceTree,
    mut files: Vec<String>,
    is_asked: &dyn Fn(&str) -> bool,
    ask: &dyn Fn(&[String]) -> Result<Placed, ResolveError>,
) -> Result<Unplaced, ResolveError> {
    if files.is_empty() {
        return Ok(Unplaced::default());
    }
    let near: Vec<String> = dx_adopt::holder_packages(tree, &files)
        .map_err(|error| ResolveError::adopt(&error))?
        .into_iter()
        .map(|package| format!("//{package}:all"))
        .filter(|package| is_asked(package))
        .collect();
    let nearby = ask(&near)?;
    files.retain(|file| !nearby.files.contains(file));
    if files.is_empty() {
        return Ok(Unplaced::default());
    }
    let everywhere = ask(&[EVERYTHING.to_owned()])?;
    files.retain(|file| !everywhere.files.contains(file));
    let (files, unsourced) = by_target(files, &everywhere);
    Ok(Unplaced {
        is_uncertain: !files.is_empty() && !everywhere.complete,
        files,
        unsourced,
        ..Unplaced::default()
    })
}

fn by_target(files: Vec<String>, listed: &Placed) -> (Vec<String>, BTreeMap<String, Vec<String>>) {
    let mut unsourced: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !listed.complete {
        return (files, unsourced);
    }
    let mut alone = Vec::new();
    for file in files {
        match listed.unsourced.get(&file) {
            Some(target) => unsourced.entry(target.clone()).or_default().push(file),
            None => alone.push(file),
        }
    }
    (alone, unsourced)
}

fn file_paths<'label>(
    labels: impl IntoIterator<Item = &'label String>,
) -> impl Iterator<Item = String> {
    labels
        .into_iter()
        .filter_map(|label| Label::parse(label))
        .map(|label| label.file_path())
}

fn local<'label>(labels: impl Iterator<Item = &'label str>) -> BTreeSet<String> {
    labels
        .filter(|label| label.starts_with("//"))
        .map(str::to_owned)
        .collect()
}

#[derive(Debug, Default)]
pub(super) struct Holders {
    checked: BTreeSet<String>,
    listed: BTreeSet<String>,
    passing: BTreeMap<String, BTreeSet<String>>,
    placing: BTreeSet<String>,
    unchecked: BTreeMap<String, Unchecked>,
    upstreams: BTreeMap<String, String>,
    used: BTreeMap<String, BTreeSet<String>>,
}

impl Holders {
    pub(super) fn add(&mut self, other: Self) {
        self.checked.extend(other.checked);
        self.listed.extend(other.listed);
        self.passing.extend(other.passing);
        self.placing.extend(other.placing);
        self.unchecked.extend(other.unchecked);
        self.upstreams.extend(other.upstreams);
        self.used.extend(other.used);
    }

    pub(super) fn checked_files(&self) -> BTreeSet<String> {
        self.files(&self.checked)
    }

    pub(super) fn placed(&self, complete: bool) -> Placed {
        let mut files = self.files(&self.placing);
        files.extend(file_paths(&self.listed));
        let mut unsourced = BTreeMap::new();
        for (rule, used) in &self.used {
            match self.upstreams.get(rule) {
                None => files.extend(file_paths(used)),
                Some(target) => {
                    for file in file_paths(used) {
                        let _first = unsourced.entry(file).or_insert_with(|| target.clone());
                    }
                }
            }
        }
        unsourced.retain(|file, _| !files.contains(file));
        Placed {
            complete,
            files,
            unsourced,
        }
    }

    pub(super) fn unchecked(&self) -> BTreeMap<String, Unchecked> {
        self.unchecked
            .iter()
            .map(|(name, found)| {
                let unchecked = Unchecked {
                    files: self.files(&found.files),
                    in_patterns: self.files(&found.in_patterns),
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
        file_paths(reached).collect()
    }

    pub(super) fn note<'held>(
        &mut self,
        holder: &Holder<'_>,
        held: impl Iterator<Item = &'held str>,
        inputs: impl Iterator<Item = &'held str>,
    ) {
        self.hold(holder, holder.places(), held, inputs);
    }

    pub(super) fn note_listed<'held>(
        &mut self,
        holder: &Holder<'_>,
        held: impl Iterator<Item = &'held str>,
        links: &Links<'held>,
    ) {
        if holder.lists() {
            let data_files: BTreeSet<&String> = links.data.iter().collect();
            let (data, used) = links
                .inputs
                .iter()
                .cloned()
                .partition(|input| data_files.contains(input));
            self.listed.extend::<BTreeSet<String>>(data);
            drop(self.used.insert(holder.name.to_owned(), used));
        }
        if let Some(upstream) = links.upstream
            && holder.tags.contains(OWNER_TAG)
        {
            drop(
                self.upstreams
                    .insert(upstream.to_owned(), holder.name.to_owned()),
            );
        }
        self.hold(
            holder,
            holder.lists() && holder.carries(),
            held,
            iter::empty(),
        );
    }

    fn hold<'held>(
        &mut self,
        holder: &Holder<'_>,
        places: bool,
        held: impl Iterator<Item = &'held str>,
        inputs: impl Iterator<Item = &'held str>,
    ) {
        let held = local(held);
        if places {
            self.placing.extend(held.iter().cloned());
        }
        if holder.tags.contains(OWNER_TAG) {
            self.checked.extend(held.iter().cloned());
        } else {
            let unchecked = Unchecked {
                files: held.iter().cloned().chain(local(inputs)).collect(),
                in_patterns: if holder.places() {
                    held.clone()
                } else {
                    BTreeSet::new()
                },
                opted_out: opt_outs(holder.tags),
            };
            drop(self.unchecked.insert(holder.name.to_owned(), unchecked));
        }
        if PASSING_CLASSES.contains(&holder.class) {
            drop(self.passing.insert(holder.name.to_owned(), held));
        }
    }
}
