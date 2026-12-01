//! Reads nested consumer `MODULE.bazel.lock` files the same way on every host: LF line endings, no
//! per-host extension entries, compared as JSON, and merged across hosts by module extension.

use std::collections::BTreeMap;

pub type Json = serde_json::Map<String, serde_json::Value>;

/// Rewrites raw and JSON-escaped CRLF line endings to LF: Windows locks carry both inside
/// generated file contents.
#[must_use]
pub fn lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace("\\r\\n", "\\n")
}

/// Names the first extension entry keyed by an `os:` or `arch:` factor.
fn per_host_entry(lock: &Json) -> Option<String> {
    let extensions = lock.get("moduleExtensions")?.as_object()?;
    extensions.iter().find_map(|(extension, entries)| {
        entries.as_object()?.keys().find_map(|factors| {
            factors
                .split(',')
                .any(|factor| factor.starts_with("os:") || factor.starts_with("arch:"))
                .then(|| format!("moduleExtensions {extension} {factors}"))
        })
    })
}

/// Parses `text` with LF line endings.
///
/// # Errors
///
/// Returns `Err` when `text` is not a JSON object or an extension entry is keyed by host.
pub fn parse(origin: &str, text: &str) -> Result<Json, String> {
    let lock = match serde_json::from_str(&lf(text)) {
        Ok(serde_json::Value::Object(lock)) => lock,
        Ok(_) => return Err(format!("{origin} is not a JSON object")),
        Err(error) => return Err(format!("{origin}: {error}")),
    };
    match per_host_entry(&lock) {
        Some(path) => Err(format!(
            "{origin} has the per-host entry {path}; every host must record the same lock"
        )),
        None => Ok(lock),
    }
}

/// Names the first path where `ours` and `theirs` differ, or `None` when they are equal.
#[must_use]
pub fn first_difference(ours: &Json, theirs: &Json) -> Option<String> {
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

const PER_EXTENSION: [&str; 3] = ["moduleExtensions", "facts", "factsVersions"];

type Raw = Box<serde_json::value::RawValue>;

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

/// Merges the locks every `(origin, text)` recorded of one workspace into one, with LF line endings.
/// Module extension entries are unioned, so an extension only one host evaluates is kept.
///
/// # Errors
///
/// Returns `Err` when there is no lock, one does not parse or has a per-host entry, two hosts
/// record one extension differently, or any other entry differs.
pub fn merge(locks: &[(String, String)]) -> Result<String, String> {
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
        let keys = parse(origin, text)?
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

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> (String, String) {
        ("host".to_string(), text.to_string())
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
        assert_eq!(merge(&[list(&lock), list(&lock)]).unwrap(), lock);
    }

    #[test]
    fn lock_merge_fails_when_locks_differ() {
        assert!(merge(&[list("{}"), list("{\"a\":1}")]).is_err());
        let error =
            merge(&[list(&lock("general", "a")), list(&lock("general", "b"))]).unwrap_err();
        assert!(
            error.contains("moduleExtensions @@py//:x.bzl%python general d"),
            "{error}"
        );
    }

    #[test]
    fn lock_merge_fails_on_per_host_entries() {
        let error = merge(&[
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
        assert_eq!(merge(&[list(windows), list(unix)]).unwrap(), merged);
        assert_eq!(merge(&[list(unix), list(windows)]).unwrap(), merged);
        assert_eq!(merge(&[list(merged), list(unix)]).unwrap(), merged);
    }

    #[test]
    fn lock_merge_keeps_a_section_only_one_host_recorded() {
        let bare = "{\n  \"lockFileVersion\": 26\n}\n";
        let full = lock("general", "d");
        assert_eq!(merge(&[list(bare), list(&full)]).unwrap(), full);
    }

    #[test]
    fn lock_merge_fails_when_shared_sections_differ() {
        let error = merge(&[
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
        assert_eq!(merge(&[list(windows), list(unix)]).unwrap(), unix);
        assert_eq!(merge(&[list(unix), list(windows)]).unwrap(), unix);
    }

    #[test]
    fn lock_fails_on_real_difference_beside_crlf() {
        let unix = "{\n  \"f\": \"a\\nb\\n\"\n}\n";
        let windows = "{\r\n  \"f\": \"a\\r\\nc\\r\\n\"\r\n}\r\n";
        assert!(merge(&[list(unix), list(windows)]).is_err());
    }

    #[test]
    fn a_per_host_entry_fails_even_on_one_host() {
        for factors in ["os:linux,arch:amd64", "os:osx", "arch:aarch64"] {
            let error = merge(&[list(&lock(factors, "d"))]).unwrap_err();
            assert!(error.contains(factors), "{error}");
        }
        assert!(parse("host", &lock("general", "d")).is_ok());
    }

    #[test]
    fn key_order_and_whitespace_do_not_count() {
        let ours = parse("ours", "{\"a\": 1, \"b\": {\"c\": 2}}").unwrap();
        let theirs = parse("theirs", "{\n  \"b\": {\"c\": 2},\n  \"a\": 1\n}\n").unwrap();
        assert_eq!(first_difference(&ours, &theirs), None);
    }
}
