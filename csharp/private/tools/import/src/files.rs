use alloc::collections::BTreeSet;
use std::path::Path;

use crate::evaluate::{Evaluation, Item, Items};

pub(crate) const RESX: &str = ".resx";

#[derive(Default)]
pub(crate) struct Copied {
    pub(crate) elsewhere: Vec<String>,
    pub(crate) kept: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Embedded {
    pub(crate) resources: Vec<String>,
    pub(crate) unnamed: Vec<String>,
}

fn slashed(path: &str) -> String {
    path.replace('\\', "/")
}

fn is_kept(project: &Path, item: &Item, path: &str) -> bool {
    let is_inside = !path.starts_with('/') && path.split('/').all(|part| part != "..");
    let link = slashed(&item.link);
    is_inside && (link.is_empty() || link == path) && project.join(path).is_file()
}

pub(crate) fn copied(project: &Path, items: &Items) -> Copied {
    let mut found = Copied::default();
    let mut seen = BTreeSet::new();
    for item in items.none.iter().chain(&items.content) {
        let when = item.copy_to_output_directory.as_str();
        let path = slashed(&item.identity);
        if when.is_empty() || when.eq_ignore_ascii_case("never") || !seen.insert(path.clone()) {
            continue;
        }
        if is_kept(project, item, &path) {
            found.kept.push(path);
        } else {
            found.elsewhere.push(path);
        }
    }
    found.kept.sort();
    found
}

fn is_identifier(name: &str) -> bool {
    name.starts_with(|first: char| first == '_' || first.is_alphabetic())
        && name
            .chars()
            .all(|letter| letter == '_' || letter.is_alphanumeric())
}

fn may_have_culture(name: &str) -> bool {
    let mut parts = name.rsplit('.').skip(1);
    let last = parts.next().unwrap_or_default();
    let language = last.split('-').next().unwrap_or_default();
    parts.next().is_some()
        && (2..=3).contains(&language.len())
        && language.chars().all(|letter| letter.is_ascii_alphabetic())
}

fn keeps_its_name(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    (dir.is_empty() || dir.split(['/', '.']).all(is_identifier)) && !may_have_culture(name)
}

pub(crate) fn embedded(project: &Path, evaluation: &Evaluation) -> Embedded {
    let properties = &evaluation.properties;
    let is_named_alike = properties.root_namespace == properties.assembly_name;
    let mut found = Embedded::default();
    let mut seen = BTreeSet::new();
    for item in &evaluation.items.embedded {
        let path = slashed(&item.identity);
        if !seen.insert(path.clone()) {
            continue;
        }
        let is_named =
            path.to_ascii_lowercase().ends_with(RESX) || is_named_alike && keeps_its_name(&path);
        if is_named && item.logical_name.is_empty() && is_kept(project, item, &path) {
            found.resources.push(path);
        } else {
            found.unnamed.push(path);
        }
    }
    found.resources.sort();
    found
}

pub(crate) fn usings(items: &[Item]) -> impl Iterator<Item = String> {
    items.iter().map(|item| {
        let name = &item.identity;
        if !item.alias.is_empty() {
            format!("global using {} = {name};", item.alias)
        } else if item.is_static.eq_ignore_ascii_case("true") {
            format!("global using static {name};")
        } else {
            format!("global using {name};")
        }
    })
}
