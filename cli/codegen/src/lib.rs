//! Codegen plan scopes, shard decoding, merging and projection.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use codegen_shard::{Error, decode_validated};
use dx_bep::TargetOutput;
use dx_digest::blake3 as digest;
use dx_roots::{ExactScopeError, resolve_exact_target};
use serde::Serialize;

/// Bazel output group that carries the codegen plans.
pub const OUTPUT_GROUP: &str = "dx_codegen_plans";

/// File suffix of codegen shard artifacts.
pub const SHARD_SUFFIX: &str = ".dxcodegen.pb";

/// File suffix of codegen source list artifacts.
pub const SOURCES_SUFFIX: &str = ".dxcodegen.src";

/// Label of the codegen plan aspect.
pub const CODEGEN_ASPECT: &str = "core/codegen:codegen.bzl%dx_codegen_plan_aspect";

/// Rule kinds of generated libraries that depend on a schema.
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

/// What a codegen run covers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CodegenScope {
    /// One exact target.
    Exact(String),
    /// The whole repository.
    Repository,
}

/// Why a target list is not a valid codegen scope.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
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
        /// The rejected target.
        value: String,
    },
    /// The target is a pattern.
    #[error("invalid target {value:?}: patterns never select codegen")]
    TargetPattern {
        /// The rejected target.
        value: String,
    },
}

/// One generated file claimed by a codegen shard.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodegenEntry {
    /// Exec path of the generated artifact.
    pub exec_path: String,
    /// Import root of the generated file.
    pub import_root: String,
    /// Path of the generated file in the source tree.
    pub logical_path: String,
    /// Namespace of the generated file.
    pub namespace: String,
    /// Checked-in path the generated file replaces.
    pub replaces: String,
}

/// The entries one producer generates for one language.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodegenRecord {
    /// Generated files.
    pub entries: Vec<CodegenEntry>,
    /// Language of the generated files.
    pub language: String,
    /// Label of the producing target.
    pub producer: String,
}

/// Why a codegen plan could not be collected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CollectError {
    /// The build event stream is unusable.
    #[error("{0}")]
    Bep(#[from] dx_bep::BepError),
    /// Two producers claim the same path.
    #[error("{0}")]
    Conflict(String),
    /// Several entries match one artifact.
    #[error("duplicate artifact {exec_path:?}: claimed by {claimants:?}")]
    DuplicateArtifact {
        /// Entries that claim the artifact.
        claimants: Vec<String>,
        /// Exec path that matched.
        exec_path: String,
    },
    /// The plan fingerprint could not be built.
    #[error("{0}")]
    Fingerprint(#[from] dx_fingerprint::FingerprintError),
    /// An entry has no generated artifact.
    #[error(
        "missing artifact for {producer} {logical_path:?}: no BEP artifact matches {exec_path:?}"
    )]
    MissingArtifact {
        /// Exec path that matched nothing.
        exec_path: String,
        /// Path of the generated file in the source tree.
        logical_path: String,
        /// Label of the producing target.
        producer: String,
    },
    /// A shard failed to decode.
    #[error("invalid shard {path:?}: {error}")]
    Shard {
        /// Why decoding failed.
        error: Error,
        /// Exec path of the shard.
        path: String,
    },
    /// An artifact has no entry.
    #[error("unreported artifact {path:?}: claimed by no entry")]
    UnreportedArtifact {
        /// Exec path of the artifact.
        path: String,
    },
}

/// The merged plan of one codegen run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CollectedPlan {
    /// Digest of the fingerprint.
    pub digest: [u8; 32],
    /// Fingerprint of the merged records.
    pub fingerprint: String,
    /// Generated files in logical path order.
    pub projection: Vec<ProjectionEntry>,
    /// Merged records.
    pub records: Vec<CodegenRecord>,
    /// Source files the generators read.
    pub sources: Vec<String>,
}

/// One generated file and the artifact that provides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionEntry {
    /// Exec path of the generated artifact.
    pub artifact: String,
    /// Import root of the generated file.
    pub import_root: String,
    /// Path of the generated file in the source tree.
    pub logical_path: String,
    /// Namespace of the generated file.
    pub namespace: String,
    /// Checked-in path the generated file replaces.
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

/// Whether the rule class generates code from a schema.
#[inline]
#[must_use]
pub fn is_library_kind(rule_class: &str) -> bool {
    LIBRARY_KINDS.contains(&rule_class)
}

/// Quotes a label for a Bazel query.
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

/// Returns the schema and its projections, sorted and deduplicated.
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

/// Turns a target list into a codegen scope.
///
/// # Errors
///
/// Returns an error when the targets are patterns or more than one.
#[inline]
pub fn resolve_scope(targets: &[String]) -> Result<CodegenScope, ScopeError> {
    match resolve_exact_target(targets) {
        Ok(None) => Ok(CodegenScope::Repository),
        Ok(Some(label)) => Ok(CodegenScope::Exact(label)),
        Err(ExactScopeError::MultipleTargets { count }) => {
            Err(ScopeError::MultipleTargets { count })
        }
        Err(ExactScopeError::TargetPattern { value }) => Err(ScopeError::TargetPattern { value }),
        Err(ExactScopeError::NotTargetLabel { value }) => Err(ScopeError::NotTargetLabel { value }),
    }
}

/// Label of the codegen aspect in the `rules_dx` repository.
#[inline]
#[must_use]
pub fn aspect_label(repo: &str) -> String {
    format!("@{repo}//{CODEGEN_ASPECT}")
}

/// Label of the repository-wide codegen target.
#[inline]
#[must_use]
pub fn repository_target(repo: &str) -> String {
    format!(
        "@{repo}//{}",
        dx_families::repo_relative(dx_families::CODEGEN)
    )
}

/// Bazel targets that build the scope.
#[inline]
#[must_use]
pub fn scope_targets(scope: &CodegenScope, repo: &str) -> Vec<String> {
    match *scope {
        CodegenScope::Repository => vec![repository_target(repo)],
        CodegenScope::Exact(ref label) => vec![label.clone()],
    }
}

/// Whether the path is a codegen shard.
#[inline]
#[must_use]
pub fn is_shard_artifact(path: &Path) -> bool {
    dx_bep::is_shard_artifact(path, SHARD_SUFFIX)
}

/// Whether the artifact path ends with the exec path.
#[inline]
#[must_use]
pub fn exec_matches(artifact_path: &Path, exec_path: &str) -> bool {
    dx_bep::exec_matches(artifact_path, exec_path)
}

/// Decodes every shard in the build outputs.
///
/// # Errors
///
/// Returns an error when a shard does not decode.
#[inline]
pub fn decode_shards(outputs: &[TargetOutput]) -> Result<Vec<CodegenRecord>, CollectError> {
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
            records.push(CodegenRecord {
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
            });
        }
    }
    Ok(records)
}

fn generated_artifact_paths(outputs: &[TargetOutput]) -> Result<Vec<String>, CollectError> {
    let mut paths = dx_bep::non_shard_artifact_paths(outputs, SHARD_SUFFIX)?;
    paths.retain(|path| !path.ends_with(SOURCES_SUFFIX));
    Ok(paths)
}

/// Lists the source files named by the build outputs.
#[inline]
#[must_use]
pub fn decode_sources(outputs: &[TargetOutput]) -> Vec<String> {
    let mut sources = BTreeSet::new();
    for output in outputs {
        for artifact in &output.artifacts {
            if dx_bep::is_shard_artifact(&artifact.exec_path, SOURCES_SUFFIX) {
                let text = String::from_utf8_lossy(&artifact.bytes);
                sources.extend(
                    text.lines()
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned),
                );
            }
        }
    }
    sources.into_iter().collect()
}

fn bound_entries(records: &[CodegenRecord]) -> Vec<(&CodegenRecord, &CodegenEntry)> {
    records
        .iter()
        .flat_map(|record| record.entries.iter().map(move |entry| (record, entry)))
        .filter(|pair| !pair.1.exec_path.is_empty())
        .collect()
}

fn bind_artifacts<'paths>(
    bound: &Bound<'_>,
    generated_paths: &'paths [String],
) -> Result<Vec<&'paths str>, CollectError> {
    let mut resolved: Vec<&str> = Vec::with_capacity(bound.len());
    for &(record, entry) in bound {
        let matches: Vec<&String> = generated_paths
            .iter()
            .filter(|path| dx_bep::suffix_matches(path, &entry.exec_path))
            .collect();
        match (matches.first(), matches.len()) {
            (None, _) => {
                return Err(CollectError::MissingArtifact {
                    exec_path: entry.exec_path.clone(),
                    logical_path: entry.logical_path.clone(),
                    producer: record.producer.clone(),
                });
            }
            (Some(only), 1) => resolved.push(only.as_str()),
            (Some(_), _) => {
                return Err(CollectError::DuplicateArtifact {
                    claimants: matches.into_iter().cloned().collect(),
                    exec_path: entry.exec_path.clone(),
                });
            }
        }
    }
    for path in generated_paths {
        let claimants: Vec<(&CodegenRecord, &CodegenEntry)> = bound
            .iter()
            .filter(|pair| dx_bep::suffix_matches(path, &pair.1.exec_path))
            .map(|&(record, entry)| (record, entry))
            .collect();
        let Some(&(_, first)) = claimants.first() else {
            return Err(CollectError::UnreportedArtifact { path: path.clone() });
        };
        if claimants.len() > 1 {
            let exec = first.exec_path.clone();
            let rendered: Vec<String> = claimants
                .iter()
                .map(|&(record, entry)| format!("{}:{}", record.producer, entry.logical_path))
                .collect();
            return Err(CollectError::DuplicateArtifact {
                claimants: rendered,
                exec_path: exec,
            });
        }
    }
    Ok(resolved)
}

/// Merges records that share a producer and language.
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

/// Describes logical paths that several producers claim.
#[inline]
#[must_use]
pub fn conflict_error(records: &[CodegenRecord]) -> String {
    type Claim<'data> = (
        &'data str,
        &'data str,
        &'data str,
        &'data str,
        &'data str,
        &'data str,
    );
    let mut by_path: BTreeMap<&str, BTreeSet<Claim<'_>>> = BTreeMap::new();
    for record in records {
        for entry in &record.entries {
            let _new = by_path
                .entry(entry.logical_path.as_str())
                .or_default()
                .insert((
                    record.producer.as_str(),
                    record.language.as_str(),
                    entry.import_root.as_str(),
                    entry.namespace.as_str(),
                    entry.exec_path.as_str(),
                    entry.replaces.as_str(),
                ));
        }
    }
    let mut conflicts = Vec::new();
    for (path, claims) in &by_path {
        if claims.len() > 1 {
            let claimants: Vec<&str> = claims.iter().map(|claim| claim.0).collect();
            conflicts.push(format!(
                "logical path '{path}' claimed by {}",
                claimants.join(", ")
            ));
        }
    }
    if conflicts.is_empty() {
        String::new()
    } else {
        format!("codegen path conflict: {}", conflicts.join("; "))
    }
}

/// Fingerprints the merged records.
///
/// # Errors
///
/// Returns an error when the records cannot be serialised.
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

/// Digest of a plan fingerprint.
#[inline]
#[must_use]
pub fn plan_digest(fingerprint: &str) -> [u8; 32] {
    digest(fingerprint.as_bytes())
}

/// Builds the merged plan from the build outputs.
///
/// # Errors
///
/// Returns an error when shards conflict or artifacts do not match entries.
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
        sources: decode_sources(outputs),
    })
}

fn plan_projection(
    records: &[CodegenRecord],
    outputs: &[TargetOutput],
) -> Result<Vec<ProjectionEntry>, CollectError> {
    let bound = bound_entries(records);
    let generated_paths = generated_artifact_paths(outputs)?;
    let resolved = bind_artifacts(&bound, &generated_paths)?;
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
    Ok(projection)
}
