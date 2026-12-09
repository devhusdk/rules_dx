extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use dx_bep::TargetOutput;
use dx_digest::blake3 as digest;
use dx_roots::{ExactScopeError, resolve_exact_target};
use env_shard::{Error, decode_validated};
use serde::Serialize;

pub const ENV_ASPECT: &str = "core/env/private:plan.bzl%dx_env_plan_aspect";

pub const OUTPUT_GROUP: &str = "dx_env_plans";

pub const SHARD_SUFFIX: &str = ".dxenv.pb";

type Bound<'rec> = [(&'rec EnvRecord, &'rec EnvEntry)];

type Claim<'src> = (&'src str, &'src str, &'src str, &'src str, &'src str);

type MergeIndex<'src> =
    BTreeMap<(&'src str, &'src str), BTreeMap<(&'src str, &'src str, &'src str), &'src EnvEntry>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvScope {
    Exact(String),
    Repository,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScopeError {
    #[error("expected at most one target, found {count}")]
    MultipleTargets { count: usize },
    #[error("invalid target {value:?}: want an exact // or @ label")]
    NotTargetLabel { value: String },
    #[error("invalid target {value:?}: patterns never select env")]
    TargetPattern { value: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvEntry {
    pub exec_path: String,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvRecord {
    pub entries: Vec<EnvEntry>,
    pub integration: String,
    pub producer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CollectError {
    #[error("ambiguous artifact {exec_path:?}: matches {artifacts:?}")]
    AmbiguousArtifact {
        artifacts: Vec<String>,
        exec_path: String,
    },
    #[error("{0}")]
    Bep(#[from] dx_bep::BepError),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    #[error("missing artifact for {producer} {key:?}: no BEP artifact matches {exec_path:?}")]
    MissingArtifact {
        exec_path: String,
        key: String,
        producer: String,
    },
    #[error("invalid shard {path:?}: {error}")]
    Shard { error: Error, path: String },
    #[error("unreported artifact {path:?}: claimed by no entry")]
    UnreportedArtifact { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedPlan {
    pub digest: [u8; 32],
    pub fingerprint: String,
    pub projection: Vec<ProjectionEntry>,
    pub records: Vec<EnvRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionEntry {
    pub artifact: String,
    pub key: String,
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

#[must_use]
#[inline]
pub fn aspect_label(repo: &str) -> String {
    format!("@{repo}//{ENV_ASPECT}")
}

#[must_use]
#[inline]
pub fn repository_target(repo: &str) -> String {
    format!("@{repo}//{}", dx_families::repo_relative(dx_families::ENV))
}

#[must_use]
#[inline]
pub fn scope_targets(scope: &EnvScope, repo: &str) -> Vec<String> {
    match scope.clone() {
        EnvScope::Repository => vec![repository_target(repo)],
        EnvScope::Exact(label) => vec![label],
    }
}

#[must_use]
#[inline]
pub fn is_shard_artifact(path: &Path) -> bool {
    dx_bep::is_shard_artifact(path, SHARD_SUFFIX)
}

#[must_use]
#[inline]
pub fn exec_matches(artifact_path: &Path, exec_path: &str) -> bool {
    dx_bep::exec_matches(artifact_path, exec_path)
}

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

#[must_use]
#[inline]
pub fn plan_digest(fingerprint: &str) -> [u8; 32] {
    digest(fingerprint.as_bytes())
}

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
