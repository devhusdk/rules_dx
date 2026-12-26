use crate::html::to_markdown;
use crate::markdown::code;
use crate::module::{Param, Symbol, exported, type_name};
use crate::{ApiError, Group};
use alloc::collections::btree_map::Entry;
use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use stardoc_output_proto::stardoc_output::{AttributeType, ModuleInfo};

type Names = BTreeMap<String, Vec<String>>;
type Pairs = BTreeMap<String, BTreeMap<String, String>>;

pub(crate) type Mapping = BTreeMap<String, Pairs>;

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Override {
    pub(crate) attribute: String,
    #[serde(default)]
    pub(crate) default: Option<String>,
    #[serde(default)]
    pub(crate) doc: Option<String>,
    #[serde(default)]
    pub(crate) note: Option<String>,
    #[serde(default)]
    pub(crate) required: Option<bool>,
    pub(crate) rules: Vec<String>,
    #[serde(default, rename = "type")]
    pub(crate) type_name: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Notes {
    pub(crate) also: Names,
    pub(crate) internal: Names,
    pub(crate) not_taken: BTreeMap<String, Names>,
    pub(crate) not_wrapped: Pairs,
    pub(crate) overrides: BTreeMap<String, Vec<Override>>,
}

#[derive(Debug, Default)]
pub(crate) struct Upstream {
    pub(crate) mapping: Mapping,
    pub(crate) module: ModuleInfo,
    pub(crate) notes: Notes,
}

#[derive(Debug)]
pub(crate) struct Origin {
    pub(crate) load: String,
    pub(crate) name: String,
}

impl Origin {
    pub(crate) fn repository(&self) -> &str {
        let load = self.load.trim_start_matches('@');
        load.split_once("//").map_or(load, |(name, _)| name)
    }
}

#[derive(Debug)]
pub(crate) struct Forwarded {
    pub(crate) origins: Vec<Origin>,
    pub(crate) params: Vec<Param>,
}

fn stale(name: &str, reason: &'static str) -> ApiError {
    ApiError::StaleUpstream {
        name: name.to_owned(),
        reason,
    }
}

pub(crate) fn join(groups: &mut [Group<'_>], upstream: &Upstream) -> Result<(), ApiError> {
    let rules = rules(upstream)?;
    let mut used: BTreeSet<&str> = BTreeSet::new();
    let mut wanted = wanted(upstream)?;
    let mut not_taken: BTreeMap<(&str, &str), &Vec<String>> = upstream
        .notes
        .not_taken
        .iter()
        .flat_map(|(file, names)| {
            names
                .iter()
                .map(|(name, attributes)| ((file.as_str(), name.as_str()), attributes))
        })
        .collect();
    let mut overrides = overrides(upstream);
    for symbol in groups.iter_mut().flat_map(|group| &mut group.symbols) {
        let key = (symbol.file.trim_start_matches("@rules_dx"), &*symbol.name);
        let Some(origins) = wanted.remove(&key) else {
            continue;
        };
        if symbol.rest.is_none() {
            continue;
        }
        let dropped = not_taken.remove(&key).map_or(&[][..], Vec::as_slice);
        let changed = overrides.remove(&key).unwrap_or_default();
        for origin in &origins {
            let Some((name, _)) = rules.get_key_value(origin.name.as_str()) else {
                return Err(stale(
                    &origin.name,
                    "is mapped, but upstream_rules.bzl does not export it",
                ));
            };
            let _new: bool = used.insert(name);
            used.extend(also(upstream, name));
        }
        let mut params = merged(symbol, &origins, &rules, upstream, dropped)?;
        for change in changed {
            apply(&mut params, change)?;
        }
        params.sort_by_key(|param| !param.required);
        symbol.forwarded = Some(Forwarded { origins, params });
    }
    if let Some((_, name)) = wanted
        .keys()
        .chain(not_taken.keys())
        .chain(overrides.keys())
        .next()
    {
        return Err(stale(name, "takes no upstream attributes"));
    }
    if let Some(name) = rules.keys().find(|name| !used.contains(*name)) {
        return Err(stale(
            name,
            "is exported, but no rule passes attributes on to it",
        ));
    }
    Ok(())
}

fn overrides(upstream: &Upstream) -> BTreeMap<(&str, &str), Vec<&Override>> {
    let mut overrides: BTreeMap<(&str, &str), Vec<&Override>> = BTreeMap::new();
    for (file, changes) in &upstream.notes.overrides {
        for change in changes {
            for rule in &change.rules {
                overrides.entry((file, rule)).or_default().push(change);
            }
        }
    }
    overrides
}

fn apply(params: &mut [Param], change: &Override) -> Result<(), ApiError> {
    let param = params
        .iter_mut()
        .find(|param| param.name == change.attribute)
        .ok_or_else(|| {
            stale(
                &change.attribute,
                "is overridden, but the rule does not take it from upstream",
            )
        })?;
    if let Some(name) = &change.type_name {
        let kind = AttributeType::from_str_name(name)
            .ok_or_else(|| stale(name, "is not an attribute type"))?;
        param.kind = Some(type_name(kind));
    }
    if let Some(default) = &change.default {
        param.default.clone_from(default);
    }
    if let Some(required) = change.required {
        param.required = required;
    }
    if let Some(doc) = &change.doc {
        param.doc.clone_from(doc);
    }
    if let Some(note) = &change.note {
        let doc = format!("{note} {}", param.doc);
        doc.trim_end().clone_into(&mut param.doc);
    }
    Ok(())
}

fn also<'notes>(upstream: &'notes Upstream, name: &str) -> impl Iterator<Item = &'notes str> {
    upstream
        .notes
        .also
        .get(name)
        .into_iter()
        .flatten()
        .map(String::as_str)
}

fn rules(upstream: &Upstream) -> Result<BTreeMap<&str, Vec<Param>>, ApiError> {
    let mut rules: BTreeMap<&str, Vec<Param>> = exported(&upstream.module)
        .map(|(name, mut params)| {
            for param in &mut params {
                param.doc = to_markdown(&param.doc);
            }
            (name, params)
        })
        .collect();
    for (name, attributes) in &upstream.notes.internal {
        let params = rules
            .get_mut(name.as_str())
            .ok_or_else(|| stale(name, "has internal attributes, but is not exported"))?;
        for attribute in attributes {
            remove(params, attribute)?;
        }
    }
    let named = upstream
        .notes
        .also
        .iter()
        .flat_map(|(name, others)| others.iter().chain([name]));
    for name in named {
        if !rules.contains_key(name.as_str()) {
            return Err(stale(name, "shares attributes, but is not exported"));
        }
    }
    Ok(rules)
}

fn remove(params: &mut Vec<Param>, attribute: &str) -> Result<(), ApiError> {
    let index = params
        .iter()
        .position(|param| param.name == attribute)
        .ok_or_else(|| stale(attribute, "is left out, but the rule does not have it"))?;
    let _removed: Param = params.remove(index);
    Ok(())
}

fn wanted(upstream: &Upstream) -> Result<BTreeMap<(&str, &str), Vec<Origin>>, ApiError> {
    let mut wanted: BTreeMap<(&str, &str), Vec<Origin>> = BTreeMap::new();
    let mut not_wrapped: BTreeSet<(&str, &str, &str)> = upstream
        .notes
        .not_wrapped
        .iter()
        .flat_map(|(file, pairs)| {
            pairs
                .iter()
                .map(|(name, dx)| (file.as_str(), name.as_str(), dx.as_str()))
        })
        .collect();
    for (load, files) in &upstream.mapping {
        for (file, pairs) in files {
            for (name, dx) in pairs {
                if not_wrapped.remove(&(file, name, dx)) {
                    continue;
                }
                let origins = wanted.entry((file, dx)).or_default();
                if origins.iter().all(|origin| origin.name != *name) {
                    origins.push(Origin {
                        load: load.clone(),
                        name: name.clone(),
                    });
                }
            }
        }
    }
    not_wrapped.first().map_or(Ok(wanted), |&(_, name, _)| {
        Err(stale(name, "is listed as not wrapped, but is not mapped"))
    })
}

fn accepted(name: &str, rules: &BTreeMap<&str, Vec<Param>>, upstream: &Upstream) -> Vec<Param> {
    let mut accepted: Vec<Param> = Vec::new();
    for param in iter::once(name)
        .chain(also(upstream, name))
        .filter_map(|rule| rules.get(rule))
        .flatten()
    {
        if let Some(known) = accepted.iter_mut().find(|known| known.name == param.name) {
            known.kind = known.kind.or(param.kind);
            if known.doc.is_empty() {
                known.doc.clone_from(&param.doc);
            }
        } else {
            accepted.push(param.clone());
        }
    }
    accepted
}

fn merged(
    symbol: &Symbol,
    origins: &[Origin],
    rules: &BTreeMap<&str, Vec<Param>>,
    upstream: &Upstream,
    dropped: &[String],
) -> Result<Vec<Param>, ApiError> {
    let mut takers: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut params: Vec<Param> = Vec::new();
    for origin in origins {
        for param in accepted(&origin.name, rules, upstream) {
            if symbol.params.iter().any(|own| own.name == param.name) {
                continue;
            }
            match takers.entry(param.name.clone()) {
                Entry::Occupied(mut entry) => entry.get_mut().push(&origin.name),
                Entry::Vacant(entry) => {
                    let _names: &mut Vec<&str> = entry.insert(vec![&origin.name]);
                    params.push(param);
                }
            }
        }
    }
    for attribute in dropped {
        remove(&mut params, attribute)?;
    }
    let typed = params.iter().any(|param| param.kind.is_some());
    for param in &mut params {
        if typed {
            param.kind = param.kind.or(Some("value"));
        }
        if let Some(names) = takers
            .get(&param.name)
            .filter(|names| names.len() < origins.len())
        {
            let names: Vec<String> = names.iter().map(|name| code(name)).collect();
            param.doc = format!("Only for {}. {}", names.join(" and "), param.doc);
        }
    }
    Ok(params)
}
