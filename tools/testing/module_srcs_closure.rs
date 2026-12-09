extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Bzl {
    pub package: String,
    pub path: String,
}

pub(crate) fn resolve(label: &str, current: &str) -> Result<Option<Bzl>, String> {
    let local = if let Some(rest) = label.strip_prefix("@rules_dx//") {
        format!("//{rest}")
    } else if let Some(rest) = label.strip_prefix("@//") {
        format!("//{rest}")
    } else if label.starts_with('@') {
        return Ok(None);
    } else {
        label.to_owned()
    };
    let (package, name) = match local.strip_prefix("//") {
        Some(rest) => {
            let (package, name) = rest
                .split_once(':')
                .ok_or_else(|| format!("load label {label} names no file"))?;
            (package.to_owned(), name.to_owned())
        }
        None => (
            current.to_owned(),
            local.strip_prefix(':').unwrap_or(&local).to_owned(),
        ),
    };
    let path = if package.is_empty() {
        name
    } else {
        format!("{package}/{name}")
    };
    Ok(Some(Bzl { package, path }))
}

pub(crate) fn loads(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices("load(") {
        let line_start = text
            .get(..start)
            .unwrap_or_default()
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let prefix = text.get(line_start..start).unwrap_or_default();
        if !prefix.trim().is_empty() {
            continue;
        }
        let rest = text
            .get(start + "load(".len()..)
            .unwrap_or_default()
            .trim_start();
        let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else {
            continue;
        };
        let body = rest.get(1..).unwrap_or_default();
        if let Some(end) = body.find(quote) {
            found.push(body.get(..end).unwrap_or_default().to_owned());
        }
    }
    found
}

pub(crate) fn in_runfiles(rel: &str) -> Option<PathBuf> {
    dx_testing::rlocation(&dx_testing::rlocation_key(rel))
        .ok()
        .filter(|path| path.is_file())
}

fn generated(label: &str) -> bool {
    label.contains('{') || label == "//:tool_paths.bzl"
}

pub(crate) fn missing_from_runfiles(entries: Vec<(Bzl, String)>) -> Vec<String> {
    let mut queue = entries;
    let mut seen = BTreeSet::new();
    let mut missing = BTreeMap::new();
    while let Some((bzl, loader)) = queue.pop() {
        if !seen.insert(bzl.clone()) {
            continue;
        }
        let build = ["BUILD.bazel", "BUILD"]
            .iter()
            .map(|name| {
                if bzl.package.is_empty() {
                    (*name).to_owned()
                } else {
                    format!("{}/{name}", bzl.package)
                }
            })
            .find(|rel| in_runfiles(rel).is_some());
        if build.is_none() {
            let _unused = missing
                .entry(format!("{}/BUILD.bazel", bzl.package))
                .or_insert_with(|| format!("the package of {}", bzl.path));
        }
        let Some(path) = in_runfiles(&bzl.path) else {
            let _unused = missing.entry(bzl.path.clone()).or_insert(loader);
            continue;
        };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                let _unused = missing
                    .entry(path.display().to_string())
                    .or_insert_with(|| format!("{loader}, unreadable: {error}"));
                continue;
            }
        };
        for label in loads(&text) {
            if generated(&label) {
                continue;
            }
            match resolve(&label, &bzl.package) {
                Ok(Some(next)) => queue.push((next, bzl.path.clone())),
                Ok(None) => {}
                Err(error) => {
                    let _unused = missing
                        .entry(label.clone())
                        .or_insert_with(|| format!("{}: {error}", bzl.path));
                }
            }
        }
    }
    missing
        .iter()
        .map(|(file, loader)| format!("{file} (needed by {loader})"))
        .collect()
}
