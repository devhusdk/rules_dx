//! Dependency parsing for the lua ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use super::put;

/// Parses the lua manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_lua_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let raw = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let text = strip_comments(&raw);
    let table_re =
        Regex::new(r"\b(dependencies|build_dependencies|test_dependencies)\s*=\s*\{([^}]*)\}")
            .map_err(DepcheckError::ManifestRegex)?;
    let entry_re = Regex::new(r#"["']([^"']+)["']"#).map_err(DepcheckError::ManifestRegex)?;
    let mut deps = BTreeMap::new();
    for table in table_re.captures_iter(&text) {
        let category = match &table[1] {
            "build_dependencies" => "build",
            "test_dependencies" => "dev",
            _ => "prod",
        };
        for entry in entry_re.captures_iter(&table[2]) {
            let quoted = entry[1].trim();
            let (name, spec) = quoted
                .split_once(char::is_whitespace)
                .map_or((quoted, ""), |(name, spec)| (name, spec.trim()));
            if name == "lua" || name.is_empty() {
                continue;
            }
            put(
                &mut deps,
                name.to_owned(),
                DepInfo {
                    category: category.to_owned(),
                    optional: false,
                    package: String::new(),
                    peer: false,
                    platform: false,
                    raw: name.to_owned(),
                    sha256: String::new(),
                    spec: if spec.is_empty() { "*" } else { spec }.to_owned(),
                },
            );
        }
    }
    Ok(deps)
}

/// Parses the lua lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_lua_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    Ok(super::lock_packages(path)?
        .into_iter()
        .filter_map(|(name, release)| {
            let full = release?;
            let version = full
                .rsplit_once('-')
                .map_or(full.as_str(), |(found, _)| found);
            Some((name, version.to_owned()))
        })
        .collect())
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| line.split("--").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}
