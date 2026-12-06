use std::collections::{BTreeMap, BTreeSet};

use crate::config::{DxConfig, FamilyConfig};
use crate::curated_defaults_gen::{FAMILIES, OPT_IN_FAMILIES, OVERLAPS, TOOLS};

/// A family with its curated tools for each capability.
#[derive(Clone, Copy)]
pub struct CuratedFamily {
    /// Tools the audit phase runs.
    pub audit: &'static [&'static str],
    /// Tools the format phase runs.
    pub format: &'static [&'static str],
    /// The family id.
    pub id: &'static str,
    /// Tools the lint phase runs.
    pub lint: &'static [&'static str],
    /// Tools the typecheck phase runs.
    pub typecheck: &'static [&'static str],
}

/// Two tools in one family that must not both be selected.
pub struct Overlap {
    /// The capability class the tools share.
    pub class: &'static str,
    /// The concern the two tools address.
    pub concern: &'static str,
    /// The family the overlap applies to.
    pub family: &'static str,
    /// The two tools and the capability each one belongs to.
    pub tools: [(&'static str, &'static str); 2],
}

/// The tools selected for one family, per capability.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FamilySelection {
    /// Selected audit tools.
    pub audit: Vec<String>,
    /// Selected format tools.
    pub format: Vec<String>,
    /// Selected lint tools.
    pub lint: Vec<String>,
    /// Selected typecheck tools.
    pub typecheck: Vec<String>,
}

impl FamilySelection {
    fn capability(&self, name: &str) -> &[String] {
        match name {
            "lint" => &self.lint,
            "format" => &self.format,
            "typecheck" => &self.typecheck,
            _ => &self.audit,
        }
    }
}

/// The effective selection for a workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    /// Ids of families that were turned off.
    pub disabled: BTreeSet<String>,
    /// Label patterns dx leaves out.
    pub exclude: Vec<String>,
    /// Selected tools for each enabled family, by id.
    pub families: BTreeMap<String, FamilySelection>,
}

/// Why the tool selection in dx.toml cannot be used.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SelectionProblem {
    #[error(
        "family `{family}` mixes `+`/`-` entries with plain tool names in `{tool}`; \
         use either a full list or only `+tool` and `-tool` entries"
    )]
    /// A family mixes edit entries with plain tool names.
    MixedEdit {
        /// Family concerned.
        family: String,
        /// Tool concerned.
        tool: String,
    },
    #[error(
        "family `{family}` gives class `{class}` two owners for `{concern}`: `{first}` and `{second}`; \
         select one of them"
    )]
    /// Two tools own the same concern of a class.
    OverlappingTools {
        /// Class concerned.
        class: String,
        /// Concern both tools own.
        concern: String,
        /// Family concerned.
        family: String,
        /// First tool that owns the concern.
        first: String,
        /// Second tool that owns the concern.
        second: String,
    },
    /// The family is not known.
    #[error("unknown family `{family}` in dx.toml{}", suggestion(.hint))]
    UnknownFamily {
        /// Family concerned.
        family: String,
        /// Closest known name, if any.
        hint: Option<String>,
    },
    /// The tool is not known for the family.
    #[error("unknown tool `{tool}` for family `{family}` in dx.toml{}", suggestion(.hint))]
    UnknownTool {
        /// Family concerned.
        family: String,
        /// Closest known name, if any.
        hint: Option<String>,
        /// Tool concerned.
        tool: String,
    },
}

fn suggestion(closest: &Option<String>) -> String {
    match closest {
        Some(name) => format!("; did you mean `{name}`?"),
        None => String::new(),
    }
}

fn closest(name: &str, candidates: impl Iterator<Item = &'static str>) -> Option<String> {
    let limit = (name.len() / 3).max(2);
    candidates
        .map(|candidate| (distance(name, candidate), candidate))
        .filter(|(distance, _)| *distance <= limit)
        .min()
        .map(|(_, candidate)| candidate.to_owned())
}

fn distance(source: &str, target: &str) -> usize {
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

fn check_known(family: &str, tool: &str) -> Result<(), SelectionProblem> {
    if TOOLS.contains(&tool) {
        return Ok(());
    }
    Err(SelectionProblem::UnknownTool {
        family: family.to_owned(),
        hint: closest(tool, TOOLS.iter().copied()),
        tool: tool.to_owned(),
    })
}

fn pick(
    family: &str,
    own: &Option<Vec<String>>,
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
        tools.clone()
    } else if edits == tools.len() {
        let mut picked = owned(base);
        for edit in tools {
            let name = edit.get(1..).unwrap_or_default();
            check_known(family, name)?;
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
    for tool in &picked {
        check_known(family, tool)?;
    }
    picked.retain(|tool| !skip.contains(tool));
    let mut seen = BTreeSet::new();
    picked.retain(|tool| seen.insert(tool.clone()));
    Ok(picked)
}

fn apply(
    curated: &CuratedFamily,
    overrides: Option<&FamilyConfig>,
    skip: &[String],
) -> Result<FamilySelection, SelectionProblem> {
    let defaults = FamilyConfig::default();
    let over = overrides.unwrap_or(&defaults);
    let id = curated.id;
    Ok(FamilySelection {
        audit: pick(id, &over.audit, curated.audit, skip)?,
        format: pick(id, &over.format, curated.format, skip)?,
        lint: pick(id, &over.lint, curated.lint, skip)?,
        typecheck: pick(id, &over.typecheck, curated.typecheck, skip)?,
    })
}

/// Resolves the tool selection for `config`, or the curated defaults when there is none.
pub fn effective(config: Option<&DxConfig>) -> Result<Selection, SelectionProblem> {
    let skip = config
        .map(|loaded| loaded.skip_tools.as_slice())
        .unwrap_or(&[]);
    for tool in skip {
        check_known("skip_tools", tool)?;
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
        .map(|id| CuratedFamily {
            audit: &[],
            format: &[],
            id,
            lint: &[],
            typecheck: &[],
        });
    for curated in FAMILIES.iter().copied().chain(opt_in) {
        let over = config.and_then(|loaded| loaded.families.get(curated.id));
        let selection = apply(&curated, over, skip)?;
        if over.is_some_and(|over| over.disabled) {
            disabled.insert(curated.id.to_owned());
        } else {
            families.insert(curated.id.to_owned(), selection);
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
