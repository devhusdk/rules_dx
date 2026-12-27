use alloc::collections::{BTreeMap, BTreeSet};

use crate::locks::{sort_unique, strip_bom};
use crate::registry::{all_sources, registry_source};
use crate::vuln::LockedPackage;
use dx_error::DxError;
use serde_json::Value;

const MAVEN_PUBLIC: [&str; 6] = [
    "https://dl.google.com/dl/android/maven2",
    "https://maven-central.storage-download.googleapis.com/maven2",
    "https://maven.google.com",
    "https://plugins.gradle.org/m2",
    "https://repo.maven.apache.org/maven2",
    "https://repo1.maven.org/maven2",
];

#[inline]
pub fn parse_maven_install(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = strip_bom(input);
    let lock: Value = serde_json::from_str(text)
        .map_err(|error| DxError::failure(format!("invalid lock: {error}")))?;
    let artifacts = lock
        .get("artifacts")
        .and_then(Value::as_object)
        .ok_or_else(|| DxError::failure("invalid lock: missing artifacts"))?;
    let repositories = repositories(&lock)?;
    let mut out = Vec::new();
    for (key, detail) in artifacts {
        let version = detail
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if key.trim().is_empty() || version.is_empty() {
            return Err(DxError::failure(format!(
                "invalid lock: artifact {key:?} without a version"
            )));
        }
        let urls = repositories.get(key.as_str()).into_iter().flatten();
        let name = key
            .match_indices(':')
            .nth(1)
            .and_then(|(end, _)| key.get(..end))
            .unwrap_or(key);
        for source in all_sources(urls.map(|url| registry_source(url, &MAVEN_PUBLIC))) {
            out.push(LockedPackage {
                source,
                ..LockedPackage::new("maven", name, version)
            });
        }
    }
    sort_unique(&mut out);
    Ok(out)
}

fn repositories(lock: &Value) -> Result<BTreeMap<&str, BTreeSet<&str>>, DxError> {
    let mut found: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let Some(listed) = lock.get("repositories") else {
        return Ok(found);
    };
    let unreadable =
        || DxError::failure("invalid lock: repositories does not list the artifacts of each URL");
    for (url, artifacts) in listed.as_object().ok_or_else(unreadable)? {
        for artifact in artifacts.as_array().ok_or_else(unreadable)? {
            let file = artifact.as_str().ok_or_else(unreadable)?;
            let ends = file.match_indices(':').map(|(end, _)| end);
            for key in ends.chain([file.len()]).filter_map(|end| file.get(..end)) {
                let _is_new = found.entry(key).or_default().insert(url.as_str());
            }
        }
    }
    Ok(found)
}
