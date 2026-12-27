use crate::merge::Entry;
use crate::projects::Key;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use serde_json::json;

const RESERVED: [&str; 6] = [
    "bundles",
    "class",
    "convention",
    "extensions",
    "plugins",
    "versions",
];

fn clean(text: &str) -> String {
    text.to_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn allowed(alias: &str) -> bool {
    alias.len() > 1
        && alias.starts_with(|character: char| character.is_ascii_lowercase())
        && alias
            .split('-')
            .next()
            .is_some_and(|first| !RESERVED.contains(&first))
}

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
            let base = if allowed(short) && count.get(short.as_str()) == Some(&1) {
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
    let short = clean(&parts.into_iter().flatten().collect::<Vec<_>>().join("-"));
    let long = clean(&format!("{group}-{short}"));
    (
        short,
        if allowed(&long) {
            long
        } else {
            format!("lib-{long}")
        },
    )
}

fn shared_name(group: &str, artifacts: &[String]) -> (String, String) {
    let long = clean(group);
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

pub(crate) fn text(entries: &[Entry]) -> String {
    let mut shared: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    for entry in entries {
        if let Some((group, artifact)) = entry.key.module.split_once(':') {
            shared
                .entry((group, &entry.version))
                .or_default()
                .push(clean(artifact));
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
    let libraries: BTreeMap<String, String> = aliases
        .into_iter()
        .zip(entries)
        .map(|(name, entry)| (name, library(entry, &references)))
        .collect();
    let mut out = String::new();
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
    out
}

fn library(entry: &Entry, references: &BTreeMap<(&str, &str), String>) -> String {
    let group = entry.key.module.split(':').next().unwrap_or_default();
    let version = references
        .get(&(group, entry.version.as_str()))
        .map_or_else(
            || format!("version = {}", quoted(&entry.version)),
            |name| format!("version.ref = {}", quoted(name)),
        );
    let mut fields = vec![format!("module = {}", quoted(&entry.key.module)), version];
    if entry.bom {
        fields.push("is_bom = \"true\"".to_owned());
    }
    if let Some(classifier) = entry.key.classifier.as_deref() {
        fields.push(format!("classifier = {}", quoted(classifier)));
    }
    if let Some(packaging) = entry.key.packaging.as_deref() {
        fields.push(format!("package = {}", quoted(packaging)));
    }
    if !entry.exclusions.is_empty() {
        let names: Vec<String> = entry
            .exclusions
            .iter()
            .map(|exclusion| format!("'{exclusion}'"))
            .collect();
        fields.push(format!(
            "exclusions = {}",
            quoted(&format!("[{}]", names.join(", ")))
        ));
    }
    format!("{{ {} }}", fields.join(", "))
}
