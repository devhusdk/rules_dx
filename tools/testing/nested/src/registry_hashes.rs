use crate::shared;
use alloc::collections::BTreeMap;
use dx_digest::is_sha256_hex;
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;

pub(crate) const STORE: &str = "registry-hashes.json";
const LOCK: &str = "MODULE.bazel.lock";
const HASHES: &str = "registryFileHashes";
const NOT_FOUND: &str = "not found";
const REGISTRY: &str = "https://bcr.bazel.build/";

pub(crate) type Hashes = BTreeMap<String, String>;

pub(crate) fn learn(root: Option<&Path>, workspace: &Path) {
    if let Some(shared_root) = root {
        warn_on_error(try_learn(shared_root, workspace));
    }
}

pub(crate) fn add(root: Option<&Path>, workspace: &Path) {
    if let Some(shared_root) = root {
        warn_on_error(try_add(shared_root, workspace));
    }
}

fn warn_on_error(done: Result<(), String>) {
    if let Err(error) = done {
        shared::warn(&format!("nested bazel: {error}"));
    }
}

pub(crate) fn try_learn(root: &Path, workspace: &Path) -> Result<(), String> {
    let path = workspace.join(LOCK);
    let Some(lock) = read_lock(&path)? else {
        return Ok(());
    };
    let hashes = lock
        .get(HASHES)
        .and_then(Value::as_object)
        .ok_or_else(|| not_an_object(&path))?;
    let known = stored(root)?;
    let mut merged = known.clone();
    for (url, hash) in hashes {
        if !url.starts_with(REGISTRY) || hash == NOT_FOUND {
            continue;
        }
        let checksum = hash
            .as_str()
            .filter(|text| is_sha256_hex(text))
            .ok_or_else(|| {
                format!(
                    "{}: {HASHES} has the malformed hash {hash} for {url}",
                    path.display()
                )
            })?;
        merged.extend([(url.clone(), checksum.to_owned())]);
    }
    if merged == known {
        return Ok(());
    }
    write(
        &root.join(STORE),
        &merged
            .into_iter()
            .map(|(url, hash)| (url, Value::String(hash)))
            .collect(),
    )
}

fn try_add(root: &Path, workspace: &Path) -> Result<(), String> {
    let known = stored(root)?;
    let path = workspace.join(LOCK);
    let Some(mut lock) = read_lock(&path)?.filter(|_| !known.is_empty()) else {
        return Ok(());
    };
    let hashes = lock
        .entry(HASHES)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| not_an_object(&path))?;
    for (url, hash) in known {
        let _hash = hashes.entry(url).or_insert(Value::String(hash));
    }
    write(&path, &Value::Object(lock))
}

fn not_an_object(path: &Path) -> String {
    format!("{}: {HASHES} is not an object", path.display())
}

fn read_lock(path: &Path) -> Result<Option<Map<String, Value>>, String> {
    shared::found(path, fs::read_to_string(path))?
        .map(|text| {
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()
}

pub(crate) fn stored(root: &Path) -> Result<Hashes, String> {
    let path = root.join(STORE);
    let Some(bytes) = shared::found(&path, fs::read(&path))? else {
        return Ok(Hashes::new());
    };
    let hashes: Hashes = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{}: {error}; delete this file", path.display()))?;
    Ok(hashes
        .into_iter()
        .filter(|(_, hash)| is_sha256_hex(hash))
        .collect())
}

fn write(path: &Path, value: &Value) -> Result<(), String> {
    dx_atomic_fs::write_scratch(path, format!("{value:#}\n").as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}
