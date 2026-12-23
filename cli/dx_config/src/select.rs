use std::collections::{BTreeMap, BTreeSet};

use crate::config::{DxConfig, FILE, FamilyConfig};
use crate::curated_defaults_gen::{FAMILIES, OPT_IN_FAMILIES, OVERLAPS, SUPPORTED, TOOLS};
use dx_error::{DxError, Location};

#[derive(Clone, Copy, Debug)]
pub struct FamilyTools {
    pub format: &'static [&'static str],
    pub id: &'static str,
    pub lint: &'static [&'static str],
    pub typecheck: &'static [&'static str],
}

impl FamilyTools {
    pub(crate) fn capability(&self, name: &str) -> &'static [&'static str] {
        match name {
            "lint" => self.lint,
            "format" => self.format,
            _ => self.typecheck,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Overlap {
    pub class: &'static str,
    pub concern: &'static str,
    pub family: &'static str,
    pub tools: [(&'static str, &'static str); 2],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FamilySelection {
    pub format: Vec<String>,
    pub lint: Vec<String>,
    pub typecheck: Vec<String>,
}

impl FamilySelection {
    fn capability(&self, name: &str) -> &[String] {
        match name {
            "lint" => &self.lint,
            "format" => &self.format,
            _ => &self.typecheck,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub disabled: BTreeSet<String>,
    pub exclude: Vec<String>,
    pub families: BTreeMap<String, FamilySelection>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SelectionProblem {
    #[error(
        "family `{family}` in dx.toml mixes `+`/`-` entries with plain tool names in `{tool}`; \
         use either a full list or only `+tool` and `-tool` entries"
    )]
    MixedEdit { family: String, tool: String },
    #[error(
        "family `{family}` in dx.toml gives class `{class}` two owners for `{concern}`: `{first}` and `{second}`; \
         select one of them"
    )]
    OverlappingTools {
        class: String,
        concern: String,
        family: String,
        first: String,
        second: String,
    },
    #[error("unknown family `{family}` in dx.toml{}", suggestion(.hint.as_deref()))]
    UnknownFamily {
        family: String,
        hint: Option<String>,
    },
    #[error("unknown tool `{tool}` in dx.toml `skip_tools`{}", suggestion(.hint.as_deref()))]
    UnknownSkippedTool { hint: Option<String>, tool: String },
    #[error(
        "family `{family}` in dx.toml has no `{capability}` tool `{tool}`; {}{}",
        choices(.supported),
        suggestion(.hint.as_deref())
    )]
    UnsupportedTool {
        capability: &'static str,
        family: String,
        hint: Option<String>,
        supported: &'static [&'static str],
        tool: String,
    },
}

fn choices(supported: &[&str]) -> String {
    if supported.is_empty() {
        return "leave the list empty".to_owned();
    }
    let names: Vec<String> = supported.iter().map(|tool| format!("`{tool}`")).collect();
    format!("choose from {}", names.join(", "))
}

impl From<SelectionProblem> for DxError {
    fn from(problem: SelectionProblem) -> Self {
        Self::failure(problem.to_string()).with_location(Some(Location::new(FILE)))
    }
}

fn suggestion(closest: Option<&str>) -> String {
    match closest {
        Some(name) => format!("; did you mean `{name}`?"),
        None => String::new(),
    }
}

pub(crate) fn closest(
    name: &str,
    candidates: impl Iterator<Item = &'static str>,
) -> Option<String> {
    let limit = (name.chars().count() / 3).max(2);
    candidates
        .map(|candidate| (edit_distance(name, candidate), candidate))
        .filter(|(distance, _)| *distance <= limit)
        .min()
        .map(|(_, candidate)| candidate.to_owned())
}

#[must_use]
#[inline]
pub fn edit_distance(source: &str, target: &str) -> usize {
    let b_chars: Vec<char> = target.chars().collect();
    let mut row: Vec<usize> = (0..=b_chars.len()).collect();
    for (i, ca) in source.chars().enumerate() {
        let mut previous = i;
        let mut left = i + 1;
        for (cell, cb) in row.iter_mut().skip(1).zip(&b_chars) {
            let held = *cell;
            left = (previous + usize::from(ca != *cb))
                .min(left + 1)
                .min(held + 1);
            *cell = left;
            previous = held;
        }
        if let Some(first) = row.first_mut() {
            *first = i + 1;
        }
    }
    row.last().copied().unwrap_or_default()
}

fn owned(tools: &[&str]) -> Vec<String> {
    tools.iter().map(|tool| (*tool).to_owned()).collect()
}

fn check_supported(
    family: &str,
    capability: &'static str,
    tool: &str,
) -> Result<(), SelectionProblem> {
    let supported = SUPPORTED
        .iter()
        .find(|known| known.id == family)
        .map_or(&[][..], |known| known.capability(capability));
    if supported.contains(&tool) {
        return Ok(());
    }
    Err(SelectionProblem::UnsupportedTool {
        capability,
        family: family.to_owned(),
        hint: closest(tool, supported.iter().copied()),
        supported,
        tool: tool.to_owned(),
    })
}

fn pick(
    family: &str,
    capability: &'static str,
    own: Option<&[String]>,
    base: &[&str],
    skip: &[String],
) -> Result<Vec<String>, SelectionProblem> {
    let Some(tools) = own else {
        let mut tools = owned(base);
        tools.retain(|tool| !skip.contains(tool));
        return Ok(tools);
    };
    let edits = tools
        .iter()
        .filter(|tool| tool.starts_with(['+', '-']))
        .count();
    let mut picked = if edits == 0 {
        for tool in tools {
            check_supported(family, capability, tool)?;
        }
        tools.to_vec()
    } else if edits == tools.len() {
        let mut picked = owned(base);
        for edit in tools {
            let name = edit.get(1..).unwrap_or_default();
            check_supported(family, capability, name)?;
            picked.retain(|tool| tool != name);
            if let Some(added) = edit.strip_prefix('+') {
                picked.push(added.to_owned());
            }
        }
        picked
    } else {
        return Err(SelectionProblem::MixedEdit {
            family: family.to_owned(),
            tool: tools.join(", "),
        });
    };
    picked.retain(|tool| !skip.contains(tool));
    let mut seen = BTreeSet::new();
    picked.retain(|tool| seen.insert(tool.clone()));
    Ok(picked)
}

fn apply(
    curated: &FamilyTools,
    overrides: Option<&FamilyConfig>,
    skip: &[String],
) -> Result<FamilySelection, SelectionProblem> {
    let defaults = FamilyConfig::default();
    let over = overrides.unwrap_or(&defaults);
    let id = curated.id;
    Ok(FamilySelection {
        format: pick(id, "format", over.format.as_deref(), curated.format, skip)?,
        lint: pick(id, "lint", over.lint.as_deref(), curated.lint, skip)?,
        typecheck: pick(
            id,
            "typecheck",
            over.typecheck.as_deref(),
            curated.typecheck,
            skip,
        )?,
    })
}

pub fn effective(config: Option<&DxConfig>) -> Result<Selection, SelectionProblem> {
    let skip = config.map_or(&[][..], |loaded| loaded.skip_tools.as_slice());
    if let Some(tool) = skip.iter().find(|tool| !TOOLS.contains(&tool.as_str())) {
        return Err(SelectionProblem::UnknownSkippedTool {
            hint: closest(tool, TOOLS.iter().copied()),
            tool: tool.clone(),
        });
    }
    if let Some(loaded) = config {
        for id in loaded.families.keys() {
            let known = FAMILIES.iter().map(|family| family.id);
            if !known
                .clone()
                .chain(OPT_IN_FAMILIES.iter().copied())
                .any(|candidate| candidate == id)
            {
                return Err(SelectionProblem::UnknownFamily {
                    family: id.clone(),
                    hint: closest(id, known.chain(OPT_IN_FAMILIES.iter().copied())),
                });
            }
        }
    }
    let mut families = BTreeMap::new();
    let mut disabled = BTreeSet::new();
    let opt_in = OPT_IN_FAMILIES
        .iter()
        .filter(|id| config.is_some_and(|loaded| loaded.families.contains_key(**id)))
        .map(|id| FamilyTools {
            format: &[],
            id,
            lint: &[],
            typecheck: &[],
        });
    for curated in FAMILIES.iter().copied().chain(opt_in) {
        let over = config.and_then(|loaded| loaded.families.get(curated.id));
        let selection = apply(&curated, over, skip)?;
        if over.is_some_and(|over| over.disabled) {
            let _unused = disabled.insert(curated.id.to_owned());
        } else {
            let _unused = families.insert(curated.id.to_owned(), selection);
        }
    }
    check_overlaps(&families)?;
    Ok(Selection {
        disabled,
        exclude: config
            .map(|loaded| loaded.scope.exclude.clone())
            .unwrap_or_default(),
        families,
    })
}

fn check_overlaps(families: &BTreeMap<String, FamilySelection>) -> Result<(), SelectionProblem> {
    for overlap in OVERLAPS {
        let Some(family) = families.get(overlap.family) else {
            continue;
        };
        let [(first, first_capability), (second, second_capability)] = overlap.tools;
        let selected = |tool: &str, capability: &str| {
            family
                .capability(capability)
                .iter()
                .any(|candidate| candidate == tool)
        };
        if selected(first, first_capability) && selected(second, second_capability) {
            return Err(SelectionProblem::OverlappingTools {
                class: overlap.class.to_owned(),
                concern: overlap.concern.to_owned(),
                family: overlap.family.to_owned(),
                first: first.to_owned(),
                second: second.to_owned(),
            });
        }
    }
    Ok(())
}
