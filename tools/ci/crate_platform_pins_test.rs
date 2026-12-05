//! Checks crate platform pins.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;

    use dx_testing::{read_json, runfiles_root, serde_json::Value};

    const LOCKFILE: &str = "cargo-bazel-lock.json";
    const WINDOWS_ARM: &str = "aarch64-pc-windows-msvc";
    const WINDOWS_X86: &str = "x86_64-pc-windows-msvc";

    const MACOS_X86: &str = "x86_64-apple-darwin";

    const DECLARED_TRIPLES: [&str; 13] = [
        "aarch64-apple-darwin",
        "aarch64-apple-ios",
        "aarch64-apple-ios-sim",
        "aarch64-linux-android",
        WINDOWS_ARM,
        "aarch64-unknown-linux-gnu",
        "wasm32-unknown-unknown",
        "wasm32-wasip1",
        MACOS_X86,
        "x86_64-apple-ios",
        "x86_64-linux-android",
        WINDOWS_X86,
        "x86_64-unknown-linux-gnu",
    ];

    const PLATFORM_CONDITIONS: [(&str, &[&str]); 12] = [
        ("aarch64-apple-darwin", &["aarch64-apple-darwin"]),
        (WINDOWS_ARM, &[WINDOWS_ARM]),
        ("aarch64-unknown-linux-gnu", &["aarch64-unknown-linux-gnu"]),
        (MACOS_X86, &[MACOS_X86]),
        (WINDOWS_X86, &[WINDOWS_X86]),
        ("x86_64-unknown-linux-gnu", &["x86_64-unknown-linux-gnu"]),
        (
            "cfg(any(target_arch = \"aarch64\", target_arch = \"x86_64\", target_arch = \"x86\"))",
            &[
                "aarch64-apple-darwin",
                "aarch64-apple-ios",
                "aarch64-apple-ios-sim",
                "aarch64-linux-android",
                WINDOWS_ARM,
                "aarch64-unknown-linux-gnu",
                MACOS_X86,
                "x86_64-apple-ios",
                "x86_64-linux-android",
                WINDOWS_X86,
                "x86_64-unknown-linux-gnu",
            ],
        ),
        (
            "cfg(any(target_os = \"linux\", target_os = \"android\"))",
            &[
                "aarch64-linux-android",
                "aarch64-unknown-linux-gnu",
                "x86_64-linux-android",
                "x86_64-unknown-linux-gnu",
            ],
        ),
        ("cfg(target_os = \"windows\")", &[WINDOWS_ARM, WINDOWS_X86]),
        (
            "cfg(target_vendor = \"apple\")",
            &[
                "aarch64-apple-darwin",
                "aarch64-apple-ios",
                "aarch64-apple-ios-sim",
                MACOS_X86,
                "x86_64-apple-ios",
            ],
        ),
        (
            "cfg(unix)",
            &[
                "aarch64-apple-darwin",
                "aarch64-apple-ios",
                "aarch64-apple-ios-sim",
                "aarch64-linux-android",
                "aarch64-unknown-linux-gnu",
                MACOS_X86,
                "x86_64-apple-ios",
                "x86_64-linux-android",
                "x86_64-unknown-linux-gnu",
            ],
        ),
        ("cfg(windows)", &[WINDOWS_ARM, WINDOWS_X86]),
    ];

    const DEP_GROUPS: [&str; 4] = ["deps", "dev_deps", "proc_macro_deps", "proc_macro_dev_deps"];

    fn declared_triples() -> BTreeSet<String> {
        DECLARED_TRIPLES
            .iter()
            .map(|triple| (*triple).to_owned())
            .collect()
    }

    fn lock() -> Value {
        read_json(&runfiles_root().join(LOCKFILE))
            .unwrap_or_else(|error| panic!("{LOCKFILE} must parse: {error}"))
    }

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn conditions() -> Vec<(String, Vec<String>)> {
        lock()["conditions"]
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(condition, triples)| (condition.to_owned(), strings(triples)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn select_keys() -> Vec<(String, BTreeSet<String>)> {
        let mut found = Vec::new();
        let Some(crates) = lock()["crates"].as_object().cloned() else {
            return found;
        };
        for (name, krate) in crates {
            for holder in ["common_attrs", "build_script_attrs"] {
                let Some(attrs) = krate.get(holder).and_then(Value::as_object) else {
                    continue;
                };
                for group in DEP_GROUPS {
                    let Some(selects) = attrs
                        .get(group)
                        .and_then(|group_attrs| group_attrs.get("selects"))
                    else {
                        continue;
                    };
                    let Some(keys) = selects.as_object() else {
                        continue;
                    };
                    found.push((name.clone(), keys.keys().cloned().collect()));
                }
            }
        }
        found
    }

    #[test]
    fn generated_conditions_name_only_declared_triples() {
        let declared = declared_triples();
        for (condition, triples) in conditions() {
            for triple in triples {
                assert!(
                    declared.contains(&triple),
                    "{condition} names {triple}, which the crate hubs do not declare"
                );
            }
        }
    }

    #[test]
    fn every_declared_triple_reaches_a_generated_condition() {
        let reached: BTreeSet<String> = conditions()
            .into_iter()
            .flat_map(|(_, triples)| triples)
            .collect();
        for triple in declared_triples() {
            assert!(
                reached.contains(&triple),
                "{triple} is declared but no generated condition selects it"
            );
        }
    }

    #[test]
    fn every_qualified_platform_keeps_its_generated_mapping() {
        let resolved = conditions();
        for (condition, expected) in PLATFORM_CONDITIONS {
            let actual = resolved
                .iter()
                .find(|&&(ref name, _)| name == condition)
                .map_or_else(
                    || panic!("{LOCKFILE} records no {condition} condition"),
                    |&(_, ref triples)| triples.as_slice(),
                );
            assert_eq!(
                actual, expected,
                "{condition} resolved to the wrong triples"
            );
        }
    }

    #[test]
    fn a_windows_arm_cfg_selects_the_windows_arm_triple() {
        let arm = "target_arch = \"aarch64\"";
        let msvc = "target_env = \"msvc\"";
        let matching: Vec<(String, Vec<String>)> = conditions()
            .into_iter()
            .filter(|&(ref condition, _)| condition.contains(arm) && condition.contains(msvc))
            .collect();
        assert!(
            !matching.is_empty(),
            "{LOCKFILE} records no aarch64 MSVC condition, so nothing proves a Windows ARM64 mapping"
        );
        for (condition, triples) in matching {
            assert_eq!(
                triples,
                [WINDOWS_ARM],
                "{condition} must select {WINDOWS_ARM} alone, or a Windows ARM64 build loses the crate"
            );
        }
    }

    #[test]
    fn cfg_selected_dependencies_keep_both_windows_architectures() {
        let selects = select_keys();
        assert!(
            !selects.is_empty(),
            "{LOCKFILE} records no cfg-selected dependency group"
        );
        for (name, keys) in selects {
            let reaches_aarch64 = keys.iter().any(|key| key.starts_with("aarch64-"));
            if keys.contains(WINDOWS_X86) && reaches_aarch64 {
                assert!(
                    keys.contains(WINDOWS_ARM),
                    "{name} selects {WINDOWS_X86} dependencies but not {WINDOWS_ARM} ones"
                );
            }
        }
    }
}
