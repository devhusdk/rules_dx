//! Dependency parsing for the zig ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

/// Parses the zig manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_zig_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let raw = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let text = strip_comments(&raw);
    let entry_re =
        Regex::new(r#"\.(?:@"([^"]+)"|(\w+))\s*=\s*\.\{"#).map_err(DepcheckError::ManifestRegex)?;
    let hash_re = Regex::new(r#"\.hash\s*=\s*"([^"]*)""#).map_err(DepcheckError::ManifestRegex)?;
    let lazy_re = Regex::new(r"\.lazy\s*=\s*true\b").map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    let Some(block) = dependencies_block(&text) else {
        return Ok(deps);
    };
    let mut at = 0;
    while let Some(caps) = block.get(at..).and_then(|tail| entry_re.captures(tail)) {
        let whole = caps.get(0).map_or(0, |found| found.end());
        let body_start = at.saturating_add(whole);
        let rest = block.get(body_start..).unwrap_or_default();
        let body_len = matching_brace(rest);
        let body = rest.get(..body_len).unwrap_or(rest);
        at = body_start.saturating_add(body_len);
        if body.contains(".path") {
            continue;
        }
        let name = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map_or("", |found| found.as_str())
            .to_owned();
        let _previous = deps.insert(
            name.clone(),
            DepInfo {
                spec: "*".to_owned(),
                category: "prod".to_owned(),
                optional: lazy_re.is_match(body),
                platform: false,
                raw: name,
                peer: false,
                sha256: hash_re
                    .captures(body)
                    .map_or(String::new(), |hash| hash[1].to_owned()),
                package: String::new(),
            },
        );
    }
    Ok(deps)
}

/// Parses the zig lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_zig_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(super::lock_packages(path)?
        .into_iter()
        .filter_map(|(name, hash)| Some((name, hash?)))
        .collect())
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| {
            let mut quoted = false;
            let mut prev = ' ';
            for (at, ch) in line.char_indices() {
                if ch == '"' && prev != '\\' {
                    quoted = !quoted;
                }
                if !quoted && ch == '/' && prev == '/' {
                    return line.get(..at.saturating_sub(1)).unwrap_or(line);
                }
                prev = ch;
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn dependencies_block(text: &str) -> Option<&str> {
    let re = Regex::new(r"\.dependencies\s*=\s*\.\{").ok()?;
    let start = re.find(text)?.end();
    let rest = text.get(start..)?;
    rest.get(..matching_brace(rest))
}

fn matching_brace(text: &str) -> usize {
    let mut depth = 1usize;
    let mut quoted = false;
    let mut prev = ' ';
    for (at, ch) in text.char_indices() {
        if ch == '"' && prev != '\\' {
            quoted = !quoted;
        } else if !quoted && ch == '{' {
            depth = depth.saturating_add(1);
        } else if !quoted && ch == '}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return at;
            }
        } else {
            // Any other character leaves the nesting depth unchanged.
        }
        prev = ch;
    }
    text.len()
}
