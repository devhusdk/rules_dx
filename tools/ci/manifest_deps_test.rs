#[cfg(test)]
mod tests {
    use toml::{Table, Value};

    const KINDS: [(&str, &str); 3] = [
        ("build-dependencies", "build"),
        ("dependencies", "normal"),
        ("dev-dependencies", "normal_dev"),
    ];

    const HANDED_ON: &str = "all_crate_deps = all_crate_deps,";

    fn table(text: &str) -> Table {
        text.parse()
            .unwrap_or_else(|error| panic!("not TOML: {error}"))
    }

    fn shipped(rel: &str) -> Option<String> {
        dx_testing::rlocation(&dx_testing::rlocation_key(rel))
            .is_ok()
            .then(|| dx_testing::read_runfiles(rel))
    }

    fn declared(manifest: &Table) -> Vec<(&'static str, String)> {
        let per_platform = manifest
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(Table::values)
            .filter_map(Value::as_table);
        let mut found = Vec::new();
        for section in per_platform.chain([manifest]) {
            for (key, kind) in KINDS {
                let names = section.get(key).and_then(Value::as_table);
                found.extend(
                    names
                        .into_iter()
                        .flat_map(Table::keys)
                        .map(|name| (kind, name.clone())),
                );
            }
        }
        found
    }

    fn takes_every(build: &str, kind: &str) -> bool {
        let wanted = format!("{kind} = True");
        build.contains(HANDED_ON)
            || build
                .split("all_crate_deps(")
                .skip(1)
                .filter_map(|rest| rest.split_once(')'))
                .any(|(args, _)| args.split(',').any(|arg| arg.trim() == wanted))
    }

    fn unused(manifest: &str, build: &str) -> Vec<String> {
        declared(&table(manifest))
            .into_iter()
            .filter(|(kind, name)| {
                !takes_every(build, kind) && !build.contains(&format!("\"@dx_crates//{name}\""))
            })
            .map(|(_, name)| name)
            .collect()
    }

    #[test]
    fn a_dependency_counts_as_used_by_label_or_by_kind() {
        let manifest = "[dependencies]\nserde = \"1\"\n[dev-dependencies]\ninsta = \"1\"\n[target.'cfg(windows)'.dependencies]\nwindows-sys = \"0.61\"\n";
        for (build, left) in [
            ("deps = []", vec!["windows-sys", "serde", "insta"]),
            (
                "deps = [\"@dx_crates//serde\"]",
                vec!["windows-sys", "insta"],
            ),
            (
                "deps = [\"@dx_crates//serde_json\"] + all_crate_deps(normal = True)",
                vec!["insta"],
            ),
            (
                "deps = all_crate_deps(\n    normal = True,\n    normal_dev = True,\n)",
                vec![],
            ),
            ("docs(\n    all_crate_deps = all_crate_deps,\n)", vec![]),
        ] {
            assert_eq!(unused(manifest, build), left, "{build}");
        }
    }

    #[test]
    fn every_manifest_dependency_is_a_dependency_of_a_target() {
        let workspace = table(&dx_testing::read_runfiles("Cargo.toml"));
        let members = workspace
            .get("workspace")
            .and_then(|value| value.get("members"))
            .and_then(Value::as_array)
            .expect("Cargo.toml lists the workspace members");
        let mut checked = false;
        let mut report = Vec::new();
        for member in members.iter().filter_map(Value::as_str) {
            let Some(manifest) = shipped(&format!("{member}/Cargo.toml")) else {
                continue;
            };
            let build = dx_testing::read_runfiles(&format!("{member}/BUILD.bazel"));
            checked = true;
            report.extend(
                unused(&manifest, &build)
                    .into_iter()
                    .map(|name| format!("{member}/Cargo.toml: {name}")),
            );
        }
        assert!(checked, "//:module_srcs holds no member manifest");
        assert!(
            report.is_empty(),
            "no target in the package's BUILD.bazel depends on these crates; delete them from the manifest and refresh the lock:\n{}",
            report.join("\n")
        );
    }
}
