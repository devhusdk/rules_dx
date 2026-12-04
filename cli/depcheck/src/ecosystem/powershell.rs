//! Dependency parsing for the powershell ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

/// Parses the powershell manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_powershell_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let raw = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let text = strip_comments(&raw);
    let start_re =
        Regex::new(r"(?i)\bRequiredModules\s*=\s*@?\(").map_err(DepcheckError::ManifestRegex)?;
    let field = |name: &str| {
        Regex::new(&format!(r#"(?i)\b{name}\s*=\s*['"]([^'"]*)['"]"#))
            .map_err(DepcheckError::ManifestRegex)
    };
    let name_re = field("ModuleName")?;
    let min_re = field("ModuleVersion")?;
    let exact_re = field("RequiredVersion")?;
    let max_re = field("MaximumVersion")?;
    let mut deps = BTreeMap::new();
    let Some(start) = start_re.find(&text) else {
        return Ok(deps);
    };
    let rest = text.get(start.end()..).unwrap_or_default();
    let chars: Vec<(usize, char)> = rest.char_indices().collect();
    let mut at = 0usize;
    let mut depth = 1usize;
    while depth > 0 {
        let Some(&(pos, ch)) = chars.get(at) else {
            break;
        };
        let mut entry: Option<(String, String)> = None;
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            '\'' | '"' => {
                let quoted = rest.get(pos.saturating_add(1)..).unwrap_or_default();
                let value = quoted.split_once(ch).map_or(quoted, |(value, _)| value);
                let end = pos.saturating_add(1).saturating_add(value.len());
                entry = Some((value.to_owned(), String::new()));
                at = chars.partition_point(|indexed| indexed.0 < end);
            }
            '@' if rest.get(pos..).is_some_and(|tail| tail.starts_with("@{")) => {
                let inner = rest.get(pos.saturating_add(2)..).unwrap_or_default();
                let body_len = brace_end(inner);
                let end = pos.saturating_add(2).saturating_add(body_len);
                let body = inner.get(..body_len).unwrap_or_default();
                let get = |pattern: &Regex| pattern.captures(body).map(|caps| caps[1].to_owned());
                let mut bounds = Vec::new();
                if let Some(version) = get(&exact_re) {
                    bounds.push(format!(">= {version}"));
                    bounds.push(format!("<= {version}"));
                } else if let Some(version) = get(&min_re) {
                    bounds.push(format!(">= {version}"));
                } else {
                    // Neither an exact nor a minimum version: no lower bound.
                }
                if let (Some(version), false) = (get(&max_re), get(&exact_re).is_some()) {
                    bounds.push(format!("<= {version}"));
                }
                if let Some(name) = get(&name_re) {
                    entry = Some((name, bounds.join(", ")));
                }
                at = chars.partition_point(|indexed| indexed.0 < end);
            }
            _ => {}
        }
        if let Some((name, spec)) = entry {
            put(
                &mut deps,
                name.to_lowercase(),
                DepInfo {
                    spec: if spec.is_empty() {
                        "*".to_owned()
                    } else {
                        spec
                    },
                    category: "prod".to_owned(),
                    optional: false,
                    platform: false,
                    raw: name,
                    peer: false,
                    sha256: String::new(),
                    package: String::new(),
                },
            );
        }
        at = at.saturating_add(1);
    }
    Ok(deps)
}

/// Parses the powershell lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_powershell_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(super::lock_packages(path)?
        .into_iter()
        .filter_map(|(name, version)| Some((name.to_lowercase(), version?)))
        .collect())
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| {
            let mut quote = None;
            for (at, ch) in line.char_indices() {
                match (quote, ch) {
                    (None, '\'' | '"') => quote = Some(ch),
                    (Some(open), _) if open == ch => quote = None,
                    (None, '#') => return line.get(..at).unwrap_or(line),
                    _ => {}
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn brace_end(text: &str) -> usize {
    let mut depth = 1usize;
    for (at, ch) in text.char_indices() {
        match ch {
            '{' => depth = depth.saturating_add(1),
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
    }
    text.len()
}
