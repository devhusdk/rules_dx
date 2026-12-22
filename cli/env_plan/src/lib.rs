extern crate alloc;

use alloc::collections::BTreeMap;

use dx_bep::TargetOutput;
use dx_bep::shards::{self, BindError};
use dx_digest::blake3 as digest;
use env_shard::{Error, decode_validated};
use serde::Serialize;

pub const ENV_ASPECT: &str = "core/env/private:plan.bzl%dx_env_plan_aspect";

pub const OUTPUT_GROUP: &str = "dx_env_plans";

pub const SHARD_SUFFIX: &str = ".dxenv.pb";

type MergeIndex<'src> =
    BTreeMap<(&'src str, &'src str), BTreeMap<(&'src str, &'src str, &'src str), &'src EnvEntry>>;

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

#[inline]
pub fn decode_shards(outputs: &[TargetOutput]) -> Result<Vec<EnvRecord>, CollectError> {
    let decoded =
        shards::decode_shards(outputs, SHARD_SUFFIX, decode_validated).map_err(|invalid| {
            CollectError::Shard {
                error: invalid.error,
                path: invalid.path,
            }
        })?;
    Ok(decoded
        .into_iter()
        .map(|shard| EnvRecord {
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
        })
        .collect())
}

fn bound_entries(records: &[EnvRecord]) -> Vec<(&EnvRecord, &EnvEntry)> {
    records
        .iter()
        .flat_map(|record| record.entries.iter().map(move |entry| (record, entry)))
        .filter(|pair| !pair.1.exec_path.is_empty())
        .collect()
}

fn bind_error(error: BindError<'_, (&EnvRecord, &EnvEntry)>) -> CollectError {
    match error {
        BindError::Ambiguous { artifacts, entry } => CollectError::AmbiguousArtifact {
            artifacts,
            exec_path: entry.1.exec_path.clone(),
        },
        BindError::Missing { entry } => CollectError::MissingArtifact {
            exec_path: entry.1.exec_path.clone(),
            key: entry.1.key.clone(),
            producer: entry.0.producer.clone(),
        },
        BindError::Unreported { path } => CollectError::UnreportedArtifact { path },
    }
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
    let claims = records.iter().flat_map(|record| {
        record.entries.iter().map(move |entry| {
            (
                entry.key.as_str(),
                record.producer.as_str(),
                (
                    record.integration.as_str(),
                    entry.value.as_str(),
                    entry.exec_path.as_str(),
                ),
            )
        })
    });
    shards::claim_conflicts("identity key", claims).map_or_else(String::new, |conflicts| {
        format!("env plan conflict: {conflicts}")
    })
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
    let backing_paths = shards::non_shard_artifact_paths(outputs, SHARD_SUFFIX)?;
    let resolved = shards::bind_artifacts(&bound, |pair| pair.1.exec_path.as_str(), &backing_paths)
        .map_err(bind_error)?;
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
