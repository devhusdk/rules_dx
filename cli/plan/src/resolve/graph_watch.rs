use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

const TREE: &str = "TREE";
const DIR: &str = "DIR";
const MISSING: &str = "ENOENT";

pub(crate) struct Marker {
    fresh: bool,
    lines: Vec<(String, String)>,
}

pub(crate) fn markers(output_base: &Path, since: SystemTime) -> BTreeMap<String, Marker> {
    let Ok(entries) = fs::read_dir(output_base.join("external")) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let repo = name.strip_prefix('@')?.strip_suffix(".marker")?.to_owned();
            let text = fs::read_to_string(entry.path()).ok()?;
            let lines = watches(&text);
            if lines.is_empty() {
                return None;
            }
            let fresh = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified >= since);
            Some((repo, Marker { fresh, lines }))
        })
        .collect()
}

fn watches(marker: &str) -> Vec<(String, String)> {
    let lines: Vec<(&str, &str)> = marker
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (key, value) = line.split_once(' ')?;
            let (kind, path) = key.split_once(":@@//")?;
            match kind {
                "FILE" => Some((path, value)),
                "DIRENTS" | "DIRTREE" => Some((path, TREE)),
                _ => None,
            }
        })
        .collect();
    let trees: BTreeSet<&str> = lines
        .iter()
        .filter(|(_, value)| *value == TREE)
        .map(|(path, _)| *path)
        .collect();
    let covered = |path: &str, itself: bool| {
        trees
            .iter()
            .any(|tree| (itself || *tree != path) && under(path, tree))
    };
    let mut kept: Vec<(String, String)> = lines
        .into_iter()
        .filter(|(path, value)| match *value {
            TREE => !covered(path, false),
            DIR => !covered(path, true),
            _ => true,
        })
        .map(|(path, value)| (path.to_owned(), value.to_owned()))
        .collect();
    kept.sort();
    kept.dedup();
    kept
}

pub(crate) fn merged(
    seed: &str,
    markers: &BTreeMap<String, Marker>,
    refreshed: &BTreeSet<String>,
) -> String {
    let mut repos: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for (repo, path, value) in entries(seed) {
        repos.entry(repo).or_default().push((path, value));
    }
    for (repo, marker) in markers {
        if marker.fresh || refreshed.contains(repo) || !repos.contains_key(repo.as_str()) {
            let lines = marker
                .lines
                .iter()
                .map(|(path, value)| (path.as_str(), value.as_str()))
                .collect();
            let _previous = repos.insert(repo, lines);
        }
    }
    repos
        .iter()
        .flat_map(|(repo, lines)| {
            lines
                .iter()
                .map(move |(path, value)| format!("{repo} {path} {value}\n"))
        })
        .collect()
}

pub(crate) fn changed(watched: &str, moved: &[&str], workspace: &Path) -> BTreeSet<String> {
    entries(watched)
        .filter(|(_, path, value)| {
            let path = unescaped(path);
            if *value == TREE {
                moved.iter().any(|name| under(name, &path))
            } else {
                current(&workspace.join(&path)) != unescaped(value)
            }
        })
        .map(|(repo, _, _)| repo.to_owned())
        .collect()
}

fn entries(watched: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    watched.lines().filter_map(|line| {
        let mut parts = line.splitn(3, ' ');
        Some((parts.next()?, parts.next()?, parts.next()?))
    })
}

fn under(path: &str, dir: &str) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn current(path: &Path) -> String {
    match fs::metadata(path) {
        Ok(meta) if meta.is_dir() => DIR.to_owned(),
        Ok(_) => fs::read(path)
            .map(|bytes| dx_digest::sha256_hex(&bytes))
            .unwrap_or_default(),
        Err(_) => MISSING.to_owned(),
    }
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(next) = chars.next() {
        if next != '\\' {
            out.push(next);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}
