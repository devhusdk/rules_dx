extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use serde_json::Value;
    use std::fs;

    const NON_LANGUAGE: [&str; 1] = ["appimage"];

    fn language_dirs(root: &Path) -> BTreeSet<PathBuf> {
        fs::read_dir(root)
            .expect("read root")
            .filter_map(|entry| {
                let path = entry.expect("entry").path();
                let name = path.file_name().expect("name").to_str().expect("utf8");
                (path.join("lang.json").is_file() && !NON_LANGUAGE.contains(&name))
                    .then(|| PathBuf::from(name))
            })
            .collect()
    }

    fn lang_schema() -> Value {
        serde_json::from_str(&dx_testing::read_runfiles("core/modules/lang.schema.json"))
            .expect("lang.schema.json")
    }

    fn name_problem(root: &Path, dir: &Path) -> Option<String> {
        let text = fs::read_to_string(root.join(dir).join("lang.json")).expect("lang.json");
        let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
        let name = dir.to_str().expect("utf8");
        (manifest["name"] != name).then(|| format!("{name}: name must be {name}"))
    }

    #[test]
    fn every_lang_json_is_named_after_its_dir() {
        let root = dx_testing::rules_dx_source().unwrap();
        let dirs = language_dirs(&root);
        assert!(!dirs.is_empty(), "no language dirs");
        let found: Vec<String> = dirs
            .iter()
            .filter_map(|dir| name_problem(&root, dir))
            .collect();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn every_hub_names_an_extension_its_own_language_exports() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut hubs = 0usize;
        let mut found = Vec::new();
        for dir in language_dirs(&root) {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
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
                    fs::read_to_string(root.join(&dir).join("extensions.bzl")).unwrap_or_default();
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
        let of_bazel: BTreeSet<&str> = table["ecosystems"]
            .as_array()
            .expect("ecosystems")
            .iter()
            .filter(|row| row["manifest"] == "MODULE.bazel")
            .filter_map(|row| row["name"].as_str())
            .collect();
        let mut used = BTreeSet::new();
        let mut unknown = Vec::new();
        for dir in language_dirs(&root) {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
            let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
            for entry in manifest["ecosystems"].as_array().expect("ecosystems") {
                let id = entry.as_str().expect("id");
                if !ids.contains(id) {
                    unknown.push(format!("{}: {id} is not in ecosystems.json", dir.display()));
                }
                used.extend([id.to_owned()]);
            }
        }
        assert!(unknown.is_empty(), "{}", unknown.join("\n"));
        let unused: Vec<&String> = ids
            .iter()
            .filter(|id| !of_bazel.contains(id.as_str()) && !used.contains(*id))
            .collect();
        assert!(unused.is_empty(), "no lang.json lists {unused:?}");
    }

    #[test]
    fn every_limit_is_named_after_its_language_and_leaves_a_platform_out() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut problems = Vec::new();
        for dir in language_dirs(&root) {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
            let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
            let language: BTreeSet<String> =
                platform_names(&manifest["platforms"]).into_iter().collect();
            for (name, limit) in manifest["limits"].as_object().into_iter().flatten() {
                let limited: BTreeSet<String> =
                    platform_names(&limit["platforms"]).into_iter().collect();
                if !name.starts_with(&format!("{}_", dir.display())) {
                    problems.push(format!(
                        "{0}: the name of {name} must start with {0}_",
                        dir.display()
                    ));
                }
                if !limited.is_subset(&language) || limited == language {
                    problems.push(format!(
                        "{}: {name} must run on some of {language:?}, but not on all",
                        dir.display()
                    ));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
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
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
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
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => panic!("read {}: {error}", dir.display()),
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
        let tools = fs::read_to_string(root.join("tools/quality/family_tools.bzl"))
            .expect("family_tools.bzl");
        let mut expected = BTreeSet::from(["//core/quality:tool_defs.bzl".to_owned()]);
        for dir in language_dirs(&root) {
            for file in tools_files(&root.join(&dir).join("private/quality")) {
                expected.extend([format!("//{}/private/quality:{file}", dir.display())]);
            }
        }
        for file in tools_files(&root.join("core/quality/families")) {
            expected.extend([format!("//core/quality:families/{file}")]);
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

    fn pin_files(dir: &Path, base: &Path, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pin_files(&path, base, found);
                continue;
            }
            if path.file_name().is_some_and(|name| name == "pins.json") {
                let relative = path.strip_prefix(base).expect("under base");
                found.extend([dx_path::posix(relative)]);
            }
        }
    }

    #[test]
    fn pins_list_every_pins_json_under_the_language_dir() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut problems = Vec::new();
        for dir in language_dirs(&root) {
            let base = root.join(&dir);
            let mut files = BTreeSet::new();
            pin_files(&base, &base, &mut files);
            let text = fs::read_to_string(base.join("lang.json")).expect("lang.json");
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
        let table: Value =
            serde_json::from_str(&dx_testing::read_runfiles("platforms/platforms.json"))
                .expect("platforms.json");
        table["platforms"]
            .as_object()
            .expect("platforms object")
            .clone()
    }

    fn table_platforms(flag: &str) -> Vec<String> {
        platform_table()
            .into_iter()
            .filter_map(|(name, row)| (row[flag].as_bool() == Some(true)).then_some(name))
            .collect()
    }

    fn platform_names(value: &Value) -> Vec<String> {
        value.as_array().map_or_else(
            || {
                value
                    .as_object()
                    .map_or_else(Vec::new, |items| items.keys().cloned().collect())
            },
            |items| {
                items
                    .iter()
                    .map(|item| item.as_str().expect("platform").to_owned())
                    .collect()
            },
        )
    }

    #[test]
    fn lang_json_platforms_exist_in_the_platform_table() {
        let root = dx_testing::rules_dx_source().unwrap();
        let table = platform_table();
        let mut problems = Vec::new();
        for dir in language_dirs(&root) {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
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
        let schema = lang_schema();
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
        assert_eq!(
            platform_names(&properties["evidence"]["properties"]),
            dx_platforms::SUPPORTED_PLATFORMS,
            "lang.schema.json evidence keys"
        );
    }

    #[test]
    fn every_platform_reason_has_evidence() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut problems = Vec::new();
        for dir in language_dirs(&root)
            .into_iter()
            .chain(NON_LANGUAGE.map(PathBuf::from))
        {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
            let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
            let name = dir.display();
            let sorted =
                |value: &Value| -> BTreeSet<String> { platform_names(value).into_iter().collect() };
            let reasons = sorted(&manifest["unsupported"]);
            let evidence = sorted(&manifest["evidence"]);
            for platform in reasons.difference(&evidence) {
                problems.push(format!(
                    "{name}: the reason for {platform} in unsupported needs evidence"
                ));
            }
            for platform in evidence.difference(&reasons) {
                problems.push(format!(
                    "{name}: {platform} has evidence but no reason in unsupported"
                ));
            }
            for (row, limit) in manifest["limits"].as_object().into_iter().flatten() {
                if limit["platforms"].is_array() != limit["evidence"].is_object() {
                    problems.push(format!(
                        "{name}: {row} needs both platforms and evidence, or neither"
                    ));
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn lang_json_supports_each_platform_or_says_why_not() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut problems = Vec::new();
        for dir in language_dirs(&root)
            .into_iter()
            .chain(NON_LANGUAGE.map(PathBuf::from))
        {
            let text = fs::read_to_string(root.join(&dir).join("lang.json")).expect("lang.json");
            let manifest: Value = serde_json::from_str(&text).expect("lang.json parses");
            let name = manifest["name"].as_str().expect("name");
            let platforms = platform_names(&manifest["platforms"]);
            let unsupported = platform_names(&manifest["unsupported"]);
            if platforms.is_empty() {
                problems.push(format!("{name}: platforms is empty"));
            }
            for platform in dx_platforms::SUPPORTED_PLATFORMS {
                let listed = |names: &[String]| names.iter().any(|known| known == platform);
                match (listed(&platforms), listed(&unsupported)) {
                    (true, true) => problems.push(format!(
                        "{name}: {platform} is in both platforms and unsupported"
                    )),
                    (false, false) => {
                        problems.push(format!("{name}: {platform} needs a reason in unsupported"));
                    }
                    (true, false) | (false, true) => {}
                }
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}
