//! Re-records the cache sets and locks of nested tests: `bazel run //tools/testing:nested_cache_update -- <test label>...`.
//! `-- --from <dir>...` merges the records of several hosts instead; their locks may differ only by
//! the module extensions one host evaluated and another did not.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DIR: &str = "tools/testing/nested_cache";

/// Splits `//pkg:name` into its package and name.
fn split_label(label: &str) -> Option<(&str, &str)> {
    let rest = label.strip_prefix("//")?;
    let (package, name) = rest.split_once(':')?;
    (!name.is_empty() && !name.contains('/')).then_some((package, name))
}

/// Unions `<url> <digest>` lists keyed by URL with lowercase digests, dropping `file://` entries and
/// `id-` entries whose digest is left without an https URL; one URL with two digests is an error.
fn union_lists(lists: &[(String, String)]) -> Result<String, String> {
    let mut merged: BTreeMap<&str, String> = BTreeMap::new();
    for (origin, text) in lists {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (url, sha) = line
                .split_once(' ')
                .ok_or_else(|| format!("{origin}: malformed line `{line}`"))?;
            let (url, sha) = (url.trim(), sha.trim().to_ascii_lowercase());
            if url.starts_with("file://") {
                continue;
            }
            if let Some(previous) = merged.insert(url, sha.clone())
                && previous != sha
            {
                return Err(format!("{origin}: {url} has digest {sha} and {previous}"));
            }
        }
    }
    let fetchable: std::collections::BTreeSet<String> = merged
        .iter()
        .filter(|(url, _)| url.starts_with("https://"))
        .map(|(_, sha)| sha.clone())
        .collect();
    merged.retain(|url, sha| !url.starts_with("id-") || fetchable.contains(sha));
    let mut text = String::new();
    for (url, sha) in &merged {
        text.push_str(url);
        text.push(' ');
        text.push_str(sha);
        text.push('\n');
    }
    Ok(text)
}

type Json = serde_json::Map<String, serde_json::Value>;

/// Rewrites raw and JSON-escaped CRLF line endings to LF.
fn lf(text: &str) -> String {
    // Windows locks carry CRLF inside generated file contents, both raw and as `\r\n` escapes.
    text.replace("\r\n", "\n").replace("\\r\\n", "\\n")
}

fn parse_lock(origin: &str, text: &str) -> Result<Json, String> {
    match serde_json::from_str(text) {
        Ok(serde_json::Value::Object(lock)) => Ok(lock),
        Ok(_) => Err(format!("{origin} is not a JSON object")),
        Err(error) => Err(format!("{origin}: {error}")),
    }
}

/// Names the first path where `ours` and `theirs` differ, or `None` when they are equal.
fn first_difference(ours: &Json, theirs: &Json) -> Option<String> {
    let key = ours
        .keys()
        .chain(theirs.keys())
        .find(|key| ours.get(*key) != theirs.get(*key))?;
    Some(match (ours.get(key), theirs.get(key)) {
        (Some(serde_json::Value::Object(ours)), Some(serde_json::Value::Object(theirs))) => {
            first_difference(ours, theirs)
                .map_or_else(|| key.clone(), |inner| format!("{key} {inner}"))
        }
        _ => key.clone(),
    })
}

/// The lock sections keyed by module extension; a host records only the extensions its run evaluated.
const PER_EXTENSION: [&str; 3] = ["moduleExtensions", "facts", "factsVersions"];

type Raw = Box<serde_json::value::RawValue>;

/// The top-level entries of a lock in file order, each with its text as Bazel wrote it.
struct Entries(Vec<(String, Raw)>);

impl<'de> serde::Deserialize<'de> for Entries {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Entries;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Entries, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

fn parse_raw<T: serde::de::DeserializeOwned>(origin: &str, text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| format!("{origin}: {error}"))
}

fn quoted(key: &str) -> String {
    serde_json::Value::String(key.to_owned()).to_string()
}

/// Renders a per-extension section the way Bazel writes it: sorted keys at the second indent.
fn render_section(section: &BTreeMap<String, Raw>) -> String {
    if section.is_empty() {
        return "{}".to_owned();
    }
    let entries: Vec<String> = section
        .iter()
        .map(|(key, value)| format!("    {}: {}", quoted(key), value.get()))
        .collect();
    format!("{{\n{}\n  }}", entries.join(",\n"))
}

/// Returns the lock of every host's lock, with LF line endings.
///
/// A module extension is evaluated only by the runs that need it, like `msvc_runtime` on Windows
/// or every extension a run reached before it failed, so the per-extension sections are the union
/// of the hosts'. An extension two hosts recorded, and every other section, must be equal.
fn merge_locks(locks: &[(String, String)]) -> Result<String, String> {
    let locks: Vec<(String, String)> = locks
        .iter()
        .map(|(origin, text)| (origin.clone(), lf(text)))
        .collect();
    let (first_origin, _) = locks.first().ok_or("no lock to merge")?;
    let mut order: Vec<String> = Vec::new();
    let mut shared: BTreeMap<String, (String, Raw)> = BTreeMap::new();
    let mut sections: BTreeMap<String, BTreeMap<String, (String, Raw)>> = BTreeMap::new();
    let mut first_keys: Option<std::collections::BTreeSet<String>> = None;
    for (origin, text) in &locks {
        let keys = parse_lock(origin, text)?
            .keys()
            .filter(|key| !PER_EXTENSION.contains(&key.as_str()))
            .cloned()
            .collect();
        match &first_keys {
            Some(first) if *first != keys => {
                let key = first
                    .symmetric_difference(&keys)
                    .next()
                    .cloned()
                    .unwrap_or_default();
                return Err(format!("{origin} differs from {first_origin} at {key}"));
            }
            Some(_) => {}
            None => first_keys = Some(keys),
        }
        let Entries(entries) = parse_raw(origin, text)?;
        for (key, value) in entries {
            if !order.contains(&key) {
                order.push(key.clone());
            }
            if !PER_EXTENSION.contains(&key.as_str()) {
                if let Some((seen, previous)) = shared.get(&key) {
                    check_equal(&key, (seen, previous), (origin, &value))?;
                } else {
                    shared.insert(key, (origin.clone(), value));
                }
                continue;
            }
            let section = sections.entry(key.clone()).or_default();
            let extensions: BTreeMap<String, Raw> = parse_raw(origin, value.get())?;
            for (extension, entry) in extensions {
                if let Some((seen, previous)) = section.get(&extension) {
                    check_equal(
                        &format!("{key} {extension}"),
                        (seen, previous),
                        (origin, &entry),
                    )?;
                } else {
                    section.insert(extension, (origin.clone(), entry));
                }
            }
        }
    }
    let rendered: Vec<String> = order
        .iter()
        .map(|key| {
            let text = match sections.get(key) {
                Some(section) => render_section(
                    &section
                        .iter()
                        .map(|(extension, (_, entry))| (extension.clone(), entry.clone()))
                        .collect(),
                ),
                None => shared
                    .get(key)
                    .map_or_else(String::new, |(_, value)| value.get().to_owned()),
            };
            format!("  {}: {text}", quoted(key))
        })
        .collect();
    Ok(format!("{{\n{}\n}}\n", rendered.join(",\n")))
}

/// Fails naming the first difference when two hosts recorded `path` differently.
fn check_equal(
    path: &str,
    (seen, ours): (&str, &Raw),
    (origin, theirs): (&str, &Raw),
) -> Result<(), String> {
    let wrap = |origin: &str, raw: &Raw| -> Result<Json, String> {
        let value: serde_json::Value = parse_raw(origin, raw.get())?;
        Ok(Json::from_iter([(path.to_owned(), value)]))
    };
    let (ours, theirs) = (wrap(seen, ours)?, wrap(origin, theirs)?);
    match first_difference(&ours, &theirs) {
        None => Ok(()),
        Some(at) => Err(format!(
            "{origin} differs from {seen} at {at}; hosts that record the same module extension must record it alike"
        )),
    }
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn merge(workspace: &Path, dirs: &[PathBuf]) -> Result<(), String> {
    let mut sets: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut locks: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for dir in dirs {
        let entries = std::fs::read_dir(dir)
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(set) = name.strip_suffix(".txt") {
                sets.entry(set.to_string()).or_default().push(dir.clone());
            } else if let Some(stem) = name.strip_suffix(".MODULE.bazel.lock") {
                let path = entry.path();
                let text = read(&path)?;
                locks
                    .entry(stem.to_string())
                    .or_default()
                    .push((path.display().to_string(), text));
            }
        }
    }
    if sets.is_empty() {
        return Err("no <set>.txt in the given directories".to_owned());
    }
    let target = workspace.join(DIR);
    let write = |name: String, text: String| -> Result<(), String> {
        let dst = target.join(&name);
        std::fs::write(&dst, text)
            .map_err(|error| format!("cannot write {}: {error}", dst.display()))?;
        println!("wrote {DIR}/{name}");
        Ok(())
    };
    for (set, set_dirs) in sets {
        let lists = set_dirs
            .iter()
            .map(|dir| {
                let path = dir.join(format!("{set}.txt"));
                Ok((path.display().to_string(), read(&path)?))
            })
            .collect::<Result<Vec<(String, String)>, String>>()?;
        write(format!("{set}.txt"), union_lists(&lists)?)?;
    }
    for (stem, texts) in locks {
        let lock = merge_locks(&texts).map_err(|error| format!("{stem} lock: {error}"))?;
        write(format!("{stem}.MODULE.bazel.lock"), lock)?;
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("run with `bazel run //tools/testing:nested_cache_update -- <test label>...`")?;
    let labels: Vec<String> = std::env::args().skip(1).collect();
    if let Some((first, rest)) = labels.split_first()
        && first == "--from"
    {
        let dirs: Vec<PathBuf> = rest.iter().map(PathBuf::from).collect();
        if dirs.is_empty() {
            return Err("pass the directories after --from".to_owned());
        }
        return merge(&workspace, &dirs);
    }
    if labels.is_empty() {
        return Err("pass the labels of the nested tests to record".to_owned());
    }
    let parts = labels
        .iter()
        .map(|label| {
            split_label(label).ok_or_else(|| format!("{label} is not a //package:name label"))
        })
        .collect::<Result<Vec<(&str, &str)>, String>>()?;
    let test_command = format!(
        "bazel test {} --config=nested_record --nocache_test_results --nozip_undeclared_test_outputs --test_tag_filters= --build_tag_filters=",
        labels.join(" ")
    );
    let mut dirs = Vec::new();
    for (package, name) in parts {
        let testlogs = workspace.join("bazel-testlogs").join(package).join(name);
        let recorded = recorded_dirs(&testlogs);
        if recorded.is_empty() {
            return Err(format!(
                "{} recorded nothing; run `{test_command}` first",
                testlogs.display()
            ));
        }
        dirs.extend(recorded);
    }
    merge(&workspace, &dirs)
}

fn recorded_dirs(testlogs: &Path) -> Vec<PathBuf> {
    let record = |dir: &Path| dir.join("test.outputs").join("nested_cache");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(testlogs)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("shard_"))
        .map(|entry| record(&entry.path()))
        .filter(|dir| dir.is_dir())
        .collect();
    dirs.sort();
    if dirs.is_empty() && record(testlogs).is_dir() {
        dirs.push(record(testlogs));
    }
    dirs
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("nested_cache_update: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> (String, String) {
        ("host".to_string(), text.to_string())
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::var_os("TEST_TMPDIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(name)
    }

    #[test]
    fn recorded_dirs_finds_each_shard() {
        let root = scratch("sharded");
        for dir in [
            "shard_2_of_2",
            "shard_1_of_2",
            "shard_3_of_3/empty",
            "test.outputs/nested_cache",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for shard in ["shard_1_of_2", "shard_2_of_2"] {
            std::fs::create_dir_all(root.join(shard).join("test.outputs/nested_cache")).unwrap();
        }
        let dirs = recorded_dirs(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            dirs,
            [
                root.join("shard_1_of_2/test.outputs/nested_cache"),
                root.join("shard_2_of_2/test.outputs/nested_cache"),
            ]
        );
    }

    #[test]
    fn recorded_dirs_finds_an_unsharded_record() {
        let root = scratch("unsharded");
        std::fs::create_dir_all(root.join("test.outputs/nested_cache")).unwrap();
        let dirs = recorded_dirs(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(dirs, [root.join("test.outputs/nested_cache")]);
    }

    #[test]
    fn union_keys_by_url_and_sorts() {
        let merged = union_lists(&[
            list("https://b x\nhttps://a y\n"),
            list("https://c z\nhttps://a y\n"),
        ])
        .unwrap();
        assert_eq!(merged, "https://a y\nhttps://b x\nhttps://c z\n");
    }

    #[test]
    fn union_drops_file_urls() {
        let merged = union_lists(&[list("file:///tmp/x/tool a\nhttps://a y\n")]).unwrap();
        assert_eq!(merged, "https://a y\n");
    }

    #[test]
    fn union_drops_ids_of_file_only_digests() {
        let merged = union_lists(&[
            list("file:///tmp/x/tool a\nid-1 a\n"),
            list("https://b y\nid-2 Y\n"),
        ])
        .unwrap();
        assert_eq!(merged, "https://b y\nid-2 y\n");
    }

    #[test]
    fn union_lowercases_sha256() {
        let merged = union_lists(&[list("https://a 0F0B\n")]).unwrap();
        assert_eq!(merged, "https://a 0f0b\n");
    }

    #[test]
    fn union_fails_on_sha256_conflict() {
        let error = union_lists(&[list("https://a one\n"), list("https://a two\n")]).unwrap_err();
        assert!(error.contains("https://a"), "{error}");
    }

    /// A lock as Bazel writes it, with the extension `@@py//:x.bzl%python` keyed by `factors`.
    fn lock(factors: &str, digest: &str) -> String {
        format!(
            "{{\n  \"lockFileVersion\": 26,\n  \"moduleExtensions\": {{\n    \"@@py//:x.bzl%python\": {{\n      \"{factors}\": {{\n        \"d\": \"{digest}\"\n      }}\n    }}\n  }}\n}}\n"
        )
    }

    #[test]
    fn lock_merge_keeps_identical_locks() {
        let lock = lock("general", "d");
        assert_eq!(merge_locks(&[list(&lock), list(&lock)]).unwrap(), lock);
    }

    #[test]
    fn lock_merge_fails_when_locks_differ() {
        assert!(merge_locks(&[list("{}"), list("{\"a\":1}")]).is_err());
        let error =
            merge_locks(&[list(&lock("general", "a")), list(&lock("general", "b"))]).unwrap_err();
        assert!(
            error.contains("moduleExtensions @@py//:x.bzl%python general d"),
            "{error}"
        );
    }

    #[test]
    fn lock_merge_fails_on_per_host_entries() {
        let error = merge_locks(&[
            list(&lock("os:linux,arch:amd64", "d")),
            list(&lock("os:osx,arch:aarch64", "d")),
        ])
        .unwrap_err();
        assert!(error.contains("os:linux,arch:amd64"), "{error}");
    }

    #[test]
    fn lock_merge_unions_extensions_of_different_hosts() {
        let windows = "{\n  \"lockFileVersion\": 26,\n  \"moduleExtensions\": {\n    \"@@a//:x.bzl%a\": {\n      \"general\": 1\n    },\n    \"@@w//:x.bzl%msvc\": {\n      \"general\": 2\n    }\n  },\n  \"factsVersions\": {}\n}\n";
        let unix = "{\n  \"lockFileVersion\": 26,\n  \"moduleExtensions\": {\n    \"@@a//:x.bzl%a\": {\n      \"general\": 1\n    },\n    \"@@u//:x.bzl%yq\": {\n      \"general\": 3\n    }\n  },\n  \"factsVersions\": {}\n}\n";
        let merged = "{\n  \"lockFileVersion\": 26,\n  \"moduleExtensions\": {\n    \"@@a//:x.bzl%a\": {\n      \"general\": 1\n    },\n    \"@@u//:x.bzl%yq\": {\n      \"general\": 3\n    },\n    \"@@w//:x.bzl%msvc\": {\n      \"general\": 2\n    }\n  },\n  \"factsVersions\": {}\n}\n";
        assert_eq!(merge_locks(&[list(windows), list(unix)]).unwrap(), merged);
        assert_eq!(merge_locks(&[list(unix), list(windows)]).unwrap(), merged);
        assert_eq!(merge_locks(&[list(merged), list(unix)]).unwrap(), merged);
    }

    #[test]
    fn lock_merge_keeps_a_section_only_one_host_recorded() {
        let bare = "{\n  \"lockFileVersion\": 26\n}\n";
        let full = lock("general", "d");
        assert_eq!(merge_locks(&[list(bare), list(&full)]).unwrap(), full);
    }

    #[test]
    fn lock_merge_fails_when_shared_sections_differ() {
        let error = merge_locks(&[
            list("{\n  \"lockFileVersion\": 26\n}\n"),
            list("{\n  \"lockFileVersion\": 28\n}\n"),
        ])
        .unwrap_err();
        assert!(error.contains("lockFileVersion"), "{error}");
    }

    #[test]
    fn lock_merges_crlf_only_difference_as_lf() {
        let unix = "{\n  \"f\": \"a\\nb\\n\"\n}\n";
        let windows = "{\r\n  \"f\": \"a\\r\\nb\\r\\n\"\r\n}\r\n";
        assert_eq!(merge_locks(&[list(windows), list(unix)]).unwrap(), unix);
        assert_eq!(merge_locks(&[list(unix), list(windows)]).unwrap(), unix);
    }

    #[test]
    fn lock_fails_on_real_difference_beside_crlf() {
        let unix = "{\n  \"f\": \"a\\nb\\n\"\n}\n";
        let windows = "{\r\n  \"f\": \"a\\r\\nc\\r\\n\"\r\n}\r\n";
        assert!(merge_locks(&[list(unix), list(windows)]).is_err());
    }
}
