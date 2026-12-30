use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use core::fmt;
use std::fs;
use std::path::PathBuf;
use std::thread;

use serde_json::{Value, json};

use crate::advisory::{self, CACHE_REL};
use crate::advisory_fetch::PARALLEL_MAX;
use crate::advisory_live::AdvisoryLoadError;
use crate::locks::{BazelInput, BazelSource};
use crate::upstream_record::Record;
use crate::upstream_reference::{Reference, at_url, at_version};
use crate::vuln::{Advisory, AdvisoryKind, LockedPackage};

#[cfg(test)]
#[path = "upstream_tests.rs"]
mod tests;

pub const BAZEL_REGISTRY: &str = "https://bcr.bazel.build";

const API: &str = "https://api.osv.dev/v1";
const BATCH: usize = 1000;
const VERSION_PROBES: usize = 5;

pub type Ask<'ask> = dyn Fn(&str, Option<&[u8]>) -> Result<Vec<u8>, String> + Sync + 'ask;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Origin {
    Registry {
        registry: String,
        digest: String,
    },
    Archive {
        url: String,
        strip_prefix: Option<String>,
    },
    Commit {
        remote: String,
        commit: String,
    },
    Tag {
        remote: String,
        tag: String,
    },
    Local,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Candidate {
    pub(crate) location: Option<String>,
    pub(crate) name: String,
    pub(crate) origin: Origin,
    pub(crate) patched: bool,
    pub(crate) version: String,
}

impl Candidate {
    fn label(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}

#[must_use]
#[inline]
pub fn bazel_candidates(inputs: &[BazelInput]) -> Vec<Candidate> {
    inputs
        .iter()
        .map(|input| Candidate {
            location: Some(input.provenance()),
            name: input.name.clone(),
            origin: bazel_origin(input),
            patched: input.patched,
            version: input.version.clone(),
        })
        .collect()
}

fn bazel_origin(input: &BazelInput) -> Origin {
    let remote = input.origin.clone();
    let digest = input.digest.as_deref().unwrap_or_default();
    if input.source == BazelSource::LocalOverride {
        return Origin::Local;
    }
    if input.source == BazelSource::Registry {
        return Origin::Registry {
            registry: remote,
            digest: digest
                .strip_prefix("source.json sha256:")
                .unwrap_or_default()
                .to_owned(),
        };
    }
    if let Some(commit) = digest.strip_prefix("commit:") {
        return Origin::Commit {
            remote,
            commit: commit.to_owned(),
        };
    }
    if input.source == BazelSource::RepoRule && digest.is_empty() && input.version != "unpinned" {
        return Origin::Tag {
            remote,
            tag: input.version.clone(),
        };
    }
    Origin::Archive {
        url: remote,
        strip_prefix: input.strip_prefix.clone(),
    }
}

#[inline]
pub fn dx_lock_candidates(text: &str) -> Result<Vec<Candidate>, dx_lockfiles::Error> {
    Ok(dx_lockfiles::hub::packages(text)?
        .into_iter()
        .map(|package| {
            let url = package.urls.into_iter().next().unwrap_or_default();
            Candidate {
                location: Some(url.clone()),
                name: package.name,
                origin: Origin::Archive {
                    url,
                    strip_prefix: None,
                },
                patched: false,
                version: package.version,
            }
        })
        .collect())
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Unmatched {
    AdvisoryMirror,
    Local,
    NoAdvisories,
    NoRepository,
    NoVersion,
    NoVersionList,
    OtherRegistry,
    PartOfRepository,
}

impl fmt::Display for Unmatched {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match *self {
            Self::AdvisoryMirror => "a file:// advisory mirror cannot answer queries",
            Self::Local => "local sources",
            Self::NoAdvisories => "OSV has no advisories for the source repository",
            Self::NoRepository => "no known source repository",
            Self::NoVersion => "no version tag or commit",
            Self::NoVersionList => "the repository's advisories list no version tags",
            Self::OtherRegistry => "a registry other than the Bazel Central Registry",
            Self::PartOfRepository => "cut from a larger repository",
        })
    }
}

#[derive(Debug, Default)]
pub struct Upstream {
    pub advisories: Vec<Advisory>,
    pub packages: Vec<LockedPackage>,
    pub patched: Vec<String>,
    pub unmatched: BTreeMap<Unmatched, Vec<String>>,
}

impl Upstream {
    fn skip(&mut self, reason: Unmatched, candidate: &Candidate) {
        self.unmatched
            .entry(reason)
            .or_default()
            .push(candidate.label());
    }
}

pub struct Lookup<'lookup> {
    pub ask: &'lookup Ask<'lookup>,
    pub base: Option<&'lookup str>,
    pub is_mirror: &'lookup (dyn Fn(&str) -> bool + Sync),
    pub label: &'lookup str,
    pub offline: bool,
    pub set: &'lookup str,
    pub workspace: &'lookup std::path::Path,
}

type Hit = (String, String);

impl fmt::Debug for Lookup<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lookup")
            .field("base", &self.base)
            .field("label", &self.label)
            .field("offline", &self.offline)
            .field("set", &self.set)
            .field("workspace", &self.workspace)
            .finish_non_exhaustive()
    }
}

impl Lookup<'_> {
    #[inline]
    pub fn check(&self, candidates: &[Candidate]) -> Result<Upstream, AdvisoryLoadError> {
        let mut found = Upstream::default();
        if self.base.is_some_and(|base| base.starts_with("file://")) {
            for candidate in candidates {
                found.skip(Unmatched::AdvisoryMirror, candidate);
            }
            return Ok(found);
        }
        let references = parallel(candidates, &|candidate| self.reference(candidate))?;
        let mut located = Vec::new();
        for (candidate, reference) in candidates.iter().zip(references) {
            match reference {
                Ok(reference) => located.push((candidate, reference)),
                Err(reason) => found.skip(reason, candidate),
            }
        }
        let known = self.known_repositories(&located)?;
        let mut asked = Vec::new();
        for (candidate, reference) in located {
            match known.get(reference.repository()) {
                None => found.skip(Unmatched::NoAdvisories, candidate),
                Some(&lists_versions) => {
                    if !lists_versions && matches!(reference, Reference::Tag { .. }) {
                        found.skip(Unmatched::NoVersionList, candidate);
                    } else {
                        asked.push((candidate, reference));
                    }
                }
            }
        }
        let queries: Vec<Value> = asked
            .iter()
            .map(|(_, reference)| query(reference))
            .collect();
        let hits = self.query_all(&queries)?;
        let records = self.records(hits.iter().flatten())?;
        for ((candidate, _), matched) in asked.into_iter().zip(hits) {
            let advisories = self.advisories(candidate, &matched, &records);
            if !advisories.is_empty() && (candidate.patched || candidate.version.contains(".bcr."))
            {
                found.patched.push(candidate.label());
            }
            found.advisories.extend(advisories);
            let mut package = LockedPackage::new(self.set, &candidate.name, &candidate.version);
            package.location.clone_from(&candidate.location);
            found.packages.push(package);
        }
        Ok(found)
    }

    fn reference(
        &self,
        candidate: &Candidate,
    ) -> Result<Result<Reference, Unmatched>, AdvisoryLoadError> {
        Ok(match candidate.origin {
            Origin::Local => Err(Unmatched::Local),
            Origin::Commit {
                ref remote,
                ref commit,
            } => Reference::commit(remote, commit),
            Origin::Tag {
                ref remote,
                ref tag,
            } => Reference::tag(remote, tag),
            Origin::Archive {
                ref url,
                ref strip_prefix,
            } => at_url(url, strip_prefix.as_deref()),
            Origin::Registry {
                ref registry,
                ref digest,
            } => {
                if registry.trim_end_matches('/') != BAZEL_REGISTRY && !(self.is_mirror)(registry) {
                    return Ok(Err(Unmatched::OtherRegistry));
                }
                let source = self.source_json(candidate, registry, digest)?;
                registry_reference(&source, &candidate.version)
            }
        })
    }

    fn source_json(
        &self,
        candidate: &Candidate,
        registry: &str,
        digest: &str,
    ) -> Result<Value, AdvisoryLoadError> {
        let url = format!(
            "{}/modules/{}/{}/source.json",
            registry.trim_end_matches('/'),
            candidate.name,
            candidate.version
        );
        let name = format!("source-{digest}.json");
        let mismatch =
            || self.unreadable(format!("{url} does not match the digest in the lock file"));
        let bytes = self.cached(&name, &url, || {
            let bytes = (self.ask)(&advisory::source_url(&url, self.base), None)
                .map_err(|detail| self.failed(detail))?;
            if dx_digest::sha256_hex(&bytes) == digest {
                Ok(bytes)
            } else {
                Err(mismatch())
            }
        })?;
        if dx_digest::sha256_hex(&bytes) != digest {
            return Err(mismatch());
        }
        serde_json::from_slice(&bytes).map_err(|error| self.unreadable(format!("{url}: {error}")))
    }

    fn known_repositories(
        &self,
        located: &[(&Candidate, Reference)],
    ) -> Result<BTreeMap<String, bool>, AdvisoryLoadError> {
        let repositories: Vec<&str> = located
            .iter()
            .map(|(_, reference)| reference.repository())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let queries: Vec<Value> = repositories
            .iter()
            .map(|repository| json!({"package": {"ecosystem": "GIT", "name": repository}}))
            .collect();
        let hits = self.query_all(&queries)?;
        let mut known = BTreeMap::new();
        for (repository, matched) in repositories.into_iter().zip(hits) {
            if matched.is_empty() {
                continue;
            }
            let mut lists_versions = false;
            for hit in matched.iter().take(VERSION_PROBES) {
                if self.record(hit)?.lists_versions {
                    lists_versions = true;
                    break;
                }
            }
            let _previous = known.insert(repository.to_owned(), lists_versions);
        }
        Ok(known)
    }

    fn query_all(&self, queries: &[Value]) -> Result<Vec<BTreeSet<Hit>>, AdvisoryLoadError> {
        let mut hits = vec![BTreeSet::new(); queries.len()];
        let mut pending: Vec<(usize, Value)> = queries.iter().cloned().enumerate().collect();
        while !pending.is_empty() {
            let mut next = Vec::new();
            for chunk in pending.chunks(BATCH) {
                let asked: Vec<&Value> = chunk.iter().map(|(_, query)| query).collect();
                let results = self.batch(&json!({"queries": asked}).to_string())?;
                if results.len() != chunk.len() {
                    return Err(self.unreadable(format!(
                        "OSV answered {} of {} queries",
                        results.len(),
                        chunk.len()
                    )));
                }
                for ((index, query), result) in chunk.iter().zip(results) {
                    for vuln in result
                        .get("vulns")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let field = |key: &str| {
                            vuln.get(key)
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                                .ok_or_else(|| {
                                    self.unreadable(format!("an OSV result has no {key}"))
                                })
                        };
                        if let Some(found) = hits.get_mut(*index) {
                            let _new = found.insert((field("id")?, field("modified")?));
                        }
                    }
                    if let Some(token) = result.get("next_page_token").and_then(Value::as_str) {
                        let mut again = query.clone();
                        if let Some(fields) = again.as_object_mut() {
                            let _previous =
                                fields.insert("page_token".to_owned(), Value::from(token));
                        }
                        next.push((*index, again));
                    }
                }
            }
            pending = next;
        }
        Ok(hits)
    }

    fn batch(&self, body: &str) -> Result<Vec<Value>, AdvisoryLoadError> {
        let url = format!("{API}/querybatch");
        let name = format!("query-{}.json", dx_digest::sha256_hex(body.as_bytes()));
        let ask = || {
            (self.ask)(
                &advisory::source_url(&url, self.base),
                Some(body.as_bytes()),
            )
            .map_err(|detail| self.failed(detail))
        };
        let bytes = if self.offline {
            self.cached(&name, &url, ask)?
        } else {
            let bytes = ask()?;
            self.store(&name, &bytes)?;
            bytes
        };
        let mut reply: Value = serde_json::from_slice(&bytes)
            .map_err(|error| self.unreadable(format!("{url}: {error}")))?;
        match reply.get_mut("results").map(Value::take) {
            Some(Value::Array(results)) => Ok(results),
            _ => Err(self.unreadable(format!("{url} answered without results"))),
        }
    }

    fn record(&self, hit: &Hit) -> Result<Record, AdvisoryLoadError> {
        let (id, modified) = hit;
        let url = format!("{API}/vulns/{id}");
        let name = format!(
            "vuln-{}.json",
            dx_digest::sha256_hex(format!("{id}\n{modified}").as_bytes())
        );
        let bytes = self.cached(&name, &url, || {
            (self.ask)(&advisory::source_url(&url, self.base), None)
                .map_err(|detail| self.failed(detail))
        })?;
        Record::parse(&bytes).map_err(|detail| self.unreadable(format!("{url}: {detail}")))
    }

    fn records<'hit>(
        &self,
        hits: impl Iterator<Item = &'hit Hit>,
    ) -> Result<BTreeMap<Hit, Record>, AdvisoryLoadError> {
        let wanted: Vec<Hit> = hits.cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let records = parallel(&wanted, &|hit| self.record(hit))?;
        Ok(wanted.into_iter().zip(records).collect())
    }

    fn advisories(
        &self,
        candidate: &Candidate,
        matched: &BTreeSet<Hit>,
        records: &BTreeMap<Hit, Record>,
    ) -> Vec<Advisory> {
        let mut merged: BTreeMap<&str, (String, Vec<String>)> = BTreeMap::new();
        for record in matched.iter().filter_map(|hit| records.get(hit)) {
            if record.withdrawn {
                continue;
            }
            let (severity, fixed) = merged.entry(&record.id).or_default();
            if severity.is_empty() {
                severity.clone_from(&record.severity);
            }
            for version in &record.fixed {
                if !fixed.contains(version) {
                    fixed.push(version.clone());
                }
            }
        }
        merged
            .into_iter()
            .map(|(id, (severity, fixed))| Advisory {
                aliases: Vec::new(),
                fixed,
                id: id.to_owned(),
                kind: AdvisoryKind::Vulnerability,
                package: candidate.name.clone(),
                set: self.set.to_owned(),
                severity,
                versions: candidate.version.clone(),
            })
            .collect()
    }

    fn cached(
        &self,
        name: &str,
        what: &str,
        ask: impl FnOnce() -> Result<Vec<u8>, AdvisoryLoadError>,
    ) -> Result<Vec<u8>, AdvisoryLoadError> {
        let path = self.path(name);
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if self.offline {
                    return Err(AdvisoryLoadError::OfflineRequired {
                        set: self.label.to_owned(),
                        detail: format!("no cached {what} under {CACHE_REL}"),
                    });
                }
                let bytes = ask()?;
                self.store(name, &bytes)?;
                Ok(bytes)
            }
            Err(error) => Err(AdvisoryLoadError::Read {
                rel: path.display().to_string(),
                error: Arc::new(error),
            }),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        advisory::cache_path(self.workspace, "osv").join(name)
    }

    fn store(&self, name: &str, bytes: &[u8]) -> Result<(), AdvisoryLoadError> {
        let path = self.path(name);
        let folder = advisory::cache_path(self.workspace, "osv");
        fs::create_dir_all(&folder)
            .and_then(|()| dx_atomic_fs::write_dx_file(&path, bytes).map_err(std::io::Error::other))
            .map_err(|error| AdvisoryLoadError::Read {
                rel: path.display().to_string(),
                error: Arc::new(error),
            })
    }

    fn failed(&self, detail: String) -> AdvisoryLoadError {
        AdvisoryLoadError::Fetch {
            set: self.label.to_owned(),
            family: "upstream".to_owned(),
            detail,
        }
    }

    fn unreadable(&self, detail: String) -> AdvisoryLoadError {
        AdvisoryLoadError::Parse {
            set: self.label.to_owned(),
            detail,
        }
    }
}

fn registry_reference(source: &Value, version: &str) -> Result<Reference, Unmatched> {
    let field = |key: &str| source.get(key).and_then(Value::as_str);
    match field("type") {
        Some("local_path") => Err(Unmatched::Local),
        Some("git_repository") => {
            let remote = field("remote").ok_or(Unmatched::NoRepository)?;
            match (field("commit"), field("tag")) {
                (Some(commit), _) => Reference::commit(remote, commit),
                (None, Some(tag)) => Reference::tag(remote, tag),
                (None, None) => Err(Unmatched::NoVersion),
            }
        }
        _ => {
            let url = field("url").ok_or(Unmatched::NoRepository)?;
            at_version(url, field("strip_prefix"), version)
        }
    }
}

fn query(reference: &Reference) -> Value {
    match *reference {
        Reference::Tag {
            ref repository,
            ref tag,
        } => json!({"package": {"ecosystem": "GIT", "name": repository}, "version": tag}),
        Reference::Commit { ref commit, .. } => json!({"commit": commit}),
    }
}

fn parallel<T: Sync, R: Send>(
    items: &[T],
    run: &(dyn Fn(&T) -> Result<R, AdvisoryLoadError> + Sync),
) -> Result<Vec<R>, AdvisoryLoadError> {
    let limit = usize::try_from(PARALLEL_MAX).unwrap_or(1);
    let mut out = Vec::with_capacity(items.len());
    for chunk in items.chunks(limit) {
        let results: Vec<_> = thread::scope(|scope| {
            let workers: Vec<_> = chunk
                .iter()
                .map(|item| scope.spawn(move || run(item)))
                .collect();
            workers
                .into_iter()
                .map(|worker| {
                    worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        for result in results {
            out.push(result?);
        }
    }
    Ok(out)
}
