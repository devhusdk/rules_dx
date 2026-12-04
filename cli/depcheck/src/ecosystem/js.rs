//! Dependency parsing for the js ecosystem.

use alloc::collections::{BTreeMap, BTreeSet};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use yaml_serde::Value as Yaml;

use crate::version::satisfies_for;
use crate::{DepInfo, DepcheckError};
use dx_ecosystems::Language;

use super::normalize_lower;

const CONCRETE_FIELDS: [(&str, &str, bool); 3] = [
    ("dependencies", "prod", false),
    ("optionalDependencies", "prod", true),
    ("devDependencies", "dev", false),
];

const LOCAL_PREFIXES: [&str; 3] = ["workspace:", "link:", "file:"];

/// One dependency recorded for an importer in a pnpm lock file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PnpmEntry {
    /// The specifier the importer declares.
    pub specifier: String,
    /// The version the lock resolved it to.
    pub version: String,
}

/// The importers and packages recorded in a pnpm lock file.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct PnpmLock {
    importers: BTreeMap<String, BTreeMap<String, PnpmEntry>>,
    packages: BTreeSet<(String, String)>,
}

impl PnpmLock {
    /// Whether the lock lists `name` at `version`.
    #[inline]
    #[must_use]
    pub fn has_package(&self, name: &str, version: &str) -> bool {
        self.packages
            .contains(&(normalize_lower(name), version.to_owned()))
    }

    /// The dependencies recorded for the importer `key`.
    #[inline]
    #[must_use]
    pub fn importer(&self, key: &str) -> Option<&BTreeMap<String, PnpmEntry>> {
        self.importers.get(key)
    }

    /// The keys of every importer in the lock.
    #[inline]
    #[must_use]
    pub fn importer_keys(&self) -> Vec<&str> {
        self.importers.keys().map(String::as_str).collect()
    }

    /// The names of every package the lock lists.
    #[inline]
    #[must_use]
    pub fn package_names(&self) -> BTreeSet<String> {
        self.packages.iter().map(|entry| entry.0.clone()).collect()
    }
}

fn manifest_section<'data>(
    data: &'data Value,
    field: &str,
) -> Result<Option<&'data serde_json::Map<String, Value>>, DepcheckError> {
    let Some(section) = data.get(field).filter(|found| !found.is_null()) else {
        return Ok(None);
    };
    section
        .as_object()
        .map(Some)
        .ok_or_else(|| DepcheckError::ManifestParse(format!("{field} must be an object")))
}

fn manifest_spec(field: &str, name: &str, spec: &Value) -> Result<String, DepcheckError> {
    spec.as_str()
        .map(str::to_owned)
        .ok_or_else(|| DepcheckError::ManifestParse(format!("{field}.{name} must be a string")))
}

/// Parses the js manifest at `path` into its declared dependencies.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the manifest cannot be read or is malformed.
#[inline]
pub fn parse_js_manifest(path: &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::ManifestIo)?;
    let data: Value = serde_json::from_str(&text).map_err(DepcheckError::ManifestJson)?;
    let mut deps: BTreeMap<String, DepInfo> = BTreeMap::new();
    for (field, category, optional) in CONCRETE_FIELDS {
        let Some(map) = manifest_section(&data, field)? else {
            continue;
        };
        for (name, raw_spec) in map {
            let spec = manifest_spec(field, name, raw_spec)?;
            let key = normalize_lower(name);
            if let Some(prev) = deps.get(&key) {
                if prev.spec != spec {
                    return Err(DepcheckError::ManifestParse(format!(
                        "{name} is declared with conflicting requirements: {} and {spec}",
                        prev.spec
                    )));
                }
                continue;
            }
            let _previous = deps.insert(
                key,
                DepInfo {
                    spec,
                    category: category.to_owned(),
                    optional,
                    platform: optional,
                    raw: name.clone(),
                    peer: false,
                    sha256: String::new(),
                    package: String::new(),
                },
            );
        }
    }
    if let Some(map) = manifest_section(&data, "peerDependencies")? {
        for (name, raw_spec) in map {
            let spec = manifest_spec("peerDependencies", name, raw_spec)?;
            let _previous = deps
                .entry(normalize_lower(name))
                .or_insert_with(|| DepInfo {
                    spec,
                    category: "prod".to_owned(),
                    optional: false,
                    platform: false,
                    raw: name.clone(),
                    peer: true,
                    sha256: String::new(),
                    package: String::new(),
                });
        }
    }
    Ok(deps)
}

fn lock_error(message: impl Into<String>) -> DepcheckError {
    DepcheckError::LockParse(message.into())
}

fn normalize_importer_key(key: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in key.trim().split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

fn dir_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Names the importer of `manifest` inside the pnpm workspace that `lock` belongs to.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when either path cannot be resolved or the manifest lies outside the workspace.
#[inline]
pub fn pnpm_importer_key(manifest: &Path, lock: &Path) -> Result<String, DepcheckError> {
    let manifest_dir = fs::canonicalize(dir_of(manifest)).map_err(DepcheckError::ManifestIo)?;
    let lock_dir = fs::canonicalize(dir_of(lock)).map_err(DepcheckError::LockIo)?;
    let rel = manifest_dir.strip_prefix(&lock_dir).ok().ok_or_else(|| {
        lock_error(format!(
            "{} is outside the workspace of {}",
            manifest.display(),
            lock.display()
        ))
    })?;
    let parts: Vec<String> = rel
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    Ok(normalize_importer_key(&parts.join("/")))
}

fn string_field(
    map: &yaml_serde::Mapping,
    field: &str,
    context: &str,
) -> Result<String, DepcheckError> {
    map.get(field)
        .and_then(Yaml::as_str)
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| lock_error(format!("{context} needs a string {field}")))
}

fn parse_importer(key: &str, value: &Yaml) -> Result<BTreeMap<String, PnpmEntry>, DepcheckError> {
    let mut entries: BTreeMap<String, PnpmEntry> = BTreeMap::new();
    if value.is_null() {
        return Ok(entries);
    }
    let map = value
        .as_mapping()
        .ok_or_else(|| lock_error(format!("importer '{key}' must be a mapping")))?;
    for section in ["dependencies", "optionalDependencies", "devDependencies"] {
        let Some(section_value) = map.get(section).filter(|found| !found.is_null()) else {
            continue;
        };
        let deps = section_value
            .as_mapping()
            .ok_or_else(|| lock_error(format!("importer '{key}' {section} must be a mapping")))?;
        for (name_key, entry_value) in deps {
            let Some(name) = name_key.as_str() else {
                return Err(lock_error(format!(
                    "importer '{key}' {section} has a non-string name"
                )));
            };
            let context = format!("importer '{key}' {section}.{name}");
            let Some(entry) = entry_value.as_mapping() else {
                return Err(lock_error(format!(
                    "{context} must be a mapping with specifier and version"
                )));
            };
            let parsed = PnpmEntry {
                specifier: string_field(entry, "specifier", &context)?,
                version: string_field(entry, "version", &context)?,
            };
            match entries.get(&normalize_lower(name)) {
                Some(prev) if *prev != parsed => {
                    return Err(lock_error(format!(
                        "importer '{key}' resolves '{name}' more than once"
                    )));
                }
                Some(_) => {}
                None => {
                    let _previous = entries.insert(normalize_lower(name), parsed);
                }
            }
        }
    }
    Ok(entries)
}

fn package_identity(key: &str) -> Result<(String, String), DepcheckError> {
    let trimmed = key.trim().trim_start_matches('/');
    let bare = trimmed.split('(').next().unwrap_or("");
    match bare.rsplit_once('@') {
        Some((name, version)) if !name.is_empty() && !version.is_empty() => {
            Ok((normalize_lower(name), version.to_owned()))
        }
        _ => Err(lock_error(format!("malformed package key '{key}'"))),
    }
}

fn collect_packages(
    root: &yaml_serde::Mapping,
    out: &mut BTreeSet<(String, String)>,
) -> Result<(), DepcheckError> {
    for section in ["packages", "snapshots"] {
        let Some(section_value) = root.get(section).filter(|found| !found.is_null()) else {
            continue;
        };
        let map = section_value
            .as_mapping()
            .ok_or_else(|| lock_error(format!("{section} must be a mapping")))?;
        for key in map.keys() {
            let Some(text) = key.as_str() else {
                return Err(lock_error(format!("{section} has a non-string key")));
            };
            let _previous = out.insert(package_identity(text)?);
        }
    }
    Ok(())
}

/// Parses the pnpm lock file at `path`.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when the lock file cannot be read or is malformed.
#[inline]
pub fn parse_pnpm_lock(path: &Path) -> Result<PnpmLock, DepcheckError> {
    let text = fs::read_to_string(path).map_err(DepcheckError::LockIo)?;
    let value: Yaml = yaml_serde::from_str(&text).map_err(|err| lock_error(err.to_string()))?;
    let Some(root) = value.as_mapping() else {
        return Err(lock_error("pnpm lock must be a mapping"));
    };
    let mut lock = PnpmLock::default();
    if let Some(importers_value) = root.get("importers").filter(|found| !found.is_null()) {
        let importers = importers_value
            .as_mapping()
            .ok_or_else(|| lock_error("importers must be a mapping"))?;
        for (importer_key, body) in importers {
            let Some(key) = importer_key.as_str() else {
                return Err(lock_error("importers has a non-string key"));
            };
            let norm = normalize_importer_key(key);
            if lock.importers.contains_key(&norm) {
                return Err(lock_error(format!("importer '{norm}' is listed twice")));
            }
            let _previous = lock.importers.insert(norm, parse_importer(key, body)?);
        }
    } else {
        let single = ["dependencies", "optionalDependencies", "devDependencies"]
            .iter()
            .any(|field| root.get(*field).is_some());
        if single {
            let _previous = lock
                .importers
                .insert(".".to_owned(), parse_importer(".", &value)?);
        }
    }
    collect_packages(root, &mut lock.packages)?;
    Ok(lock)
}

fn is_local(text: &str) -> bool {
    LOCAL_PREFIXES.iter().any(|prefix| text.starts_with(prefix))
}

fn is_remote_spec(spec: &str) -> bool {
    const PREFIXES: [&str; 6] = ["github:", "gitlab:", "bitbucket:", "git+", "git:", "git@"];
    if spec.contains("://") || PREFIXES.iter().any(|prefix| spec.starts_with(prefix)) {
        return true;
    }
    let shorthand = spec.split('#').next().unwrap_or("");
    !spec.starts_with('@')
        && !spec.starts_with("npm:")
        && !spec.contains(':')
        && shorthand.matches('/').count() == 1
        && !shorthand.starts_with('/')
        && !shorthand.ends_with('/')
        && !shorthand.contains(char::is_whitespace)
}

fn split_alias(text: &str) -> Option<(&str, &str)> {
    text.rsplit_once('@')
        .filter(|pair| !pair.0.is_empty() && !pair.1.is_empty())
}

/// Describes every declared dependency that the pnpm importer entries do not satisfy.
///
/// # Errors
///
/// Returns a [`DepcheckError`] when a dependency uses a specifier the check does not support.
#[inline]
pub fn pnpm_failures(
    deps: &BTreeMap<String, DepInfo>,
    importer: &BTreeMap<String, PnpmEntry>,
    lock: &PnpmLock,
) -> Result<Vec<String>, DepcheckError> {
    let mut failures = Vec::new();
    for (name, info) in deps {
        let spec = info.spec.trim();
        if spec.starts_with("catalog:") {
            return Err(lock_error(format!(
                "'{}' uses the unsupported specifier {spec}",
                info.raw
            )));
        }
        let Some(entry) = importer.get(name) else {
            failures.push(format!(
                "missing lock entry for '{}' (manifest requires {})",
                info.raw, info.spec
            ));
            continue;
        };
        let stale = |locked: &str| {
            format!(
                "stale lock entry for '{}': manifest requires {}, lock has {locked}",
                info.raw, info.spec
            )
        };
        if entry.specifier.trim() != spec {
            failures.push(format!(
                "stale lock entry for '{}': manifest requires {}, lock importer specifier is {}",
                info.raw, info.spec, entry.specifier
            ));
            continue;
        }
        let version = entry.version.trim();
        if is_local(spec) || is_local(version) {
            if !(is_local(spec) && is_local(version)) {
                failures.push(stale(version));
            }
            continue;
        }
        if is_remote_spec(spec) || version.contains("://") {
            continue;
        }
        let resolved = version.split('(').next().unwrap_or("").trim();
        let (target, range, locked) = if let Some(alias) = spec.strip_prefix("npm:") {
            let (Some((want, range)), Some((got, locked))) =
                (split_alias(alias), split_alias(resolved))
            else {
                failures.push(stale(version));
                continue;
            };
            if normalize_lower(want) != normalize_lower(got) {
                failures.push(stale(version));
                continue;
            }
            (got, range, locked)
        } else {
            (info.raw.as_str(), spec, resolved)
        };
        if !satisfies_for(Language::Js, range, locked) {
            failures.push(stale(version));
        } else if !lock.has_package(target, locked) {
            failures.push(format!(
                "missing package entry for '{}': lock selects {target}@{locked} but lists no such package",
                info.raw
            ));
        } else {
            // The lock entry satisfies the manifest and lists the package.
        }
    }
    Ok(failures)
}
