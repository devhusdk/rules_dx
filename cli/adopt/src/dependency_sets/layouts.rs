use super::file_checks::{in_dir, read_or};
use super::go_settings::{bazelrc_settings, module_settings};
use super::lock_files::{self, cabal_freeze, composer_lock, json_locks, julia_manifest};
use super::types::{DependencySetsError, ResolvedSet};
use crate::lock_hubs::lock_of;
use crate::module_pin::read_build_file;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_error::{DxError, Location};
use dx_gomod::PRIVATE_MODULE_SETTINGS;
use dx_lockfiles::cabal_freeze::freeze;
use dx_lockfiles::cpanfile_snapshot;
use std::fs;
use std::path::Path;

pub(super) fn check_cabal_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, cabal_freeze()?)?;
    let Some(sidecar) = set.locks.iter().find(|lock| {
        Path::new(lock)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    }) else {
        return Ok(());
    };
    let stale = |detail: String| DependencySetsError::StaleLock {
        detail,
        lock: sidecar.clone(),
        name: set.name.clone(),
    };
    let freeze_file = in_dir(&set.dir, cabal_freeze()?);
    let read = |file: &str| {
        fs::read_to_string(workspace.join(file)).map_err(read_or(file, |error| {
            stale(format!("cannot read {file}: {error}"))
        }))
    };
    let freeze_text = read(&freeze_file)?;
    let mut project_text = String::new();
    for manifest in &set.manifests {
        project_text.push_str(&read(manifest)?);
    }
    let sources = project_packages(&project_text);
    let json: serde_json::Value = serde_json::from_str(&read(sidecar)?)
        .map_err(|error| stale(format!("cannot parse it: {error}")))?;
    let frozen = freeze(&freeze_text).map_err(|error| DependencySetsError::Read {
        detail: error.to_string(),
        rel: freeze_file.clone(),
    })?;
    let pinned: BTreeSet<(&str, &str)> = frozen
        .constraints
        .iter()
        .flat_map(|item| {
            item.versions()
                .into_iter()
                .map(|version| (item.name.as_str(), version))
        })
        .collect();
    let packages = json
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for package in packages
        .iter()
        .filter(|package| !from_project(package, &sources))
    {
        let (Some(name), Some(version)) = (
            package.get("name").and_then(serde_json::Value::as_str),
            package.get("version").and_then(serde_json::Value::as_str),
        ) else {
            continue;
        };
        if !pinned.contains(&(name, version)) {
            return Err(stale(format!(
                "it has {name} {version}, but {freeze_file} does not"
            )));
        }
    }
    Ok(())
}

pub(super) fn project_packages(project: &str) -> BTreeSet<&str> {
    let mut sources = BTreeSet::new();
    let mut inside = false;
    for line in project.lines() {
        if let Some(rest) = line.strip_prefix("packages:") {
            inside = true;
            sources.extend(rest.split_whitespace());
        } else if inside && line.starts_with([' ', '\t']) {
            sources.extend(line.split_whitespace());
        } else {
            inside = false;
        }
    }
    sources
}

fn from_project(package: &serde_json::Value, sources: &BTreeSet<&str>) -> bool {
    package
        .get("archives")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|archive| archive.get("urls")?.as_array())
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .any(|url| sources.contains(url))
}

#[inline]
pub fn julia_target_label(
    workspace: &Path,
    set: &ResolvedSet,
    rule: &str,
) -> Result<Option<String>, DependencySetsError> {
    target_label_in(workspace, &set.dir, rule)
}

#[inline]
pub fn target_label_in(
    workspace: &Path,
    dir: &str,
    rule: &str,
) -> Result<Option<String>, DependencySetsError> {
    let package = if dir == "." { "" } else { dir };
    let Some((rel, text)) = read_build_file(workspace, package)? else {
        return Ok(None);
    };
    let build = dx_module_bazel::ModuleFile::parse_build(&text).map_err(|error| {
        DependencySetsError::Hubs {
            detail: DxError::failure(format!("read {rel}: {error}"))
                .with_location(Some(Location::new(rel.as_str()).with_line(error.line()))),
        }
    })?;
    Ok(build
        .calls_named(rule)
        .find_map(|call| call.str("name"))
        .map(|name| format!("//{package}:{name}")))
}

pub(super) fn check_cpan_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, lock_files::cpanfile_snapshot()?)?;
    let Some(lock) = json_locks(set).next() else {
        return Ok(());
    };
    let stale = |detail: String| DependencySetsError::StaleLock {
        detail,
        lock: lock.clone(),
        name: set.name.clone(),
    };
    let snapshot = in_dir(&set.dir, lock_files::cpanfile_snapshot()?);
    let snapshot_text = fs::read_to_string(workspace.join(&snapshot))
        .map_err(read_or(&snapshot, |error| {
            stale(format!("cannot read {snapshot}: {error}"))
        }))?;
    let lock_text = fs::read_to_string(workspace.join(lock)).map_err(read_or(lock, |error| {
        stale(format!("cannot read {lock}: {error}"))
    }))?;
    let json: serde_json::Value = serde_json::from_str(&lock_text)
        .map_err(|error| stale(format!("cannot parse it: {error}")))?;
    let in_lock: BTreeSet<&str> = json
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| {
            package
                .get("archives")?
                .get(0)?
                .get("strip_prefix")?
                .as_str()
        })
        .collect();
    let distributions = cpanfile_snapshot::distributions(&snapshot_text).map_err(|error| {
        DependencySetsError::Read {
            detail: error.to_string(),
            rel: snapshot.clone(),
        }
    })?;
    let in_snapshot: BTreeSet<&str> = distributions
        .iter()
        .map(|item| item.release.as_str())
        .collect();
    if let Some(missing) = in_snapshot.difference(&in_lock).next() {
        return Err(stale(format!(
            "{snapshot} has {missing}, which the lock lacks"
        )));
    }
    if let Some(extra) = in_lock.difference(&in_snapshot).next() {
        return Err(stale(format!("it has {extra}, which {snapshot} lacks")));
    }
    Ok(())
}

pub(super) fn check_julia_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, julia_manifest()?)?;
    check_pinned_lock(set, lock_of("julia")?)?;
    let manifest = in_dir(&set.dir, julia_manifest()?);
    let bazel = in_dir(&set.dir, lock_of("julia")?);
    let stale = |lock: &str, detail: String| DependencySetsError::StaleLock {
        detail,
        lock: lock.to_owned(),
        name: set.name.clone(),
    };
    let read = |file: &str| {
        fs::read_to_string(workspace.join(file)).map_err(read_or(file, |error| {
            stale(file, format!("cannot read it: {error}"))
        }))
    };
    let table: toml::Table = toml::from_str(&read(&manifest)?)
        .map_err(|error| stale(&manifest, format!("cannot parse it: {error}")))?;
    let mut in_manifest = BTreeMap::new();
    if let Some(deps) = table.get("deps").and_then(toml::Value::as_table) {
        for (name, entries) in deps {
            let fetched = entries
                .as_array()
                .into_iter()
                .flatten()
                .filter(|entry| entry.get("git-tree-sha1").is_some());
            for version in fetched.filter_map(|entry| entry.get("version")?.as_str()) {
                let _output = in_manifest.insert(name.as_str(), version);
            }
        }
    }
    let json: serde_json::Value = serde_json::from_str(&read(&bazel)?)
        .map_err(|error| stale(&bazel, format!("cannot parse it: {error}")))?;
    let in_bazel: BTreeMap<&str, &str> = json
        .as_object()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(name, entry)| Some((name.as_str(), entry.get("version")?.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    for (name, version) in &in_manifest {
        match in_bazel.get(name) {
            Some(other) if other == version => {}
            Some(other) => {
                return Err(stale(
                    &bazel,
                    format!("it has {name} {other}, but {manifest} has {version}"),
                ));
            }
            None => {
                return Err(stale(
                    &bazel,
                    format!("{manifest} has {name}, which it lacks"),
                ));
            }
        }
    }
    if let Some(extra) = in_bazel
        .keys()
        .find(|name| !in_manifest.contains_key(*name))
    {
        return Err(stale(
            &bazel,
            format!("it has {extra}, which {manifest} lacks"),
        ));
    }
    Ok(())
}

pub(super) fn check_composer_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    check_pinned_lock(set, composer_lock()?)
}

pub(super) fn check_go_layout(
    workspace: &Path,
    set: &ResolvedSet,
) -> Result<(), DependencySetsError> {
    let unsupported = |detail: String| DependencySetsError::UnsupportedGoLayout {
        detail,
        name: set.name.clone(),
    };
    check_pinned_lock(set, lock_of("go")?)?;
    let sum = in_dir(&set.dir, lock_of("go")?);
    if !matches!(set.locks.as_slice(), [lock] if *lock == sum) {
        return Err(unsupported(format!(
            "locks must list exactly {sum} (the run writes the lock only)"
        )));
    }
    let Some(manifest) = set.manifests.first().filter(|_| set.manifests.len() == 1) else {
        return Err(unsupported(
            "a go set needs exactly one go manifest".to_owned(),
        ));
    };
    let text = fs::read_to_string(workspace.join(manifest))
        .map_err(read_or(manifest, |error| {
            unsupported(format!("cannot read {manifest}: {error}"))
        }))?;
    let parsed = dx_gomod::parse_mod(&text)
        .map_err(|error| unsupported(format!("cannot parse {manifest}: {error}")))?;
    for replacement in &parsed.replace {
        if let dx_gomod::GoReplacementTarget::FilePath(path) = &replacement.target {
            return Err(unsupported(format!(
                "{manifest} replaces {} with local path {path}; staging copies only the manifest and the lock",
                replacement.module
            )));
        }
    }
    if !module_settings(workspace)?.is_empty() {
        return Err(unsupported(
            "go sets use the default public proxy and checksum database and do not read go_deps.config(go_env=...); private modules are not supported"
                .to_owned(),
        ));
    }
    if let Some(setting) = bazelrc_settings(workspace)?
        .iter()
        .find(|setting| PRIVATE_MODULE_SETTINGS.contains(&setting.name.as_str()))
    {
        return Err(unsupported(format!(
            "go sets use the default public proxy and checksum database and do not read {} from .bazelrc; private modules are not supported",
            setting.name
        )));
    }
    Ok(())
}

pub(super) fn check_pinned_lock(set: &ResolvedSet, file: &str) -> Result<(), DependencySetsError> {
    let lock = in_dir(&set.dir, file);
    if set.locks.contains(&lock) {
        return Ok(());
    }
    Err(DependencySetsError::MissingPinnedLock {
        ecosystem: set.ecosystem.name(),
        name: set.name.clone(),
        path: lock,
    })
}

pub(super) fn check_ansible_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    if matches!(set.locks.as_slice(), [lock] if Path::new(lock)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
    {
        return Ok(());
    }
    Err(DependencySetsError::MissingPinnedLock {
        ecosystem: set.ecosystem.name(),
        name: set.name.clone(),
        path: "lock.json".to_owned(),
    })
}

#[inline]
#[must_use]
pub fn missing_opam_lock(set: &ResolvedSet) -> Option<String> {
    set.manifests
        .iter()
        .map(|manifest| format!("{manifest}.locked"))
        .find(|lock| !set.locks.contains(lock))
        .or_else(|| {
            let locked = set.locks.iter().any(|lock| lock.ends_with(".opam.locked"));
            (!locked).then(|| in_dir(&set.dir, "*.opam.locked"))
        })
}

pub(super) fn check_opam_layout(set: &ResolvedSet) -> Result<(), DependencySetsError> {
    match missing_opam_lock(set) {
        None => Ok(()),
        Some(path) => Err(DependencySetsError::MissingPinnedLock {
            ecosystem: set.ecosystem.name(),
            name: set.name.clone(),
            path,
        }),
    }
}
