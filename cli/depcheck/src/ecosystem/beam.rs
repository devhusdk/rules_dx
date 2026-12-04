//! Dependency parsing for the beam ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::normalize_lower;

fn dep_info(raw: &str, spec: &str, category: &str, optional: bool) -> DepInfo {
    DepInfo {
        spec: if spec.trim().is_empty() || spec.contains(" or ") {
            "*".to_owned()
        } else {
            spec.trim().to_owned()
        },
        category: category.to_owned(),
        optional,
        platform: false,
        raw: raw.to_owned(),
        peer: false,
        sha256: String::new(),
        package: String::new(),
    }
}

fn mix_deps_block(text: &str) -> Option<String> {
    let head = Regex::new(r"(?m)^\s*defp?\s+deps(?:\(\s*\))?\s+do\b").ok()?;
    let start = head.find(text)?.end();
    let mut block = String::new();
    for line in text.get(start..)?.lines() {
        if line.trim() == "end" {
            break;
        }
        block.push_str(line);
        block.push('\n');
    }
    Some(block)
}

/// Parses the elixir manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_elixir_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let entry_re = Regex::new(r#"\{\s*:([A-Za-z_][A-Za-z0-9_]*)\s*(?:,\s*"([^"]*)")?([^{}]*)\}"#)
        .map_err(DepcheckError::ManifestRegex)?;
    let optional_re = Regex::new(r"\boptional:\s*true\b").map_err(DepcheckError::ManifestRegex)?;
    let only_re =
        Regex::new(r"\bonly:\s*(?::dev|:test|\[)").map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    let block = mix_deps_block(&text).unwrap_or_default();
    let without_comments: String = block
        .lines()
        .map(|line| line.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    for caps in entry_re.captures_iter(&without_comments) {
        let rest = caps.get(3).map_or("", |found| found.as_str());
        let category = if only_re.is_match(rest) {
            "dev"
        } else {
            "prod"
        };
        let _previous = deps.insert(
            normalize_lower(&caps[1]),
            dep_info(
                &caps[1],
                caps.get(2).map_or("", |group| group.as_str()),
                category,
                optional_re.is_match(rest),
            ),
        );
    }
    Ok(deps)
}

/// Parses the hex lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_hex_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let mut pkgs = BTreeMap::new();
    for package in data
        .get("packages")
        .and_then(|found| found.as_array())
        .into_iter()
        .flatten()
    {
        let Some(name) = package.get("name").and_then(|found| found.as_str()) else {
            continue;
        };
        let version = package
            .get("version")
            .and_then(|found| found.as_str())
            .unwrap_or("0");
        let _previous = pkgs.insert(normalize_lower(name), version.to_owned());
    }
    Ok(pkgs)
}

fn bracket_list(text: &str, from: usize) -> Option<&str> {
    let open = from.saturating_add(text.get(from..)?.find('[')?);
    let list = text.get(open..)?;
    let mut depth = 0usize;
    let mut in_string = false;
    for (at, ch) in list.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth = depth.saturating_add(1),
            ']' | '}' if !in_string => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return list.get(1..at);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_elements(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut start = 0usize;
    for (at, ch) in body.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth = depth.saturating_add(1),
            ']' | '}' if !in_string => depth = depth.saturating_sub(1),
            ',' if !in_string && depth == 0 => {
                out.push(body.get(start..at).unwrap_or_default());
                start = at.saturating_add(1);
            }
            _ => {}
        }
    }
    out.push(body.get(start..).unwrap_or_default());
    out.into_iter()
        .map(str::trim)
        .filter(|element| !element.is_empty())
        .collect()
}

/// Parses the erlang manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_erlang_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let raw = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let text: String = raw
        .lines()
        .map(|line| line.split('%').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let head = Regex::new(r"\{\s*deps\s*,").map_err(DepcheckError::ManifestRegex)?;
    let name_re = Regex::new(r#"^\{?\s*([a-z][A-Za-z0-9_]*)\s*(?:,\s*"([^"]*)")?"#)
        .map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    for found in head.find_iter(&text) {
        let Some(body) = bracket_list(&text, found.end()) else {
            continue;
        };
        for element in split_elements(body) {
            let Some(caps) = name_re.captures(element) else {
                continue;
            };
            let _previous = deps.entry(normalize_lower(&caps[1])).or_insert_with(|| {
                dep_info(
                    &caps[1],
                    caps.get(2).map_or("", |group| group.as_str()),
                    "prod",
                    false,
                )
            });
        }
    }
    Ok(deps)
}
