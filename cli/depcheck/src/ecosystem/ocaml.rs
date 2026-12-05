//! Dependency parsing for the ocaml ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

const TOOLS: [&str; 8] = [
    "ocaml",
    "dune",
    "odoc",
    "ocamlformat",
    "ocamlfind",
    "ocaml-lsp-server",
    "merlin",
    "utop",
];

/// Parses the ocaml manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_ocaml_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let mut deps = BTreeMap::new();
    for (key, optional) in [("depends", false), ("depopts", true)] {
        for (name, filter) in list_entries(&text, key) {
            if TOOLS.contains(&name.as_str()) {
                continue;
            }
            let category = if has_flag(&filter, &["with-test", "with-dev-setup", "with-doc"]) {
                "dev"
            } else if has_flag(&filter, &["build"]) {
                "build"
            } else {
                "prod"
            };
            put(
                &mut deps,
                name.clone(),
                DepInfo {
                    category: category.to_owned(),
                    optional,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name,
                    sha256: String::new(),
                    spec: opam_spec(&filter),
                },
            );
        }
    }
    Ok(deps)
}

/// Parses the ocaml lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_ocaml_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let version_re = Regex::new(r#"=\s*"([^"]+)""#).map_err(DepcheckError::LockRegex)?;
    Ok(list_entries(&text, "depends")
        .into_iter()
        .map(|(name, filter)| {
            let version = version_re
                .captures(&filter)
                .map_or(String::new(), |caps| caps[1].to_owned());
            (name, version)
        })
        .collect())
}

fn list_entries(source: &str, key: &str) -> Vec<(String, String)> {
    let text = strip_comments(source);
    let Some(list) = find_list(&text, key).and_then(|start| text.get(start..)) else {
        return Vec::new();
    };
    let chars: Vec<char> = list.chars().collect();
    let mut out = Vec::new();
    let mut rest = chars.as_slice();
    while let Some((&first, tail)) = rest.split_first() {
        if first == ']' {
            break;
        }
        if first != '"' {
            rest = tail;
            continue;
        }
        let name_len = tail.iter().position(|&ch| ch == '"').unwrap_or(tail.len());
        let (name_chars, after) = tail.split_at_checked(name_len).unwrap_or((tail, &[]));
        let name: String = name_chars.iter().collect();
        rest = after.get(1..).unwrap_or_default();
        let look = rest
            .iter()
            .position(|ch| !ch.is_whitespace())
            .and_then(|ws| rest.get(ws..))
            .unwrap_or_default();
        let mut filter = String::new();
        if look.first() == Some(&'{') {
            let mut depth = 0usize;
            let close = look
                .iter()
                .position(|&ch| {
                    match ch {
                        '{' => depth = depth.saturating_add(1),
                        '}' => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    ch == '}' && depth == 0
                })
                .unwrap_or(look.len());
            filter = look.get(1..close).unwrap_or_default().iter().collect();
            rest = look.get(close.saturating_add(1)..).unwrap_or_default();
        }
        out.push((name, filter));
    }
    out
}

fn find_list(text: &str, key: &str) -> Option<usize> {
    let re = Regex::new(&format!(r"(?m)^\s*{}\s*:\s*\[", regex::escape(key))).ok()?;
    re.find(text).map(|found| found.end())
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| line.split_once('#').map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_flag(filter: &str, flags: &[&str]) -> bool {
    filter
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '-'))
        .any(|word| flags.contains(&word))
}

fn opam_spec(filter: &str) -> String {
    let Ok(re) = Regex::new(r#"(>=|<=|!=|<|>|=)\s*"([^"]+)""#) else {
        return "*".to_owned();
    };
    let parts: Vec<String> = re
        .captures_iter(filter)
        .map(|caps| match &caps[1] {
            "=" => format!("== {}", &caps[2]),
            op => format!("{op} {}", &caps[2]),
        })
        .collect();
    if parts.is_empty() {
        "*".to_owned()
    } else {
        parts.join(", ")
    }
}
