use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

const NON_LANGUAGE: [&str; 1] = ["appimage"];

fn language_dirs(root: &Path) -> BTreeSet<PathBuf> {
    let mut dirs = BTreeSet::new();
    for entry in std::fs::read_dir(root).expect("read root") {
        let path = entry.expect("entry").path();
        let name = path.file_name().expect("name").to_str().expect("utf8");
        if path.join("lang.json").is_file() && !NON_LANGUAGE.contains(&name) {
            dirs.insert(PathBuf::from(name));
        }
    }
    dirs
}

fn type_problem(path: &str, value: &Value, schema: &Value) -> Option<String> {
    let wanted = schema["type"].as_str()?;
    let ok = match wanted {
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "boolean" => value.is_boolean(),
        _ => true,
    };
    (!ok).then(|| format!("{path}: expected {wanted}"))
}

fn value_problems(path: &str, value: &Value, schema: &Value, defs: &Value) -> Vec<String> {
    let schema = match schema["$ref"].as_str() {
        Some(reference) => &defs[reference.trim_start_matches("#/$defs/")],
        None => schema,
    };
    if let Some(problem) = type_problem(path, value, schema) {
        return vec![problem];
    }
    let mut problems = Vec::new();
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        problems.push(format!("{path}: {value} is not allowed"));
    }
    match value {
        Value::String(text) => {
            let min = schema["minLength"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0);
            if text.len() < min {
                problems.push(format!("{path}: empty string"));
            }
        }
        Value::Array(items) => {
            let seen: BTreeSet<String> = items.iter().map(Value::to_string).collect();
            if schema["uniqueItems"] == true && seen.len() != items.len() {
                problems.push(format!("{path}: duplicate items"));
            }
            for item in items {
                problems.extend(value_problems(path, item, &schema["items"], defs));
            }
        }
        Value::Object(object) => {
            let child = |key: &str| match path {
                "" => key.to_owned(),
                _ => format!("{path}.{key}"),
            };
            if schema["additionalProperties"].is_object() {
                for (key, value) in object {
                    problems.extend(value_problems(
                        &child(key),
                        value,
                        &schema["additionalProperties"],
                        defs,
                    ));
                }
            }
            let Some(properties) = schema["properties"].as_object() else {
                return problems;
            };
            for key in schema["required"].as_array().into_iter().flatten() {
                let key = key.as_str().expect("required key");
                if !object.contains_key(key) {
                    problems.push(format!("{}: missing", child(key)));
                }
            }
            for (key, value) in object {
                match properties.get(key) {
                    Some(property) => {
                        problems.extend(value_problems(&child(key), value, property, defs));
                    }
                    None => problems.push(format!("{}: not in the schema", child(key))),
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    problems
}

fn schema_problems(manifest: &Value, schema: &Value) -> Vec<String> {
    if !manifest.is_object() {
        return vec!["not an object".to_owned()];
    }
    value_problems("", manifest, schema, &schema["$defs"])
}

fn problems(root: &Path, dir: &Path, schema: &Value) -> Vec<String> {
    let file = root.join(dir).join("lang.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return vec![format!("{}: lang.json missing", dir.display())];
    };
    let manifest: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => return vec![format!("{}: {error}", file.display())],
    };
    let mut found: Vec<String> = schema_problems(&manifest, schema)
        .into_iter()
        .map(|problem| format!("{}: {problem}", dir.display()))
        .collect();
    let name = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
    if manifest["name"] != name {
        found.push(format!("{}: name must be {name}", dir.display()));
    }
    found
}

#[test]
fn every_language_dir_has_a_valid_lang_json() {
    let root = dx_testing::rules_dx_source().unwrap();
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("lang.schema.json");
    let dirs = language_dirs(&root);
    assert!(dirs.len() > 40, "found only {} language dirs", dirs.len());
    let found: Vec<String> = dirs
        .iter()
        .flat_map(|dir| problems(&root, dir, &schema))
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn schema_rejects_a_bad_manifest() {
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("schema");
    let bad =
        serde_json::json!({"name": "x", "extra": 1, "platforms": ["beos"], "tools": ["a", "a"]});
    let found = schema_problems(&bad, &schema).join("\n");
    assert!(found.contains("title: missing"), "{found}");
    assert!(found.contains("extra: not in the schema"), "{found}");
    assert!(found.contains("is not allowed"), "{found}");
    assert!(found.contains("duplicate items"), "{found}");
}

#[test]
fn schema_rejects_an_empty_command() {
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("schema");
    let bad = serde_json::json!({"commands": {"go": "", "mix": 1}});
    let found = schema_problems(&bad, &schema);
    for want in ["commands.go: empty string", "commands.mix: expected string"] {
        assert!(
            found.iter().any(|problem| problem == want),
            "{want}: {found:?}"
        );
    }
}

#[test]
fn schema_rejects_a_bad_setup() {
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("schema");
    let bad = serde_json::json!({"setup": {
        "cc_toolchains": "yes",
        "extra": [],
        "flags": [""],
        "licenses": [{"id": "x"}],
        "hubs": [{"ecosystem": "", "manifest": "m", "hub": 1, "version": "1"}],
    }});
    let found = schema_problems(&bad, &schema);
    for want in [
        "setup.cc_toolchains: expected boolean",
        "setup.extra: not in the schema",
        "setup.flags: empty string",
        "setup.licenses.platforms: missing",
        "setup.hubs.extension: missing",
        "setup.hubs.ecosystem: empty string",
        "setup.hubs.hub: expected string",
        "setup.hubs.version: not in the schema",
    ] {
        assert!(
            found.iter().any(|problem| problem == want),
            "{want}: {found:?}"
        );
    }
}

#[test]
fn schema_rejects_a_hub_missing_any_key() {
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("schema");
    let full = serde_json::json!({
        "ecosystem": "cargo",
        "manifest": "Cargo.toml",
        "lock": "Cargo.lock",
        "state": null,
        "extension": "@rules_dx//rust:extensions.bzl",
        "tag": "from_cargo",
        "hub": "crates",
        "resolver": null,
        "imports": "name",
    });
    let whole = serde_json::json!({"setup": {"hubs": [full.clone()]}});
    let found = schema_problems(&whole, &schema);
    assert!(
        found.iter().all(|problem| !problem.starts_with("setup")),
        "{found:?}"
    );
    for key in full.as_object().expect("entry").keys() {
        let mut entry = full.clone();
        entry.as_object_mut().expect("entry").remove(key);
        let bad = serde_json::json!({"setup": {"hubs": [entry]}});
        let found = schema_problems(&bad, &schema);
        let want = format!("setup.hubs.{key}: missing");
        assert!(found.contains(&want), "{want}: {found:?}");
    }
}

#[test]
fn every_hub_names_an_extension_its_own_language_exports() {
    let root = dx_testing::rules_dx_source().unwrap();
    let mut hubs = 0;
    let mut found = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        for hub in manifest["setup"]["hubs"].as_array().into_iter().flatten() {
            hubs += 1;
            let ecosystem = hub["ecosystem"].as_str().expect("ecosystem");
            let want = format!("@rules_dx//{}:extensions.bzl", dir.display());
            if hub["extension"] != want.as_str() {
                found.push(format!(
                    "{}: {ecosystem} extension must be {want}",
                    dir.display()
                ));
            }
            let exports =
                std::fs::read_to_string(root.join(&dir).join("extensions.bzl")).unwrap_or_default();
            if !exports
                .lines()
                .any(|line| line.starts_with(&format!("{ecosystem} = ")))
            {
                found.push(format!(
                    "{}/extensions.bzl exports no {ecosystem}",
                    dir.display()
                ));
            }
            if hub["lock"].is_null() && !hub["tag"].is_null() {
                found.push(format!(
                    "{}: {ecosystem} has a tag but no lock",
                    dir.display()
                ));
            }
        }
    }
    assert!(hubs >= 5, "found only {hubs} hubs");
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn ecosystems_are_dx_ids_and_every_id_is_used() {
    let root = dx_testing::rules_dx_source().unwrap();
    let table: Value =
        serde_json::from_str(&dx_testing::read_runfiles("cli/ecosystems/ecosystems.json"))
            .expect("ecosystems.json");
    let ids: BTreeSet<String> = table["ecosystems"]
        .as_array()
        .expect("ecosystems")
        .iter()
        .map(|row| row["name"].as_str().expect("name").to_owned())
        .collect();
    let mut used = BTreeSet::new();
    let mut unknown = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        for id in manifest["ecosystems"].as_array().expect("ecosystems") {
            let id = id.as_str().expect("id");
            if !ids.contains(id) {
                unknown.push(format!("{}: {id} is not in ecosystems.json", dir.display()));
            }
            used.insert(id.to_owned());
        }
    }
    assert!(unknown.is_empty(), "{}", unknown.join("\n"));
    let unused: Vec<&String> = ids
        .iter()
        .filter(|id| id.as_str() != "bazel" && !used.contains(*id))
        .collect();
    assert!(unused.is_empty(), "no lang.json lists {unused:?}");
}

fn bzl_label_path(label: &str) -> String {
    let (package, file) = label.split_once(':').expect("quality.bzl is package:file");
    format!("{package}/{file}")
}

#[test]
fn every_quality_bzl_exists() {
    let root = dx_testing::rules_dx_source().unwrap();
    let mut problems = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let Some(label) = manifest["quality"]["bzl"].as_str() else {
            continue;
        };
        let path = bzl_label_path(label);
        if !root.join(&path).is_file() {
            problems.push(format!("{}: {path} does not exist", dir.display()));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn tools_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_str()
                .expect("utf8")
                .to_owned()
        })
        .filter(|name| name.ends_with("_tools.bzl"))
        .collect()
}

#[test]
fn every_tools_bzl_is_loaded_by_quality_tools() {
    let root = dx_testing::rules_dx_source().unwrap();
    let tools = std::fs::read_to_string(root.join("tools/quality/family_tools.bzl"))
        .expect("family_tools.bzl");
    let mut expected = BTreeSet::new();
    for dir in language_dirs(&root) {
        for file in tools_files(&root.join(&dir).join("private/quality")) {
            expected.insert(format!("//{}/private/quality:{file}", dir.display()));
        }
    }
    for file in tools_files(&root.join("core/quality/families")) {
        expected.insert(format!("//core/quality:families/{file}"));
    }
    let loaded: BTreeSet<String> = tools
        .lines()
        .filter_map(|line| line.strip_prefix("load(\""))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect();
    let problems: Vec<String> = expected
        .difference(&loaded)
        .map(|label| format!("tools/quality/family_tools.bzl does not load {label}"))
        .chain(
            loaded
                .difference(&expected)
                .map(|label| format!("tools/quality/family_tools.bzl loads unknown {label}")),
        )
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn exported_names(defs: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in defs.lines() {
        let name = match line.strip_prefix("def ") {
            Some(rest) => rest.split('(').next().unwrap_or(""),
            None => line.split_once(" = ").map_or("", |(name, _)| name),
        };
        let valid = name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if valid && name.starts_with(|c: char| c.is_ascii_lowercase()) {
            names.insert(name.to_owned());
        }
    }
    names
}

fn pin_files(dir: &Path, base: &Path, found: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            pin_files(&path, base, found);
        } else if path.file_name().is_some_and(|name| name == "pins.json") {
            let relative = path.strip_prefix(base).expect("under base");
            found.insert(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[test]
fn entry_points_list_every_rule_defs_bzl_exports() {
    let root = dx_testing::rules_dx_source().unwrap();
    let mut problems = Vec::new();
    for dir in language_dirs(&root) {
        let Ok(defs) = std::fs::read_to_string(root.join(&dir).join("defs.bzl")) else {
            continue;
        };
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let listed: BTreeSet<&str> = manifest["entry_points"]
            .as_array()
            .expect("entry_points")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for name in exported_names(&defs) {
            if !listed.contains(name.as_str()) {
                problems.push(format!("{}: entry_points lacks {name}", dir.display()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn exported_names_reads_defs_and_assignments() {
    let names = exported_names(
        "def a_rule(x):\n    pass\nb_rule = rule()\nInfo = provider()\nCONST = 1\ndef _private():\n",
    );
    assert_eq!(names.into_iter().collect::<Vec<_>>(), ["a_rule", "b_rule"]);
}

#[test]
fn pins_list_every_pins_json_under_the_language_dir() {
    let root = dx_testing::rules_dx_source().unwrap();
    let mut problems = Vec::new();
    for dir in language_dirs(&root) {
        let base = root.join(&dir);
        let mut files = BTreeSet::new();
        pin_files(&base, &base, &mut files);
        let text = std::fs::read_to_string(base.join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let listed: BTreeSet<&str> = manifest["pins"]
            .as_array()
            .expect("pins")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for file in &files {
            if !listed.contains(file.as_str()) {
                problems.push(format!("{}: pins lacks {file}", dir.display()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn platform_table() -> serde_json::Map<String, Value> {
    let table: Value = serde_json::from_str(&dx_testing::read_runfiles("platforms/platforms.json"))
        .expect("platforms.json");
    table["platforms"]
        .as_object()
        .expect("platforms object")
        .clone()
}

fn table_platforms(flag: &str) -> Vec<String> {
    platform_table()
        .into_iter()
        .filter(|(_, row)| row[flag].as_bool() == Some(true))
        .map(|(name, _)| name)
        .collect()
}

fn platform_names(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().expect("platform").to_owned())
            .collect(),
        Value::Object(items) => items.keys().cloned().collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => Vec::new(),
    }
}

#[test]
fn lang_json_platforms_exist_in_the_platform_table() {
    let root = dx_testing::rules_dx_source().unwrap();
    let table = platform_table();
    let mut problems = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let mut listed = Vec::new();
        for field in ["platforms", "unsupported"] {
            for name in platform_names(&manifest[field]) {
                listed.push((field, name, "supported"));
            }
        }
        for license in manifest["setup"]["licenses"]
            .as_array()
            .into_iter()
            .flatten()
        {
            for name in platform_names(&license["platforms"]) {
                listed.push(("setup.licenses", name, "host"));
            }
        }
        for (field, name, flag) in listed {
            match table.get(&name) {
                None => problems.push(format!(
                    "{}: {field} {name} is not in platforms/platforms.json",
                    dir.display()
                )),
                Some(row) if row[flag].as_bool() != Some(true) => problems.push(format!(
                    "{}: {field} {name} is not {flag} in platforms/platforms.json",
                    dir.display()
                )),
                Some(_) => {}
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn derived_platform_lists_match_the_platform_table() {
    assert_eq!(table_platforms("host"), dx_platforms::HOST_PLATFORMS);
    assert_eq!(
        table_platforms("supported"),
        dx_platforms::SUPPORTED_PLATFORMS
    );
    let schema: Value =
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("lang.schema.json");
    let properties = &schema["properties"];
    assert_eq!(
        platform_names(&properties["platforms"]["items"]["enum"]),
        dx_platforms::SUPPORTED_PLATFORMS,
        "lang.schema.json platforms enum"
    );
    assert_eq!(
        platform_names(&properties["unsupported"]["properties"]),
        dx_platforms::SUPPORTED_PLATFORMS,
        "lang.schema.json unsupported keys"
    );
}

fn unsupported_platforms(cell: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for part in cell.split("; ") {
        let name = part.split(": ").next().unwrap_or("");
        for id in name.split(", ") {
            let id = id.trim_matches('`');
            if dx_platforms::SUPPORTED_PLATFORMS.contains(&id) {
                out.insert(id.to_owned());
            }
        }
    }
    out
}

#[test]
fn lang_json_platforms_equal_the_support_matrix() {
    let root = dx_testing::rules_dx_source().unwrap();
    let matrix = std::fs::read_to_string(dx_testing::resolve_runfiles("docs/support-matrix.md"))
        .expect("support-matrix.md");
    let mut rows = std::collections::BTreeMap::new();
    let mut in_table = false;
    for line in matrix.lines() {
        if line == "## Languages" || line == "## Targets" {
            in_table = true;
        } else if line.starts_with("## ") {
            in_table = false;
        } else if in_table && line.starts_with("| ") && !line.starts_with("| ---") {
            let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
            rows.insert(cells[0].to_lowercase(), unsupported_platforms(cells[1]));
        }
    }
    let mut drift = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let title = manifest["title"].as_str().expect("title").to_lowercase();
        let Some(unsupported) = rows.get(&title) else {
            continue;
        };
        let want: BTreeSet<String> = dx_platforms::SUPPORTED_PLATFORMS
            .iter()
            .filter(|p| !unsupported.contains(**p))
            .map(|p| (*p).to_owned())
            .collect();
        let have: BTreeSet<String> = manifest["platforms"]
            .as_array()
            .expect("platforms")
            .iter()
            .map(|p| p.as_str().expect("platform").to_owned())
            .collect();
        if want != have {
            drift.push(format!(
                "{}: lang.json {have:?}, support matrix {want:?}",
                dir.display()
            ));
        }
    }
    assert!(
        drift.is_empty(),
        "lang.json platforms differ from docs/support-matrix.md:\n{}",
        drift.join("\n")
    );
}

#[test]
fn lang_json_platforms_are_not_empty_and_unsupported_names_only_missing_platforms() {
    let root = dx_testing::rules_dx_source().unwrap();
    let mut problems = Vec::new();
    for dir in language_dirs(&root) {
        let text = std::fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let name = manifest["name"].as_str().expect("name");
        let platforms = manifest["platforms"].as_array().expect("platforms");
        if platforms.is_empty() {
            problems.push(format!("{name}: platforms is empty"));
        }
        let Some(unsupported) = manifest.get("unsupported").and_then(Value::as_object) else {
            continue;
        };
        for platform in unsupported.keys() {
            if platforms
                .iter()
                .any(|p| p.as_str() == Some(platform.as_str()))
            {
                problems.push(format!(
                    "{name}: {platform} is in both platforms and unsupported"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn release_workflow_llvm_runtimes_match_the_platform_table_llvm_names() {
    let root = dx_testing::rules_dx_source().unwrap();
    let workflow = std::fs::read_to_string(root.join(".github/workflows/release-tools.yml"))
        .expect("release-tools.yml");
    let job = workflow
        .split("\n  llvm-runtimes:\n")
        .nth(1)
        .expect("llvm-runtimes job");
    let mut listed: Vec<String> = job
        .lines()
        .filter_map(|line| line.trim().strip_prefix("platforms: "))
        .flat_map(str::split_whitespace)
        .map(str::to_owned)
        .collect();
    listed.sort();
    let mut table: Vec<String> = platform_table()
        .values()
        .filter_map(|row| row["names"]["llvm"].as_str().map(str::to_owned))
        .collect();
    table.sort();
    assert_eq!(listed, table);
}
