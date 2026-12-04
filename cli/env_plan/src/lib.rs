//! Env plan.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_bep::TargetOutput;
use dx_digest::blake3 as digest;
use dx_roots::{ExactScopeError, resolve_exact_target};
use env_shard::{Error, decode_validated};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Env aspect.
pub const ENV_ASPECT: &str = "core/env/private:plan.bzl%dx_env_plan_aspect";

/// Output group.
pub const OUTPUT_GROUP: &str = "dx_env_plans";

/// Shard suffix.
pub const SHARD_SUFFIX: &str = ".dxenv.pb";

type Bound<'a> = [(&'a EnvRecord, &'a EnvEntry)];

type Claim<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

type MergeIndex<'a> =
    BTreeMap<(&'a str, &'a str), BTreeMap<(&'a str, &'a str, &'a str), &'a EnvEntry>>;

/// Collect error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectError {
    /// Ambiguous artifact.
    #[error("ambiguous artifact {exec_path:?}: matches {artifacts:?}")]
    AmbiguousArtifact {
        /// Exec path.
        exec_path: String,
        /// Artifacts.
        artifacts: Vec<String>,
    },
    /// Bep.
    #[error("{0}")]
    Bep(#[from] dx_bep::BepError),
    /// Conflict.
    #[error("{0}")]
    Conflict(String),
    /// Fingerprint.
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    /// Missing artifact.
    #[error("missing artifact for {producer} {key:?}: no BEP artifact matches {exec_path:?}")]
    MissingArtifact {
        /// Producer.
        producer: String,
        /// Key.
        key: String,
        /// Exec path.
        exec_path: String,
    },
    /// Shard.
    #[error("invalid shard {path:?}: {error}")]
    Shard { path: String, error: Error },
    /// Unreported artifact.
    #[error("unreported artifact {path:?}: claimed by no entry")]
    UnreportedArtifact { path: String },
}

/// Env scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvScope {
    /// Exact.
    Exact(String),
    /// Repository.
    Repository,
}

/// Scope error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    /// Multiple targets.
    #[error("expected at most one target, found {count}")]
    MultipleTargets { count: usize },
    /// Not target label.
    #[error("invalid target {value:?}: want an exact // or @ label")]
    NotTargetLabel { value: String },
    /// Target pattern.
    #[error("invalid target {value:?}: patterns never select env")]
    TargetPattern { value: String },
}

/// Collected plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedPlan {
    /// Digest.
    pub digest: [u8; 32],
    /// Fingerprint.
    pub fingerprint: String,
    /// Projection.
    pub projection: Vec<ProjectionEntry>,
    /// Records.
    pub records: Vec<EnvRecord>,
}

/// Env entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvEntry {
    /// Exec path.
    pub exec_path: String,
    /// Key.
    pub key: String,
    /// Value.
    pub value: String,
}

/// Env record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvRecord {
    /// Entries.
    pub entries: Vec<EnvEntry>,
    /// Integration.
    pub integration: String,
    /// Producer.
    pub producer: String,
}

#[derive(Serialize)]
struct FingerprintEntry<'a> {
    exec_path: &'a str,
    key: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
struct FingerprintRecord<'a> {
    entries: Vec<FingerprintEntry<'a>>,
    integration: &'a str,
    producer: &'a str,
}

/// Projection entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionEntry {
    /// Artifact.
    pub artifact: String,
    /// Key.
    pub key: String,
    /// Value.
    pub value: String,
}

/// Aspect label.
#[must_use]
#[inline]
pub fn aspect_label(repo: &str) -> String {
    format!("@{repo}//{ENV_ASPECT}")
}

fn backing_artifact_paths(outputs: &[TargetOutput]) -> Result<Vec<String>, CollectError> {
    Ok(dx_bep::non_shard_artifact_paths(outputs, SHARD_SUFFIX)?)
}

fn bind_artifacts<'p>(
    bound: &Bound<'_>,
    backing_paths: &'p [String],
) -> Result<Vec<&'p str>, CollectError> {
    let mut by_suffix: HashMap<&str, Vec<&str>> = HashMap::new();
    for path in backing_paths {
        let mut rest = path.as_str();
        loop {
            by_suffix.entry(rest).or_default().push(path.as_str());
            match rest.split_once('/') {
                Some((_, tail)) => rest = tail,
                None => break,
            }
        }
    }
    let mut resolved: Vec<&str> = Vec::with_capacity(bound.len());
    for (record, entry) in bound {
        let matches = by_suffix
            .get(entry.exec_path.as_str())
            .map_or(&[][..], Vec::as_slice);
        match matches {
            [] => {
                return Err(CollectError::MissingArtifact {
                    producer: record.producer.clone(),
                    key: entry.key.clone(),
                    exec_path: entry.exec_path.clone(),
                });
            }
            [only] => resolved.push(only),
            _ => {
                return Err(CollectError::AmbiguousArtifact {
                    exec_path: entry.exec_path.clone(),
                    artifacts: matches.iter().map(|path| (*path).to_owned()).collect(),
                });
            }
        }
    }
    let claimed: HashSet<&str> = resolved.iter().copied().collect();
    if let Some(path) = backing_paths
        .iter()
        .find(|path| !claimed.contains(path.as_str()))
    {
        return Err(CollectError::UnreportedArtifact { path: path.clone() });
    }
    Ok(resolved)
}

fn bound_entries(records: &[EnvRecord]) -> Vec<(&EnvRecord, &EnvEntry)> {
    records
        .iter()
        .flat_map(|record| record.entries.iter().map(move |entry| (record, entry)))
        .filter(|(_, entry)| !entry.exec_path.is_empty())
        .collect()
}

/// Collect plan.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn collect_plan(outputs: &[TargetOutput]) -> Result<CollectedPlan, CollectError> {
    let records = decode_shards(outputs)?;
    let conflict = conflict_error(&records);
    if !conflict.is_empty() {
        return Err(CollectError::Conflict(conflict));
    }
    let merged = merge_records(&records);
    let rendered = fingerprint(&merged)?;
    let digest = digest(rendered.as_bytes());
    let projection = plan_projection(&merged, outputs)?;
    Ok(CollectedPlan {
        records: merged,
        fingerprint: rendered,
        digest,
        projection,
    })
}

/// Conflict error.
#[must_use]
#[inline]
pub fn conflict_error(records: &[EnvRecord]) -> String {
    let mut by_key: BTreeMap<&str, BTreeSet<Claim<'_>>> = BTreeMap::new();
    for record in records {
        for entry in &record.entries {
            let _unused = by_key.entry(entry.key.as_str()).or_default().insert((
                record.producer.as_str(),
                record.integration.as_str(),
                entry.key.as_str(),
                entry.value.as_str(),
                entry.exec_path.as_str(),
            ));
        }
    }
    let mut conflicts = Vec::new();
    for (key, claims) in &by_key {
        if claims.len() > 1 {
            let claimants: Vec<&str> = claims.iter().map(|claim| claim.0).collect();
            conflicts.push(format!(
                "identity key '{key}' claimed by {}",
                claimants.join(", ")
            ));
        }
    }
    if conflicts.is_empty() {
        String::new()
    } else {
        format!("env plan conflict: {}", conflicts.join("; "))
    }
}

/// Decode shards.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn decode_shards(outputs: &[TargetOutput]) -> Result<Vec<EnvRecord>, CollectError> {
    let mut records = Vec::new();
    for output in outputs {
        for artifact in &output.artifacts {
            if !is_shard_artifact(&artifact.exec_path) {
                continue;
            }
            let shard = decode_validated(&artifact.bytes).map_err(|error| CollectError::Shard {
                path: artifact.exec_path.display().to_string(),
                error,
            })?;
            records.push(EnvRecord {
                producer: shard.producer,
                integration: shard.integration,
                entries: shard
                    .entries
                    .into_iter()
                    .map(|entry| EnvEntry {
                        key: entry.key,
                        value: entry.value,
                        exec_path: entry.exec_path,
                    })
                    .collect(),
            });
        }
    }
    Ok(records)
}

/// Exec matches.
#[must_use]
#[inline]
pub fn exec_matches(artifact_path: &Path, exec_path: &str) -> bool {
    dx_bep::exec_matches(artifact_path, exec_path)
}

/// Fingerprint.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn fingerprint(records: &[EnvRecord]) -> Result<String, dx_fingerprint::FingerprintError> {
    let merged = merge_records(records);
    let view: Vec<FingerprintRecord<'_>> = merged
        .iter()
        .map(|record| FingerprintRecord {
            entries: record
                .entries
                .iter()
                .map(|entry| FingerprintEntry {
                    exec_path: entry.exec_path.as_str(),
                    key: entry.key.as_str(),
                    value: entry.value.as_str(),
                })
                .collect(),
            integration: record.integration.as_str(),
            producer: record.producer.as_str(),
        })
        .collect();
    dx_fingerprint::to_json(&view)
}

/// Is shard artifact.
#[must_use]
#[inline]
pub fn is_shard_artifact(path: &Path) -> bool {
    dx_bep::is_shard_artifact(path, SHARD_SUFFIX)
}

/// Merge records.
#[must_use]
#[inline]
pub fn merge_records(records: &[EnvRecord]) -> Vec<EnvRecord> {
    let mut owners: MergeIndex<'_> = BTreeMap::new();
    for record in records {
        let owned = owners
            .entry((record.producer.as_str(), record.integration.as_str()))
            .or_default();
        for entry in &record.entries {
            let _unused = owned
                .entry((
                    entry.key.as_str(),
                    entry.value.as_str(),
                    entry.exec_path.as_str(),
                ))
                .or_insert(entry);
        }
    }
    owners
        .into_iter()
        .map(|((producer, integration), entries)| EnvRecord {
            producer: producer.to_owned(),
            integration: integration.to_owned(),
            entries: entries.into_values().cloned().collect(),
        })
        .collect()
}

/// Plan digest.
#[must_use]
#[inline]
pub fn plan_digest(fingerprint: &str) -> [u8; 32] {
    digest(fingerprint.as_bytes())
}

fn plan_projection(
    records: &[EnvRecord],
    outputs: &[TargetOutput],
) -> Result<Vec<ProjectionEntry>, CollectError> {
    let bound = bound_entries(records);
    let backing_paths = backing_artifact_paths(outputs)?;
    let resolved = bind_artifacts(&bound, &backing_paths)?;
    let mut projection: Vec<ProjectionEntry> = bound
        .iter()
        .zip(&resolved)
        .map(|((_, entry), artifact)| ProjectionEntry {
            key: entry.key.clone(),
            value: entry.value.clone(),
            artifact: (*artifact).to_owned(),
        })
        .collect();
    projection.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(projection)
}

/// Repository target.
#[must_use]
#[inline]
pub fn repository_target(repo: &str) -> String {
    format!("@{repo}//{}", dx_families::repo_relative(dx_families::ENV))
}

/// Resolve scope.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn resolve_scope(targets: &[String]) -> Result<EnvScope, ScopeError> {
    match resolve_exact_target(targets) {
        Ok(None) => Ok(EnvScope::Repository),
        Ok(Some(label)) => Ok(EnvScope::Exact(label)),
        Err(ExactScopeError::MultipleTargets { count }) => {
            Err(ScopeError::MultipleTargets { count })
        }
        Err(ExactScopeError::TargetPattern { value }) => Err(ScopeError::TargetPattern { value }),
        Err(ExactScopeError::NotTargetLabel { value }) => Err(ScopeError::NotTargetLabel { value }),
    }
}

/// Scope targets.
#[must_use]
#[inline]
pub fn scope_targets(scope: &EnvScope, repo: &str) -> Vec<String> {
    match scope {
        EnvScope::Repository => vec![repository_target(repo)],
        EnvScope::Exact(label) => vec![label.clone()],
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
