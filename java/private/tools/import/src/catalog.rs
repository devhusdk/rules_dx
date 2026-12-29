use crate::bundles::Bundles;
use crate::merge::Entry;
use crate::projects::Key;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use dx_manifest::{
    CatalogBundle, CatalogLibrary, amend_catalog, catalog_words, is_catalog_alias,
    long_catalog_alias,
};
use serde_json::json;

fn quoted(text: &str) -> String {
    json!(text).to_string()
}

fn names(wanted: &[(String, String)]) -> Vec<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (short, _) in wanted {
        let seen = count.entry(short).or_default();
        *seen = seen.saturating_add(1);
    }
    let mut taken = BTreeSet::new();
    wanted
        .iter()
        .map(|(short, long)| {
            let base = if is_catalog_alias(short) && count.get(short.as_str()) == Some(&1) {
                short
            } else {
                long
            };
            let mut name = base.clone();
            let mut next = 2u32;
            while !taken.insert(name.clone()) {
                name = format!("{base}-{next}");
                next = next.saturating_add(1);
            }
            name
        })
        .collect()
}

fn alias(key: &Key) -> (String, String) {
    let (group, artifact) = key.module.split_once(':').unwrap_or(("", &key.module));
    let parts = [
        Some(artifact),
        key.classifier.as_deref(),
        key.packaging.as_deref(),
    ];
    let short = catalog_words(&parts.into_iter().flatten().collect::<Vec<_>>().join("-"));
    let long = long_catalog_alias(group, &short);
    (short, long)
}

fn shared_name(group: &str, artifacts: &[String]) -> (String, String) {
    let long = catalog_words(group);
    let mut words = artifacts.iter().map(|artifact| artifact.split('-'));
    let mut prefix: Vec<&str> = words.next().into_iter().flatten().collect();
    for other in words {
        let same = prefix
            .iter()
            .zip(other)
            .take_while(|(left, right)| *left == right);
        prefix.truncate(same.count());
    }
    let short = if prefix.is_empty() {
        long.clone()
    } else {
        prefix.join("-")
    };
    (short, long)
}

pub(crate) fn text(entries: &[Entry], bundles: &Bundles, excluded: &[String]) -> String {
    let mut shared: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    for entry in entries {
        if let Some((group, artifact)) = entry.key.module.split_once(':') {
            shared
                .entry((group, &entry.version))
                .or_default()
                .push(catalog_words(artifact));
        }
    }
    shared.retain(|_, artifacts| artifacts.len() > 1);
    let wanted: Vec<_> = shared
        .iter()
        .map(|((group, _), artifacts)| shared_name(group, artifacts))
        .collect();
    let references: BTreeMap<(&str, &str), String> =
        shared.into_keys().zip(names(&wanted)).collect();
    let versions: BTreeMap<&str, &str> = references
        .iter()
        .map(|((_, version), name)| (name.as_str(), *version))
        .collect();
    let aliases = names(
        &entries
            .iter()
            .map(|entry| alias(&entry.key))
            .collect::<Vec<_>>(),
    );
    let members: Vec<(&String, Vec<String>)> = bundles
        .iter()
        .map(|(name, members)| {
            let mut listed: Vec<String> = members
                .iter()
                .filter_map(|&member| aliases.get(member))
                .map(|alias| quoted(alias))
                .collect();
            listed.sort();
            (name, listed)
        })
        .collect();
    let libraries: BTreeMap<String, String> = aliases
        .into_iter()
        .zip(entries)
        .map(|(name, entry)| (name, library(entry, &references)))
        .collect();
    let mut out = String::new();
    if !excluded.is_empty() {
        let listed: Vec<String> = excluded.iter().map(|module| quoted(module)).collect();
        let _written = writeln!(out, "excluded_artifacts = [{}]\n", listed.join(", "));
    }
    if !versions.is_empty() {
        out.push_str("[versions]\n");
        for (name, version) in versions {
            let _written = writeln!(out, "{name} = {}", quoted(version));
        }
        out.push('\n');
    }
    out.push_str("[libraries]\n");
    for (name, library) in libraries {
        let _written = writeln!(out, "{name} = {library}");
    }
    if !members.is_empty() {
        out.push_str("\n[bundles]\n");
        for (name, listed) in members {
            let _written = writeln!(out, "{name} = [{}]", listed.join(", "));
        }
    }
    out
}

fn library(entry: &Entry, references: &BTreeMap<(&str, &str), String>) -> String {
    let group = entry.key.module.split(':').next().unwrap_or_default();
    let shared = references.get(&(group, entry.version.as_str()));
    let fields = fields(entry)
        .into_iter()
        .map(|(name, value)| match (name, shared) {
            ("version", Some(reference)) => format!("version.ref = {}", quoted(reference)),
            _ => format!("{name} = {}", quoted(&value)),
        });
    let module = format!("module = {}", quoted(&entry.key.module));
    let all: Vec<String> = core::iter::once(module).chain(fields).collect();
    format!("{{ {} }}", all.join(", "))
}

fn fields(entry: &Entry) -> Vec<(&'static str, String)> {
    let mut fields = vec![("version", entry.version.clone())];
    if entry.bom {
        fields.push(("is_bom", "true".to_owned()));
    }
    if let Some(classifier) = entry.key.classifier.as_deref() {
        fields.push(("classifier", classifier.to_owned()));
    }
    if let Some(packaging) = entry.key.packaging.as_deref() {
        fields.push(("package", packaging.to_owned()));
    }
    if !entry.exclusions.is_empty() {
        let names: Vec<String> = entry
            .exclusions
            .iter()
            .map(|exclusion| format!("'{exclusion}'"))
            .collect();
        fields.push(("exclusions", format!("[{}]", names.join(", "))));
    }
    fields
}

pub(crate) fn amended(
    existing: &str,
    entries: &[Entry],
    bundles: &Bundles,
    excluded: &[String],
) -> Result<String, dx_manifest::Error> {
    let wanted: Vec<CatalogLibrary> = entries
        .iter()
        .map(|entry| CatalogLibrary {
            module: entry.key.module.clone(),
            fields: fields(entry),
            pinned: entry.pinned,
        })
        .collect();
    let named: Vec<CatalogBundle> = bundles
        .iter()
        .map(|(name, members)| CatalogBundle {
            name: name.clone(),
            members: members.clone(),
        })
        .collect();
    amend_catalog(existing, &wanted, &named, excluded)
}
