//! Collects env shards into one deterministic env plan.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use dx_bep::TargetOutput;
use dx_digest::blake3 as digest;
use dx_roots::{ExactScopeError, resolve_exact_target};
use env_shard::{Error, decode_validated};
use serde::Serialize;

/// The aspect label, relative to the repository, that emits env plans.
pub const ENV_ASPECT: &str = "core/env/private:plan.bzl%dx_env_plan_aspect";

/// The output group the aspect writes shards to.
pub const OUTPUT_GROUP: &str = "dx_env_plans";

/// The file suffix of an env shard artifact.
pub const SHARD_SUFFIX: &str = ".dxenv.pb";

type Bound<'rec> = [(&'rec EnvRecord, &'rec EnvEntry)];

type Claim<'src> = (&'src str, &'src str, &'src str, &'src str, &'src str);

type MergeIndex<'src> =
    BTreeMap<(&'src str, &'src str), BTreeMap<(&'src str, &'src str, &'src str), &'src EnvEntry>>;

/// Which targets an env plan covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvScope {
    /// One exact target label.
    Exact(String),
    /// The whole repository.
    Repository,
}

/// Why a target list is not a valid env scope.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    /// More than one target was given.
    #[error("expected at most one target, found {count}")]
    MultipleTargets {
        /// How many targets were given.
        count: usize,
    },
    /// The target is not an exact label.
    #[error("invalid target {value:?}: want an exact // or @ label")]
    NotTargetLabel {
        /// The offending target.
        value: String,
    },
    /// The target is a pattern.
    #[error("invalid target {value:?}: patterns never select env")]
    TargetPattern {
        /// The offending target.
        value: String,
    },
}

/// One env entry of a shard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvEntry {
    /// The path of the backing artifact, empty when there is none.
    pub exec_path: String,
    /// The identity key.
    pub key: String,
    /// The identity value.
    pub value: String,
}

/// The entries one producer contributes for one integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvRecord {
    /// The entries.
    pub entries: Vec<EnvEntry>,
    /// The integration the entries belong to.
    pub integration: String,
    /// The producing label.
    pub producer: String,
}

/// Why collecting shards failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectError {
    /// Several artifacts match one exec path.
    #[error("ambiguous artifact {exec_path:?}: matches {artifacts:?}")]
    AmbiguousArtifact {
        /// The matching artifacts.
        artifacts: Vec<String>,
        /// The exec path they match.
        exec_path: String,
    },
    /// The build event protocol stream is invalid.
    #[error("{0}")]
    Bep(#[from] dx_bep::BepError),
    /// Two producers claim one identity key.
    #[error("{0}")]
    Conflict(String),
    /// The plan could not be fingerprinted.
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    /// An entry names an artifact that was not reported.
    #[error("missing artifact for {producer} {key:?}: no BEP artifact matches {exec_path:?}")]
    MissingArtifact {
        /// The exec path with no artifact.
        exec_path: String,
        /// The entry key.
        key: String,
        /// The producing label.
        producer: String,
    },
    /// A shard failed to decode or validate.
    #[error("invalid shard {path:?}: {error}")]
    Shard {
        /// Why the shard is invalid.
        error: Error,
        /// The shard path.
        path: String,
    },
    /// An artifact is claimed by no entry.
    #[error("unreported artifact {path:?}: claimed by no entry")]
    UnreportedArtifact {
        /// The unclaimed artifact path.
        path: String,
    },
}

/// A decoded, merged and fingerprinted env plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedPlan {
    /// The blake3 digest of the fingerprint.
    pub digest: [u8; 32],
    /// The canonical JSON fingerprint.
    pub fingerprint: String,
    /// The artifact-backed entries.
    pub projection: Vec<ProjectionEntry>,
    /// The merged records.
    pub records: Vec<EnvRecord>,
}

/// An env entry together with the artifact that backs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionEntry {
    /// The backing artifact path.
    pub artifact: String,
    /// The identity key.
    pub key: String,
    /// The identity value.
    pub value: String,
}

#[derive(Serialize)]
struct FingerprintEntry<'src> {
    exec_path: &'src str,
    key: &'src str,
    value: &'src str,
}

#[derive(Serialize)]
struct FingerprintRecord<'src> {
    entries: Vec<FingerprintEntry<'src>>,
    integration: &'src str,
    producer: &'src str,
}

/// Resolves the requested targets to a scope.
///
/// # Errors
///
/// Fails when more than one target is given or the target is not an exact label.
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

/// The full label of the env aspect in `repo`.
#[must_use]
#[inline]
pub fn aspect_label(repo: &str) -> String {
    format!("@{repo}//{ENV_ASPECT}")
}

/// The label of the repository-wide env target in `repo`.
#[must_use]
#[inline]
pub fn repository_target(repo: &str) -> String {
    format!("@{repo}//{}", dx_families::repo_relative(dx_families::ENV))
}

/// The targets to build for a scope.
#[must_use]
#[inline]
pub fn scope_targets(scope: &EnvScope, repo: &str) -> Vec<String> {
    match scope.clone() {
        EnvScope::Repository => vec![repository_target(repo)],
        EnvScope::Exact(label) => vec![label],
    }
}

/// Whether `path` is an env shard artifact.
#[must_use]
#[inline]
pub fn is_shard_artifact(path: &Path) -> bool {
    dx_bep::is_shard_artifact(path, SHARD_SUFFIX)
}

/// Whether the artifact path ends with the exec path.
#[must_use]
#[inline]
pub fn exec_matches(artifact_path: &Path, exec_path: &str) -> bool {
    dx_bep::exec_matches(artifact_path, exec_path)
}

/// Decodes every shard artifact in the outputs.
///
/// # Errors
///
/// Fails when a shard does not decode or validate.
#[inline]
pub fn decode_shards(outputs: &[TargetOutput]) -> Result<Vec<EnvRecord>, CollectError> {
    let mut records = Vec::new();
    for output in outputs {
        for artifact in &output.artifacts {
            if !is_shard_artifact(&artifact.exec_path) {
                continue;
            }
            let shard = decode_validated(&artifact.bytes).map_err(|error| CollectError::Shard {
                error,
                path: artifact.exec_path.display().to_string(),
            })?;
            records.push(EnvRecord {
                entries: shard
                    .entries
                    .into_iter()
                    .map(|entry| EnvEntry {
                        exec_path: entry.exec_path,
                        key: entry.key,
                        value: entry.value,
                    })
                    .collect(),
                integration: shard.integration,
                producer: shard.producer,
            });
        }
    }
    Ok(records)
}

fn backing_artifact_paths(outputs: &[TargetOutput]) -> Result<Vec<String>, CollectError> {
    Ok(dx_bep::non_shard_artifact_paths(outputs, SHARD_SUFFIX)?)
}

fn bound_entries(records: &[EnvRecord]) -> Vec<(&EnvRecord, &EnvEntry)> {
    records
        .iter()
        .flat_map(|record| record.entries.iter().map(move |entry| (record, entry)))
        .filter(|pair| !pair.1.exec_path.is_empty())
        .collect()
}

fn bind_artifacts<'path>(
    bound: &Bound<'_>,
    backing_paths: &'path [String],
) -> Result<Vec<&'path str>, CollectError> {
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
    for pair in bound {
        let (record, entry) = (pair.0, pair.1);
        let matches = by_suffix
            .get(entry.exec_path.as_str())
            .map_or(&[][..], Vec::as_slice);
        match *matches {
            [] => {
                return Err(CollectError::MissingArtifact {
                    exec_path: entry.exec_path.clone(),
                    key: entry.key.clone(),
                    producer: record.producer.clone(),
                });
            }
            [only] => resolved.push(only),
            _ => {
                return Err(CollectError::AmbiguousArtifact {
                    artifacts: matches.iter().map(|path| (*path).to_owned()).collect(),
                    exec_path: entry.exec_path.clone(),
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

/// Merges duplicate entries and sorts records by producer and integration.
#[must_use]
#[inline]
pub fn merge_records(records: &[EnvRecord]) -> Vec<EnvRecord> {
    let mut owners: MergeIndex<'_> = BTreeMap::new();
    for record in records {
        let owned = owners
            .entry((record.producer.as_str(), record.integration.as_str()))
            .or_default();
        for entry in &record.entries {
            let _slot = owned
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
            entries: entries.into_values().cloned().collect(),
            integration: integration.to_owned(),
            producer: producer.to_owned(),
        })
        .collect()
}

/// Describes identity keys claimed by more than one producer, empty when none.
#[must_use]
#[inline]
pub fn conflict_error(records: &[EnvRecord]) -> String {
    let mut by_key: BTreeMap<&str, BTreeSet<Claim<'_>>> = BTreeMap::new();
    for record in records {
        for entry in &record.entries {
            let _new = by_key.entry(entry.key.as_str()).or_default().insert((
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

/// The canonical JSON fingerprint of the merged records.
///
/// # Errors
///
/// Fails when the records cannot be serialized.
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

/// The blake3 digest of a fingerprint.
#[must_use]
#[inline]
pub fn plan_digest(fingerprint: &str) -> [u8; 32] {
    digest(fingerprint.as_bytes())
}

/// Decodes, merges and fingerprints the shards of the outputs.
///
/// # Errors
///
/// Fails when a shard is invalid, producers conflict or an artifact does not bind.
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
        digest,
        fingerprint: rendered,
        projection,
        records: merged,
    })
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
        .map(|(pair, artifact)| ProjectionEntry {
            artifact: (*artifact).to_owned(),
            key: pair.1.key.clone(),
            value: pair.1.value.clone(),
        })
        .collect();
    projection.sort_by(|left, right| left.key.cmp(&right.key));
    Ok(projection)
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
