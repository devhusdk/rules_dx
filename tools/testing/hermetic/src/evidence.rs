use crate::constants::{DX_PROBES, NATIVE_LANGUAGES, REQUIRED_PROBES, SCHEMA};
use crate::manifest::{Manifest, Net, at, failure_probe_name};
use crate::probes::{probe_expectation, unique_machines};
use dx_path::host::Os;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveredSource {
    pub lines_found: u64,
    pub lines_hit: u64,
    pub path: String,
}

#[must_use]
#[inline]
pub fn owned_prefixes(coverage: &[String]) -> Vec<String> {
    coverage
        .iter()
        .map(|pattern| {
            let body = pattern.trim_start_matches("//");
            let package = match body.strip_suffix("...") {
                Some(rest) => rest.trim_end_matches('/'),
                None => body.split(':').next().unwrap_or_default(),
            };
            if package.is_empty() {
                String::new()
            } else {
                format!("{package}/")
            }
        })
        .collect()
}

#[inline]
pub fn coverage_sources(report: &str) -> Result<Vec<CoveredSource>, String> {
    let files = dx_lcov::parse_lcov(report).map_err(|err| format!("coverage report: {err}"))?;
    Ok(files
        .into_iter()
        .map(|(path, hits)| CoveredSource {
            lines_found: hits.lines.len() as u64,
            lines_hit: hits.lines.values().filter(|count| **count > 0).count() as u64,
            path,
        })
        .collect())
}

#[inline]
pub fn sources_from_json(value: &Value) -> Result<Vec<CoveredSource>, String> {
    value
        .as_array()
        .ok_or_else(|| "evidence records no coverage sources".to_owned())?
        .iter()
        .map(|source| {
            Ok(CoveredSource {
                lines_found: at(source, "/lines_found")
                    .as_u64()
                    .ok_or_else(|| "coverage source has no lines_found".to_owned())?,
                lines_hit: at(source, "/lines_hit")
                    .as_u64()
                    .ok_or_else(|| "coverage source has no lines_hit".to_owned())?,
                path: at(source, "/path")
                    .as_str()
                    .ok_or_else(|| "coverage source has no path".to_owned())?
                    .to_owned(),
            })
        })
        .collect()
}

fn source_package_path(path: &str) -> &str {
    let parts: Vec<&str> = path.splitn(4, '/').collect();
    match parts.as_slice() {
        ["bazel-out", _, "bin", rest] => rest,
        _ => path,
    }
}

#[inline]
pub fn check_coverage(sources: &[CoveredSource], manifest: &Manifest) -> Result<(), String> {
    if sources.is_empty() {
        return Err("coverage report has no source files".to_owned());
    }
    let prefixes = owned_prefixes(&manifest.coverage);
    for source in sources {
        let path = source.path.as_str();
        if path.starts_with('/')
            || Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            || Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("class"))
            || path.split('/').any(|part| part == "external")
        {
            return Err(format!("coverage report names a non-source file {path}"));
        }
        let owned = source_package_path(path);
        if !prefixes
            .iter()
            .any(|prefix| owned.starts_with(prefix.as_str()))
        {
            return Err(format!(
                "coverage report names {path} outside the coverage patterns"
            ));
        }
    }
    for path in &manifest.covered {
        let Some(source) = sources.iter().find(|source| source.path == *path) else {
            return Err(format!("coverage report misses {path}"));
        };
        if source.lines_hit == 0 {
            return Err(format!("coverage report shows no hit lines in {path}"));
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn lint_counts(stdout: &str) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for event in stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        if at(&event, "/event") != "diagnostic" {
            continue;
        }
        if let (Some(tool), Some(rule)) =
            (at(&event, "/tool").as_str(), at(&event, "/rule").as_str())
        {
            *counts.entry(format!("{tool}:{rule}")).or_insert(0) += 1;
        }
    }
    counts
}

fn check_lint(recorded: &Value, want: &[(String, u64)]) -> Result<(), String> {
    let mut got: Vec<(String, u64)> = recorded
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, count)| (key.clone(), count.as_u64().unwrap_or(u64::MAX)))
                .collect()
        })
        .unwrap_or_default();
    got.sort();
    if got != want {
        return Err(format!("lint findings {got:?} disagree with {want:?}"));
    }
    Ok(())
}

pub(crate) fn required_probes(manifest: &Manifest, os: Os) -> Vec<(String, &str, &str, Net)> {
    let mut required: Vec<(String, &str, &str, Net)> = Vec::new();
    if manifest.fetch_fails {
        for entry in &manifest.failures {
            let (label, marker) = (&entry.0, &entry.1);
            required.push((failure_probe_name(label), "fail", marker, Net::Denied));
        }
        return required;
    }
    if manifest.generate {
        required.push(("dx_generate".to_owned(), "pass", "", Net::Allowed));
    }
    required.extend(REQUIRED_PROBES.iter().map(|name| {
        let (expect, marker) = probe_expectation(name, os);
        let net = if *name == "fetch" {
            Net::Allowed
        } else {
            Net::Denied
        };
        ((*name).to_owned(), expect, marker, net)
    }));
    if !manifest.coverage.is_empty() {
        required.push(("fetch_coverage".to_owned(), "pass", "", Net::Allowed));
        required.push(("coverage".to_owned(), "pass", "", Net::Denied));
        for name in DX_PROBES {
            required.push(((*name).to_owned(), "pass", "", Net::Denied));
        }
    }
    if !manifest.lint_findings.is_empty() {
        required.push(("dx_lint".to_owned(), "pass", "", Net::Denied));
    }
    for entry in &manifest.failures {
        let (label, marker) = (&entry.0, &entry.1);
        required.push((failure_probe_name(label), "fail", marker, Net::Denied));
    }
    required
}

#[inline]
pub fn verify_evidence(evidence: &Value, commit: &str, manifest: &Manifest) -> Result<(), String> {
    verify_evidence_header(evidence, commit, manifest)?;
    verify_probes(evidence, manifest)?;
    if !manifest.coverage.is_empty() {
        check_coverage(
            &sources_from_json(at(evidence, "/coverage/sources"))?,
            manifest,
        )?;
    }
    if !manifest.lint_findings.is_empty() {
        check_lint(at(evidence, "/lint"), &manifest.lint_findings)?;
    }
    if manifest.fetch_fails {
        if *at(evidence, "/downloads") != json!([]) {
            return Err(format!(
                "a consumer that fails at fetch downloaded {}",
                at(evidence, "/downloads")
            ));
        }
        return Ok(());
    }
    let artifacts = at(evidence, "/artifacts")
        .as_array()
        .cloned()
        .unwrap_or_default();
    if artifacts.is_empty() {
        return Err("evidence names no built artifacts".to_owned());
    }
    for artifact in &artifacts {
        let digest = at(artifact, "/sha256").as_str().unwrap_or_default();
        if digest.len() != 64 || !digest.bytes().all(|item| item.is_ascii_hexdigit()) {
            return Err(format!("artifact {} has no sha256", at(artifact, "/path")));
        }
    }
    if *at(evidence, "/target/machines") != json!(unique_machines(&artifacts)) {
        return Err("evidence target machines disagree with its artifacts".to_owned());
    }
    if let Some((name, producer)) = manifest.compiler.as_ref() {
        check_compiler(name, producer, &artifacts)?;
    }
    let native = manifest
        .languages
        .iter()
        .any(|language| NATIVE_LANGUAGES.contains(&language.as_str()));
    if native && unique_machines(&artifacts).is_empty() {
        return Err("evidence names no native artifact machine".to_owned());
    }
    Ok(())
}

fn verify_evidence_header(
    evidence: &Value,
    commit: &str,
    manifest: &Manifest,
) -> Result<(), String> {
    let label = manifest.label.as_str();
    let languages = manifest.languages.as_slice();
    if at(evidence, "/schema") != SCHEMA {
        return Err(format!("evidence schema must be {SCHEMA}"));
    }
    if at(evidence, "/qualification") != label {
        return Err(format!(
            "evidence describes {}, want {}",
            at(evidence, "/qualification"),
            json!(label)
        ));
    }
    if at(evidence, "/rules_dx/commit") != commit {
        return Err(format!(
            "evidence is stale: it records commit {}, want {}",
            at(evidence, "/rules_dx/commit"),
            json!(commit)
        ));
    }
    if *at(evidence, "/rules_dx/dirty") != false {
        return Err(format!(
            "evidence came from a tree with uncommitted changes: {}",
            at(evidence, "/rules_dx/changes")
        ));
    }
    let recorded: Vec<&str> = at(evidence, "/languages")
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if languages.is_empty() || recorded != languages {
        return Err(format!(
            "evidence languages {} disagree with the required {}",
            at(evidence, "/languages"),
            json!(languages)
        ));
    }
    if at(evidence, "/result") != "qualified" {
        return Err(format!("evidence result is {}", at(evidence, "/result")));
    }
    for key in ["os", "arch", "kernel"] {
        if at(evidence, &format!("/host/{key}"))
            .as_str()
            .unwrap_or_default()
            .is_empty()
        {
            return Err(format!("evidence names no host {key}"));
        }
    }
    Ok(())
}

fn verify_probes(evidence: &Value, manifest: &Manifest) -> Result<(), String> {
    let probes = at(evidence, "/probes")
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (name, expect, marker, net) in required_probes(
        manifest,
        at(evidence, "/exec/os")
            .as_str()
            .and_then(Os::parse)
            .unwrap_or(Os::Linux),
    ) {
        let Some(probe) = probes
            .iter()
            .find(|probe| at(probe, "/name") == name.as_str())
        else {
            return Err(format!("evidence is missing required probe {name}"));
        };
        if at(probe, "/verdict") != "ok" {
            return Err(format!("required probe {name} did not hold"));
        }
        if at(probe, "/expect") != expect || at(probe, "/marker") != marker {
            return Err(format!(
                "required probe {name} recorded expect {} marker {}, want expect {} marker {}",
                at(probe, "/expect"),
                at(probe, "/marker"),
                json!(expect),
                json!(marker)
            ));
        }
        if net == Net::Denied && at(probe, "/network") != "denied" {
            return Err(format!("required probe {name} ran with network"));
        }
    }
    for entry in &manifest.failures {
        let label = &entry.0;
        let name = failure_probe_name(label);
        let built = probes
            .iter()
            .filter(|probe| at(probe, "/name") == name.as_str())
            .all(|probe| {
                at(probe, "/argv")
                    .as_array()
                    .is_some_and(|argv| argv.iter().any(|arg| arg == label.as_str()))
            });
        if !built {
            return Err(format!("probe {name} did not build {label}"));
        }
    }
    Ok(())
}

fn check_compiler(name: &str, producer: &str, artifacts: &[Value]) -> Result<(), String> {
    let mut signed = 0usize;
    for artifact in artifacts {
        let found: Vec<&str> = at(artifact, "/producers")
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if found.is_empty() {
            continue;
        }
        signed += 1;
        if !found.contains(&producer) {
            return Err(format!(
                "artifact {} was not built by {name} ({}); its producers are {}",
                at(artifact, "/path"),
                json!(producer),
                json!(found)
            ));
        }
    }
    if signed == 0 {
        return Err(format!(
            "no artifact names its producer, so {name} ({}) is unproven",
            json!(producer)
        ));
    }
    Ok(())
}
