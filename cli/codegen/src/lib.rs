extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};

use codegen_shard::{Error, decode_validated};
use dx_bep::TargetOutput;
use dx_bep::shards::{self, BindError};
use dx_digest::blake3 as digest;
use serde::Serialize;

pub const OUTPUT_GROUP: &str = "dx_codegen_plans";

pub const SHARD_SUFFIX: &str = ".dxcodegen.pb";

pub const CODEGEN_ASPECT: &str = "core/codegen:codegen.bzl%dx_codegen_plan_aspect";

pub const LIBRARY_KINDS: &[&str] = &[
    "api_spec_go_client",
    "api_spec_python_client",
    "api_spec_rust_client",
    "api_spec_typescript_client",
    "avro_cc_library",
    "avro_java_library",
    "capnproto_cc_library",
    "capnproto_java_library",
    "_capnp_rust_srcs",
    "flatbuffers_cc_library",
    "flatbuffers_java_library",
    "_flatbuffers_rust_srcs",
    "thrift_cc_library",
    "thrift_java_library",
    "_thrift_rust_srcs",
    "rust_prost_library",
];

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodegenEntry {
    pub exec_path: String,
    pub import_root: String,
    pub logical_path: String,
    pub namespace: String,
    pub replaces: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodegenRecord {
    pub entries: Vec<CodegenEntry>,
    pub language: String,
    pub producer: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CollectError {
    #[error("{0}")]
    Bep(#[from] dx_bep::BepError),
    #[error("{0}")]
    Conflict(String),
    #[error("duplicate artifact {exec_path:?}: claimed by {claimants:?}")]
    DuplicateArtifact {
        claimants: Vec<String>,
        exec_path: String,
    },
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    #[error(
        "missing artifact for {producer} {logical_path:?}: no BEP artifact matches {exec_path:?}"
    )]
    MissingArtifact {
        exec_path: String,
        logical_path: String,
        producer: String,
    },
    #[error("invalid shard {path:?}: {error}")]
    Shard { error: Error, path: String },
    #[error("unreported artifact {path:?}: claimed by no entry")]
    UnreportedArtifact { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CollectedPlan {
    pub digest: [u8; 32],
    pub fingerprint: String,
    pub projection: Vec<ProjectionEntry>,
    pub records: Vec<CodegenRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionEntry {
    pub artifact: String,
    pub import_root: String,
    pub logical_path: String,
    pub namespace: String,
    pub replaces: String,
}

type Bound<'data> = [(&'data CodegenRecord, &'data CodegenEntry)];

type MergeIndex<'data> = BTreeMap<
    (&'data str, &'data str),
    BTreeMap<(&'data str, &'data str, &'data str, &'data str, &'data str), &'data CodegenEntry>,
>;

#[derive(Serialize)]
struct FingerprintEntry<'data> {
    exec_path: &'data str,
    import_root: &'data str,
    logical_path: &'data str,
    namespace: &'data str,
    read_only: bool,
    replaces: &'data str,
}

#[derive(Serialize)]
struct FingerprintRecord<'data> {
    entries: Vec<FingerprintEntry<'data>>,
    language: &'data str,
    producer: &'data str,
}

#[inline]
#[must_use]
pub fn is_library_kind(rule_class: &str) -> bool {
    LIBRARY_KINDS.contains(&rule_class)
}

#[inline]
#[must_use]
pub fn quote_label(label: &str) -> String {
    let mut quoted = String::with_capacity(label.len().saturating_add(2));
    quoted.push('"');
    for ch in label.chars() {
        match ch {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

#[inline]
#[must_use]
pub fn expand_roots(schema: &str, projections: &[String]) -> Vec<String> {
    let mut roots: Vec<String> = Vec::with_capacity(projections.len().saturating_add(1));
    roots.push(schema.to_owned());
    roots.extend(projections.iter().cloned());
    roots.sort();
    roots.dedup();
    roots
}

#[inline]
#[must_use]
pub fn aspect_label(repo: &str) -> String {
    format!("@{repo}//{CODEGEN_ASPECT}")
}

#[inline]
#[must_use]
pub fn repository_target(repo: &str) -> String {
    format!(
        "@{repo}//{}",
        dx_families::repo_relative(dx_families::CODEGEN)
    )
}

#[inline]
pub fn decode_shards(outputs: &[TargetOutput]) -> Result<Vec<CodegenRecord>, CollectError> {
    let decoded =
        shards::decode_shards(outputs, SHARD_SUFFIX, decode_validated).map_err(|invalid| {
            CollectError::Shard {
                error: invalid.error,
                path: invalid.path,
            }
        })?;
    Ok(decoded
        .into_iter()
        .map(|shard| CodegenRecord {
            entries: shard
                .entries
                .into_iter()
                .map(|entry| CodegenEntry {
                    exec_path: entry.exec_path,
                    import_root: entry.import_root,
                    logical_path: entry.logical_path,
                    namespace: entry.namespace,
                    replaces: entry.replaces,
                })
                .collect(),
            language: shard.language,
            producer: shard.producer,
        })
        .collect())
}

fn expand_directories(
    records: Vec<CodegenRecord>,
    generated_paths: &[String],
) -> Vec<CodegenRecord> {
    let mut files_by_directory: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for path in generated_paths {
        let file = shards::below_output_root(path);
        let mut rest = file;
        while let Some((directory, _)) = rest.rsplit_once('/')
            && !directory.is_empty()
        {
            let _new = files_by_directory
                .entry(directory)
                .or_default()
                .insert(file);
            rest = directory;
        }
    }
    records
        .into_iter()
        .map(|record| CodegenRecord {
            entries: record
                .entries
                .into_iter()
                .flat_map(|entry| {
                    files_by_directory
                        .get(entry.exec_path.as_str())
                        .map_or_else(
                            || vec![entry.clone()],
                            |files| directory_files(&entry, files),
                        )
                })
                .collect(),
            ..record
        })
        .collect()
}

fn directory_files(directory: &CodegenEntry, files: &BTreeSet<&str>) -> Vec<CodegenEntry> {
    files
        .iter()
        .filter_map(|file| {
            let below = file.strip_prefix(directory.exec_path.as_str())?;
            Some(CodegenEntry {
                exec_path: (*file).to_owned(),
                logical_path: format!("{}{below}", directory.logical_path),
                ..directory.clone()
            })
        })
        .collect()
}

fn bound_entries(records: &[CodegenRecord]) -> Vec<(&CodegenRecord, &CodegenEntry)> {
    records
        .iter()
        .flat_map(|record| record.entries.iter().map(move |entry| (record, entry)))
        .filter(|pair| !pair.1.exec_path.is_empty())
        .collect()
}

fn bind_error(error: BindError<'_, (&CodegenRecord, &CodegenEntry)>) -> CollectError {
    match error {
        BindError::Ambiguous { artifacts, entry } => CollectError::DuplicateArtifact {
            claimants: artifacts,
            exec_path: entry.1.exec_path.clone(),
        },
        BindError::Missing { entry } => CollectError::MissingArtifact {
            exec_path: entry.1.exec_path.clone(),
            logical_path: entry.1.logical_path.clone(),
            producer: entry.0.producer.clone(),
        },
        BindError::Unreported { path } => CollectError::UnreportedArtifact { path },
    }
}

fn bind_artifacts<'paths>(
    bound: &Bound<'_>,
    generated_paths: &'paths [String],
) -> Result<Vec<&'paths str>, CollectError> {
    shards::bind_artifacts(bound, |pair| pair.1.exec_path.as_str(), generated_paths)
        .map_err(bind_error)
}

#[inline]
#[must_use]
pub fn merge_records(records: &[CodegenRecord]) -> Vec<CodegenRecord> {
    let mut owners: MergeIndex<'_> = BTreeMap::new();
    for record in records {
        let owned = owners
            .entry((record.producer.as_str(), record.language.as_str()))
            .or_default();
        for entry in &record.entries {
            let _slot = owned
                .entry((
                    entry.logical_path.as_str(),
                    entry.import_root.as_str(),
                    entry.namespace.as_str(),
                    entry.exec_path.as_str(),
                    entry.replaces.as_str(),
                ))
                .or_insert(entry);
        }
    }
    owners
        .into_iter()
        .map(|((producer, language), entries)| CodegenRecord {
            entries: entries.into_values().cloned().collect(),
            language: language.to_owned(),
            producer: producer.to_owned(),
        })
        .collect()
}

#[inline]
#[must_use]
pub fn conflict_error(records: &[CodegenRecord]) -> String {
    let mut claims = BTreeMap::new();
    for record in records {
        for entry in &record.entries {
            let detail = (
                record.language.as_str(),
                entry.import_root.as_str(),
                entry.namespace.as_str(),
                entry.exec_path.as_str(),
                entry.replaces.as_str(),
            );
            let owner = entry
                .exec_path
                .is_empty()
                .then_some(record.producer.as_str());
            let producer = claims
                .entry((entry.logical_path.as_str(), detail, owner))
                .or_insert(record.producer.as_str());
            *producer = (*producer).min(record.producer.as_str());
        }
    }
    let claims = claims
        .into_iter()
        .map(|((logical_path, detail, _), producer)| (logical_path, producer, detail));
    shards::claim_conflicts("logical path", claims).map_or_else(String::new, |conflicts| {
        format!("codegen path conflict: {conflicts}")
    })
}

#[inline]
pub fn fingerprint(records: &[CodegenRecord]) -> Result<String, dx_fingerprint::FingerprintError> {
    let merged = merge_records(records);
    let view: Vec<FingerprintRecord<'_>> = merged
        .iter()
        .map(|record| FingerprintRecord {
            entries: record
                .entries
                .iter()
                .map(|entry| FingerprintEntry {
                    exec_path: entry.exec_path.as_str(),
                    import_root: entry.import_root.as_str(),
                    logical_path: entry.logical_path.as_str(),
                    namespace: entry.namespace.as_str(),
                    read_only: true,
                    replaces: entry.replaces.as_str(),
                })
                .collect(),
            language: record.language.as_str(),
            producer: record.producer.as_str(),
        })
        .collect();
    dx_fingerprint::to_json(&view)
}

#[inline]
#[must_use]
pub fn plan_digest(fingerprint: &str) -> [u8; 32] {
    digest(fingerprint.as_bytes())
}

#[inline]
pub fn collect_plan(outputs: &[TargetOutput]) -> Result<CollectedPlan, CollectError> {
    let generated_paths = shards::non_shard_artifact_paths(outputs, SHARD_SUFFIX)?;
    let records = expand_directories(decode_shards(outputs)?, &generated_paths);
    let conflict = conflict_error(&records);
    if !conflict.is_empty() {
        return Err(CollectError::Conflict(conflict));
    }
    let merged = merge_records(&records);
    let rendered = fingerprint(&merged)?;
    let digest = digest(rendered.as_bytes());
    let projection = plan_projection(&merged, &generated_paths)?;
    Ok(CollectedPlan {
        digest,
        fingerprint: rendered,
        projection,
        records: merged,
    })
}

fn plan_projection(
    records: &[CodegenRecord],
    generated_paths: &[String],
) -> Result<Vec<ProjectionEntry>, CollectError> {
    let bound = bound_entries(records);
    let resolved = bind_artifacts(&bound, generated_paths)?;
    let mut projection: Vec<ProjectionEntry> = bound
        .iter()
        .zip(&resolved)
        .map(|(pair, artifact)| ProjectionEntry {
            artifact: (*artifact).to_owned(),
            import_root: pair.1.import_root.clone(),
            logical_path: pair.1.logical_path.clone(),
            namespace: pair.1.namespace.clone(),
            replaces: pair.1.replaces.clone(),
        })
        .collect();
    projection.sort_by(|left, right| left.logical_path.cmp(&right.logical_path));
    projection.dedup();
    Ok(projection)
}
