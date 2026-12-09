extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use core::time::Duration;
    use std::env;
    use std::fs;
    use std::path::Path;

    use dx_testing::serde_json::{self, Map, Value, json};

    const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

    const CRATES_IO_DOWNLOADS: &str = "https://static.crates.io/";

    const MEMBER_ROOT: &str = "path+file:///rules_dx";

    const ADVISORIES_SWITCH: &str = "DX_CARGO_DENY_ADVISORIES";

    const LIMIT: Duration = Duration::from_secs(600);

    struct Edge<'dep> {
        dep: &'dep Value,
        kind: Value,
        target: Value,
    }

    fn text<'val>(value: &'val Value, key: &str) -> &'val str {
        value[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key} is a string in {value}"))
    }

    fn source(krate: &Value) -> Option<String> {
        let repository = krate.get("repository").filter(|value| !value.is_null())?;
        if let Some(url) = repository.pointer("/Http/url").and_then(Value::as_str) {
            if url.starts_with(CRATES_IO_DOWNLOADS) {
                return Some(CRATES_IO.to_owned());
            }
            return Some(format!("registry+{url}"));
        }
        let git = &repository["Git"];
        let (kind, raw_reference) = git["commitish"]
            .as_object()
            .and_then(|commitish| commitish.iter().next())
            .unwrap_or_else(|| panic!("repository {repository} is Http or Git"));
        let reference = raw_reference.as_str().unwrap_or_default();
        Some(format!(
            "git+{}?{}={reference}#{reference}",
            text(git, "remote"),
            kind.to_lowercase()
        ))
    }

    fn selected(attr: Option<&Value>) -> Vec<(Value, &Value)> {
        match attr {
            Some(Value::Array(items)) => items.iter().map(|item| (Value::Null, item)).collect(),
            Some(Value::Object(split)) => {
                let common = split
                    .get("common")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|item| (Value::Null, item));
                let selects = split
                    .get("selects")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .flat_map(|(condition, items)| {
                        items
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|item| (Value::from(condition.as_str()), item))
                    });
                common.chain(selects).collect()
            }
            None | Some(_) => Vec::new(),
        }
    }

    fn edges(krate: &Value) -> Vec<Edge<'_>> {
        let common = krate.get("common_attrs");
        let build = krate.get("build_script_attrs");
        let groups = [
            (Value::Null, common, "deps"),
            (Value::Null, common, "proc_macro_deps"),
            (Value::from("dev"), common, "deps_dev"),
            (Value::from("dev"), common, "proc_macro_deps_dev"),
            (Value::from("build"), build, "deps"),
            (Value::from("build"), build, "proc_macro_deps"),
        ];
        groups
            .into_iter()
            .flat_map(|(kind, attrs, field)| {
                selected(attrs.and_then(|group| group.get(field)))
                    .into_iter()
                    .map(move |(target, dep)| Edge {
                        dep,
                        kind: kind.clone(),
                        target,
                    })
            })
            .collect()
    }

    fn package_id(key: &str, krate: &Value, members: &Map<String, Value>) -> String {
        let name = text(krate, "name");
        let version = text(krate, "version");
        source(krate).map_or_else(
            || {
                let path = members
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| panic!("{key} is a workspace member"));
                format!("{MEMBER_ROOT}/{path}#{name}@{version}")
            },
            |origin| format!("{origin}#{name}@{version}"),
        )
    }

    fn metadata(lock: &Value, root: &Path) -> Value {
        let crates = lock["crates"].as_object().expect("lock has crates");
        let members = lock["workspace_members"]
            .as_object()
            .expect("lock has workspace_members");
        let ids: BTreeMap<&str, String> = crates
            .iter()
            .map(|(key, krate)| (key.as_str(), package_id(key, krate, members)))
            .collect();
        let mut packages = Vec::new();
        let mut nodes = Vec::new();
        for (key, krate) in crates {
            let mut dependencies = Vec::new();
            let mut resolved: BTreeMap<&str, (String, Vec<Value>)> = BTreeMap::new();
            for edge in edges(krate) {
                let dep_key = text(edge.dep, "id");
                let dep = &crates[dep_key];
                let rename = edge.dep.get("alias").cloned().unwrap_or(Value::Null);
                dependencies.push(json!({
                    "name": dep["name"],
                    "source": source(dep),
                    "req": format!("={}", text(dep, "version")),
                    "kind": edge.kind,
                    "optional": false,
                    "uses_default_features": true,
                    "features": [],
                    "target": edge.target,
                    "rename": rename,
                    "registry": null,
                }));
                let name = rename
                    .as_str()
                    .unwrap_or_else(|| text(edge.dep, "target"))
                    .to_owned();
                let dep_kind = json!({"kind": edge.kind, "target": edge.target});
                let &mut (_, ref mut kinds) = resolved.entry(dep_key).or_insert((name, Vec::new()));
                if !kinds.contains(&dep_kind) {
                    kinds.push(dep_kind);
                }
            }
            let features = crate_features(krate);
            let source = source(krate);
            let package_dir = match members.get(key).and_then(Value::as_str) {
                Some(path) if source.is_none() => root.join("members").join(path),
                _ => root.join("registry").join(key.replace(' ', "-")),
            };
            let publish = if source.is_none() {
                json!([])
            } else {
                Value::Null
            };
            let edition = krate
                .pointer("/common_attrs/edition")
                .cloned()
                .unwrap_or_else(|| Value::from("2021"));
            packages.push(json!({
            "name": krate["name"],
            "version": krate["version"],
            "id": ids[key.as_str()],
            "source": source,
            "license": krate.get("license"),
            "license_file": null,
            "dependencies": dependencies,
            "targets": [{
                "name": text(krate, "name").replace('-', "_"),
                "kind": ["lib"],
                "crate_types": ["lib"],
                "src_path": package_dir.join("lib.rs"),
                "edition": edition,
            }],
            "features": features.iter().map(|feature| (feature.clone(), json!([]))).collect::<Map<_, _>>(),
            "manifest_path": package_dir.join("Cargo.toml"),
            "edition": edition,
            "publish": publish,
        }));
            let deps: Vec<Value> = resolved
            .iter()
            .map(|(dep_key, (name, kinds))| json!({"name": name, "pkg": ids[dep_key], "dep_kinds": kinds}))
            .collect();
            nodes.push(json!({
                "id": ids[key.as_str()],
                "deps": deps,
                "dependencies": resolved.keys().map(|dep_key| &ids[dep_key]).collect::<Vec<_>>(),
                "features": features,
            }));
        }
        let workspace: Vec<&String> = members.keys().map(|key| &ids[key.as_str()]).collect();
        json!({
            "packages": packages,
            "workspace_members": workspace,
            "workspace_default_members": workspace,
            "resolve": {"nodes": nodes, "root": null},
            "workspace_root": root,
            "target_directory": root.join("target"),
            "version": 1i32,
            "metadata": null,
        })
    }

    fn crate_features(krate: &Value) -> BTreeSet<String> {
        selected(
            krate
                .get("common_attrs")
                .and_then(|attrs| attrs.get("crate_features")),
        )
        .into_iter()
        .map(|(_, feature)| text_value(feature))
        .collect()
    }

    fn text_value(value: &Value) -> String {
        value
            .as_str()
            .unwrap_or_else(|| panic!("{value} is a string"))
            .to_owned()
    }

    fn unused_ignore(record: &Value) -> Option<String> {
        let fields = &record["fields"];
        let code = fields["code"].as_str()?;
        if record["type"] != "diagnostic"
            || !matches!(
                code,
                "advisory-not-detected"
                    | "license-not-encountered"
                    | "license-exception-not-encountered"
            )
        {
            return None;
        }
        let span = fields["labels"][0]["span"].as_str()?;
        Some(format!("{code} {span}"))
    }

    fn finding(record: &Value) -> Option<String> {
        let fields = &record["fields"];
        let severity = fields["severity"].as_str().unwrap_or_default();
        if record["type"] != "diagnostic" || !matches!(severity, "error" | "warning") {
            return None;
        }
        let crates: Vec<String> = fields["graphs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|graph| graph.get("Krate"))
            .map(|krate| format!("{}@{}", text(krate, "name"), text(krate, "version")))
            .collect();
        Some(format!(
            "{severity}[{}]: {} {crates:?}",
            fields["code"].as_str().unwrap_or_default(),
            fields["message"].as_str().unwrap_or_default()
        ))
    }

    fn findings(stderr: &str) -> (Vec<String>, BTreeSet<String>) {
        let mut found = Vec::new();
        let mut unused = BTreeSet::new();
        for line in stderr.lines().filter(|line| !line.trim().is_empty()) {
            match serde_json::from_str::<Value>(line) {
                Ok(record) => match unused_ignore(&record) {
                    Some(id) => {
                        let _inserted = unused.insert(id);
                    }
                    None => found.extend(finding(&record)),
                },
                Err(_) => found.push(line.to_owned()),
            }
        }
        (found, unused)
    }

    struct Outcome {
        passed: bool,
        findings: Vec<String>,
        unused: BTreeSet<String>,
    }

    fn advisories_requested() -> bool {
        env::var_os(ADVISORIES_SWITCH).is_some_and(|value| !value.is_empty())
    }

    fn deny(lock: &Value, online: bool) -> Outcome {
        let scratch = dx_test_scratch::scratch("cargo-deny").expect("scratch");
        let root = scratch.path();
        let home = root.join("cargo-home");
        let temp = root.join("tmp");
        fs::create_dir_all(&home).expect("cargo home");
        fs::create_dir_all(&temp).expect("temp");
        let manifest = root.join("Cargo.toml");
        fs::write(&manifest, "[workspace]\n").expect("workspace manifest");
        for path in lock["workspace_members"]
            .as_object()
            .into_iter()
            .flat_map(Map::values)
            .filter_map(Value::as_str)
        {
            let member = root.join("members").join(path);
            fs::create_dir_all(&member).expect("member directory");
            fs::write(member.join("Cargo.toml"), "[package]\n").expect("member manifest");
        }
        let metadata_path = root.join("metadata.json");
        dx_testing::write_json(&metadata_path, &metadata(lock, root)).expect("metadata");
        let config = dx_testing::env_file("DX_DENY_TOML");
        let mut args = vec![
            "--manifest-path".to_owned(),
            dx_testing::path_text(&manifest),
            "--metadata-path".to_owned(),
            dx_testing::path_text(&metadata_path),
            "--config".to_owned(),
            dx_testing::path_text(&config),
            "--format".to_owned(),
            "json".to_owned(),
            "--color".to_owned(),
            "never".to_owned(),
        ];
        if !online {
            args.push("--offline".to_owned());
        }
        args.extend(["check", "--deny", "warnings"].map(str::to_owned));
        let checks: &[&str] = if online {
            &["advisories"]
        } else {
            &["licenses", "bans", "sources"]
        };
        args.extend(checks.iter().map(|check| (*check).to_owned()));
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let home_text = dx_testing::path_text(&home);
        let temp_text = dx_testing::path_text(&temp);
        let absent_cargo = dx_testing::path_text(&root.join("cargo-absent"));
        let run = dx_testing::run_within(
            &dx_testing::env_file("DX_CARGO_DENY"),
            &arg_refs,
            &[
                ("CARGO", absent_cargo.as_str()),
                ("CARGO_HOME", home_text.as_str()),
                ("TMPDIR", temp_text.as_str()),
                ("TMP", temp_text.as_str()),
                ("TEMP", temp_text.as_str()),
            ],
            LIMIT,
        )
        .expect("cargo-deny runs");
        let (findings, unused) = findings(&run.stderr);
        Outcome {
            passed: run.status.success() || (findings.is_empty() && !unused.is_empty()),
            findings,
            unused,
        }
    }

    const LOCKS: [&str; 4] = [
        "cargo-bazel-lock.json",
        "rust/private/quality/tools/cargo-bazel-lock.json",
        "thrift/private/crates/cargo-bazel-lock.json",
        "rust/tests/cargo-bazel-lock.json",
    ];

    #[test]
    fn dx_crates_pass_cargo_deny() {
        let mut unused: Option<BTreeSet<String>> = None;
        for lock_path in LOCKS {
            let lock =
                dx_testing::read_json(&dx_testing::resolve_runfiles(lock_path)).expect("lock");
            let outcome = deny(&lock, advisories_requested());
            assert!(
                outcome.passed && outcome.findings.is_empty(),
                "cargo-deny reports for {lock_path}:\n{}",
                outcome.findings.join("\n")
            );
            unused = Some(match unused {
                Some(shared) => shared.intersection(&outcome.unused).cloned().collect(),
                None => outcome.unused,
            });
        }
        let unused = unused.unwrap_or_default();
        assert!(
            unused.is_empty(),
            "deny.toml entries {unused:?} match no crate in any lock"
        );
    }

    #[test]
    fn foreign_sources_and_unlisted_licenses_fail() {
        let lock = json!({
            "crates": {
                "app 0.0.0": {
                    "name": "app",
                    "version": "0.0.0",
                    "repository": null,
                    "license": null,
                    "common_attrs": {
                        "deps": [
                            {"id": "copyleft 1.0.0", "target": "copyleft"},
                            {"id": "mirrored 1.0.0", "target": "mirrored"},
                        ],
                        "deps_dev": {"common": [], "selects": {"cfg(unix)": [{"id": "forked 1.0.0", "target": "forked_alias", "alias": "forked"}]}},
                    },
                },
                "copyleft 1.0.0": {
                    "name": "copyleft",
                    "version": "1.0.0",
                    "repository": {"Http": {"url": "https://static.crates.io/crates/copyleft/1.0.0/download"}},
                    "license": "GPL-3.0-only",
                    "common_attrs": {"crate_features": ["default"], "edition": "2024"},
                },
                "mirrored 1.0.0": {
                    "name": "mirrored",
                    "version": "1.0.0",
                    "repository": {"Http": {"url": "https://mirror.example/mirrored-1.0.0.crate"}},
                    "license": "MIT",
                },
                "forked 1.0.0": {
                    "name": "forked",
                    "version": "1.0.0",
                    "repository": {"Git": {"remote": "https://example.com/forked.git", "commitish": {"Rev": "0123456789abcdef"}}},
                    "license": "MIT",
                    "build_script_attrs": {"deps": [{"id": "copyleft 1.0.0", "target": "copyleft"}]},
                },
            },
            "workspace_members": {"app 0.0.0": "app"},
        });
        let Outcome {
            passed, findings, ..
        } = deny(&lock, false);
        let codes: Vec<&str> = findings
            .iter()
            .filter_map(|finding| {
                let (_, rest) = finding.split_once('[')?;
                rest.split_once(']')
            })
            .map(|(code, _)| code)
            .collect();
        assert!(!passed, "cargo-deny passes:\n{}", findings.join("\n"));
        assert!(codes.contains(&"rejected"), "{findings:?}");
        assert!(codes.contains(&"source-not-allowed"), "{findings:?}");
    }
}
