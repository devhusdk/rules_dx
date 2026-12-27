extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use dx_platforms::HOST_PLATFORMS;
    use dx_testing::{env_file, read_json, resolve_runfiles};
    use serde_json::{self, Value};

    const POLICY: &str = "tools/ci/tool_policy.json";

    const DOWNLOAD_KEYS: [&str; 3] = ["sha256", "url", "urls"];

    type Downloads = BTreeMap<String, BTreeSet<String>>;

    fn entry_name(path: &[&str]) -> String {
        let mut name: Vec<&str> = path
            .iter()
            .copied()
            .take_while(|segment| !HOST_PLATFORMS.contains(segment))
            .take(2)
            .collect();
        if name.len() > 1 && name.last() == Some(&"cells") {
            let _unused = name.pop();
        }
        name.join("/")
    }

    fn collect<'val>(value: &'val Value, path: &mut Vec<&'val str>, found: &mut BTreeSet<String>) {
        match *value {
            Value::Object(ref map) if DOWNLOAD_KEYS.iter().any(|key| map.contains_key(*key)) => {
                let _unused = found.insert(entry_name(path));
            }
            Value::Object(ref map) => {
                for (key, child) in map {
                    path.push(key);
                    collect(child, path, found);
                    let _unused = path.pop();
                }
            }
            Value::Array(ref items) => {
                for item in items {
                    collect(item, path, found);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    fn pinned_downloads() -> Downloads {
        let snapshot = read_json(&env_file("DX_FILES_JSON")).expect("read the source snapshot");
        let files = snapshot
            .as_object()
            .expect("the snapshot maps paths to texts");
        let mut downloads = Downloads::new();
        for (path, text) in files {
            if path != "pins.json" && !path.ends_with("/pins.json") {
                continue;
            }
            let body = text.as_str().expect("a snapshot entry is text");
            let pins: Value = serde_json::from_str(body)
                .unwrap_or_else(|error| panic!("{path} is not valid JSON: {error}"));
            let mut found = BTreeSet::new();
            collect(&pins, &mut Vec::new(), &mut found);
            if !found.is_empty() {
                let _unused = downloads.insert(path.clone(), found);
            }
        }
        downloads
    }

    fn listed_downloads() -> Downloads {
        let policy = read_json(&resolve_runfiles(POLICY)).expect("read the tool policy");
        let pins = policy["pins"]
            .as_object()
            .unwrap_or_else(|| panic!("{POLICY}: pins maps each pins.json to its entries"));
        pins.iter()
            .map(|(path, entries)| {
                let listed = entries
                    .as_array()
                    .unwrap_or_else(|| panic!("{POLICY}: {path} lists its entries"))
                    .iter()
                    .map(|entry| {
                        entry
                            .as_str()
                            .unwrap_or_else(|| panic!("{POLICY}: {path} entry {entry} is a string"))
                            .to_owned()
                    })
                    .collect();
                (path.clone(), listed)
            })
            .collect()
    }

    fn missing_from(have: &Downloads, want: &Downloads) -> Vec<String> {
        want.iter()
            .flat_map(|(path, entries)| {
                entries
                    .iter()
                    .filter(move |entry| {
                        !have.get(path).is_some_and(|known| known.contains(*entry))
                    })
                    .map(move |entry| format!("{path}: {entry}"))
            })
            .collect()
    }

    #[test]
    fn every_pinned_download_is_on_the_tool_policy() {
        let pinned = pinned_downloads();
        let listed = listed_downloads();
        let unlisted = missing_from(&listed, &pinned);
        assert!(
            unlisted.is_empty(),
            "these pinned downloads are not in {POLICY}; a new prebuilt tool or archive needs a line there:\n{}",
            unlisted.join("\n")
        );
        let stale = missing_from(&pinned, &listed);
        assert!(
            stale.is_empty(),
            "{POLICY} lists downloads no pins.json has any more; remove them:\n{}",
            stale.join("\n")
        );
    }

    const GENERATED_PINS: [&str; 3] = [
        "core/pins/",
        "core/pins_data.bzl",
        "core/quality_pins_data.bzl",
    ];

    fn is_test(path: &str) -> bool {
        path.split('/').any(|part| {
            matches!(part, "testdata" | "tests")
                || part.ends_with("_test.bzl")
                || part.ends_with("_tests.bzl")
        })
    }

    fn holds_hash(text: &str) -> bool {
        let hex = text
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .any(|word| {
                matches!(word.len(), 64 | 96 | 128)
                    && word.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        let integrity = ["sha256-", "sha384-", "sha512-"].iter().any(|algorithm| {
            text.split(algorithm).skip(1).any(|rest| {
                rest.bytes()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
                    .count()
                    >= 43
            })
        });
        hex || integrity
    }

    #[test]
    fn a_download_hash_is_recognised() {
        for hash in [
            format!("sha256 = \"{}\"", "0a".repeat(32)),
            format!("(\"go.zip\", \"{}\")", "F9".repeat(64)),
            format!("sha256-{}=", "Az+/".repeat(11)),
            format!("sha512-{}==", "b".repeat(86)),
        ] {
            assert!(holds_hash(&hash), "{hash}");
        }
        for other in [
            format!("commit = \"{}\"", "0a".repeat(20)),
            format!("name = \"{}\"", "xy".repeat(32)),
            "integrity.startswith(\"sha256-\")".to_owned(),
        ] {
            assert!(!holds_hash(&other), "{other}");
        }
    }

    #[test]
    fn download_hashes_are_only_in_generated_bzl_files() {
        let snapshot = read_json(&env_file("DX_SOURCES_JSON")).expect("read the source snapshot");
        let files = snapshot
            .as_object()
            .expect("the snapshot maps paths to texts");
        let (generated, written): (Vec<_>, Vec<_>) = files
            .iter()
            .filter(|&(path, text)| {
                Path::new(path)
                    .extension()
                    .is_some_and(|extension| extension == "bzl")
                    && !is_test(path)
                    && holds_hash(text.as_str().expect("a snapshot entry is text"))
            })
            .map(|(path, _)| path.as_str())
            .partition(|path| GENERATED_PINS.iter().any(|pins| path.starts_with(pins)));
        assert!(
            !generated.is_empty(),
            "the snapshot holds no generated pins"
        );
        assert!(
            written.is_empty(),
            "these files hold a download hash, which dx update cannot see; move it to a pins.json:\n{}",
            written.join("\n")
        );
    }
}
