//! Dependency parsing for the swift ecosystem.

use alloc::collections::BTreeMap;
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::{DepInfo, DepcheckError};

use dx_ecosystems::Ecosystem;

use super::put;

fn identity(location: &str) -> String {
    let last = location
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    last.strip_suffix(".git").unwrap_or(last).to_lowercase()
}

fn calls<'text>(text: &'text str, head: &str) -> Vec<&'text str> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(found) = text.get(from..).and_then(|tail| tail.find(head)) {
        let start = from.saturating_add(found).saturating_add(head.len());
        let args = text.get(start..).unwrap_or_default();
        let mut depth = 1usize;
        let mut in_string = false;
        let mut end = args.len();
        for (offset, ch) in args.char_indices() {
            match ch {
                '"' => in_string = !in_string,
                '(' if !in_string => depth = depth.saturating_add(1),
                ')' if !in_string => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = offset;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(args.get(..end).unwrap_or(args));
        from = start;
    }
    out
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|line| {
            let mut in_string = false;
            let mut previous = ' ';
            for (at, ch) in line.char_indices() {
                if ch == '"' {
                    in_string = !in_string;
                } else if !in_string && ch == '/' && previous == '/' {
                    return line.get(..at.saturating_sub(1)).unwrap_or(line);
                } else {
                    // Any other character neither toggles a string nor starts a comment.
                }
                previous = ch;
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn bump(version: &str, minor: bool) -> Result<String, DepcheckError> {
    let parsed = dx_semver::Version::parse(version).map_err(DepcheckError::ManifestVersion)?;
    Ok(if minor {
        format!("{}.{}.0", parsed.major(), parsed.minor().saturating_add(1))
    } else {
        format!("{}.0.0", parsed.major().saturating_add(1))
    })
}

fn package_spec(args: &str) -> Result<String, DepcheckError> {
    let quoted = r#""([^"]*)""#;
    let pick = |pattern: String| -> Result<Option<String>, DepcheckError> {
        let re = Regex::new(&pattern).map_err(DepcheckError::ManifestRegex)?;
        Ok(re.captures(args).map(|caps| caps[1].to_owned()))
    };
    if let Some(version) = pick(format!(r"\.upToNextMinor\(\s*from:\s*{quoted}"))? {
        return Ok(format!(">= {version}, < {}", bump(&version, true)?));
    }
    if let Some(version) = pick(format!(r"\.upToNextMajor\(\s*from:\s*{quoted}"))? {
        return Ok(format!(">= {version}, < {}", bump(&version, false)?));
    }
    if let Some(version) = pick(format!(r"\bfrom:\s*{quoted}"))? {
        return Ok(format!(">= {version}, < {}", bump(&version, false)?));
    }
    if let Some(version) =
        pick(format!(r"\bexact:\s*{quoted}"))?.or(pick(format!(r"\.exact\(\s*{quoted}"))?)
    {
        return Ok(format!("= {version}"));
    }
    let range = Regex::new(&format!(r"{quoted}\s*(\.\.\.|\.\.<)\s*{quoted}"))
        .map_err(DepcheckError::ManifestRegex)?;
    if let Some(caps) = range.captures(args) {
        let op = if &caps[2] == "..." { "<=" } else { "<" };
        return Ok(format!(">= {}, {op} {}", &caps[1], &caps[3]));
    }
    Ok("*".to_owned())
}

/// Parses the swift manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_swift_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = strip_comments(&fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?);
    let url_re = Regex::new(r#"\burl:\s*"([^"]+)""#).map_err(DepcheckError::ManifestRegex)?;
    let product_re = Regex::new(r#"name:\s*"([^"]+)"\s*,\s*package:\s*"([^"]+)""#)
        .map_err(DepcheckError::ManifestRegex)?;
    let mut specs: BTreeMap<String, String> = BTreeMap::new();
    for args in calls(&text, ".package(") {
        let Some(caps) = url_re.captures(args) else {
            continue;
        };
        let _previous = specs.insert(identity(&caps[1]), package_spec(args)?);
    }
    let mut deps = BTreeMap::new();
    let mut referenced = Vec::new();
    for (head, category) in [
        (".target(", "prod"),
        (".executableTarget(", "prod"),
        (".plugin(", "prod"),
        (".testTarget(", "dev"),
    ] {
        for target in calls(&text, head) {
            for caps in product_re.captures_iter(target) {
                let package = identity(&caps[2]);
                let Some(spec) = specs.get(&package) else {
                    continue;
                };
                referenced.push(package.clone());
                put(
                    &mut deps,
                    caps[1].to_owned(),
                    DepInfo {
                        spec: spec.clone(),
                        category: category.to_owned(),
                        optional: false,
                        platform: false,
                        raw: caps[1].to_owned(),
                        peer: false,
                        sha256: String::new(),
                        package,
                    },
                );
            }
        }
    }
    for (package, spec) in &specs {
        if referenced.contains(package) {
            continue;
        }
        let _previous = deps.insert(
            package.clone(),
            DepInfo {
                spec: spec.clone(),
                category: "prod".to_owned(),
                optional: false,
                platform: false,
                raw: package.clone(),
                peer: false,
                sha256: String::new(),
                package: package.clone(),
            },
        );
    }
    Ok(deps)
}

/// Parses the swift lock file at `path` into package versions.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_swift_lock(path: &Path) -> Result<BTreeMap<String, String>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::LockJson)?;
    let pins = data
        .get("pins")
        .or_else(|| data.get("object")?.get("pins"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = BTreeMap::new();
    for pin in pins {
        let Some(location) = ["identity", "package", "location", "repositoryURL"]
            .iter()
            .find_map(|key| pin.get(*key)?.as_str())
        else {
            continue;
        };
        let state = pin.get("state");
        let version = ["version", "branch", "revision"]
            .iter()
            .find_map(|key| state?.get(*key)?.as_str());
        let _previous = out.insert(identity(location), version.unwrap_or("").to_owned());
    }
    Ok(out)
}

/// Lists the Swift library names of the package `package` checked out beside `lock`.
#[inline]
#[must_use]
pub fn module_candidates(lock: &Path, package: &str) -> Vec<String> {
    let manifest = lock.parent().map(|dir| {
        dir.join(".build/checkouts")
            .join(package)
            .join(Ecosystem::SwiftPm.manifest_name())
    });
    let text = manifest
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let from_checkout: Vec<String> = Regex::new(r#"\.library\(\s*name:\s*"([^"]+)""#).map_or_else(
        |_| Vec::new(),
        |re| {
            re.captures_iter(&text)
                .map(|caps| caps[1].to_owned())
                .collect()
        },
    );
    if !from_checkout.is_empty() {
        return from_checkout;
    }
    let camel = |name: &str| -> String {
        name.split(['-', '_', '.'])
            .map(|word| {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                    .unwrap_or_default()
            })
            .collect()
    };
    let mut names = vec![camel(package)];
    if let Some(rest) = package.strip_prefix("swift-") {
        names.push(camel(rest));
    }
    names
}
