extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use core::cmp::Ordering;

    use dx_module_bazel::{ModuleError, ModuleFile, Value, compare_module_versions};
    use std::fs;
    use std::path::Path;

    const UNPINNED: &[&str] = &["bazel_features", "tar.bzl", "rules_batch"];

    const NON_REGISTRY_OVERRIDES: [&str; 3] =
        ["archive_override", "git_override", "local_path_override"];

    fn consumer_deps(module: &ModuleFile) -> impl Iterator<Item = &str> {
        module
            .calls_named("bazel_dep")
            .filter(|call| {
                !matches!(call.arg("dev_dependency"), Some(Value::Ident(value)) if value == "True")
            })
            .filter_map(|call| call.str("name"))
            .filter(|name| !UNPINNED.contains(name))
    }

    fn pin_problems(module: &ModuleFile, name: &str) -> Vec<String> {
        let mut problems = Vec::new();
        let archived = module
            .calls_named("archive_override")
            .any(|call| call.str("module_name") == Some(name));
        match (
            module.bazel_dep_version(name),
            module.override_version(name),
        ) {
            (Err(error), _) => problems.push(error.to_string()),
            (Ok(_), Err(_)) if archived => {}
            (Ok(_), Err(ModuleError::OverrideNotFound { .. })) => {}
            (Ok(_), Err(error)) => problems.push(error.to_string()),
            (Ok(floor), Ok(tested)) if floor.value == tested.value => {}
            (Ok(floor), Ok(tested)) => problems.push(format!(
                "single_version_override {name:?} is {} but its bazel_dep is {}",
                tested.value, floor.value
            )),
        }
        match module.floor_comment(name) {
            Ok(Some(reason)) if reason.starts_with("equals tested") => {}
            Ok(Some(_)) => problems.push(format!(
                "bazel_dep {name:?} floor comment must start with \"equals tested\""
            )),
            Ok(None) => problems.push(format!(
                "bazel_dep {name:?} has no `# floor: <reason>` comment directly above it"
            )),
            Err(error) => problems.push(error.to_string()),
        }
        problems
    }

    fn violations(source: &str) -> Vec<String> {
        let module = match ModuleFile::parse(source) {
            Ok(module) => module,
            Err(error) => return vec![error.to_string()],
        };
        let mut problems = Vec::new();
        for call in module.calls_named("bazel_dep") {
            if call.str("name").is_none() {
                problems.push(format!(
                    "bazel_dep at line {} has no literal name",
                    call.line
                ));
            }
            if let Some(version) = call.str("version")
                && version.contains(".dx.")
            {
                problems.push(format!(
                    "bazel_dep at line {} has the version {version:?}; a consumer resolves BCR versions only",
                    call.line
                ));
            }
        }
        for name in consumer_deps(&module) {
            problems.extend(pin_problems(&module, name));
        }
        problems
    }

    fn fragment_violations(
        source: &str,
        label: &str,
        floors: &BTreeMap<&str, &str>,
    ) -> Vec<String> {
        let module = match ModuleFile::parse(source) {
            Ok(module) => module,
            Err(error) => return vec![format!("{label}: {error}")],
        };
        let mut problems = Vec::new();
        for call in module.calls_named("bazel_dep") {
            let (Some(name), Some(version)) = (call.str("name"), call.str("version")) else {
                continue;
            };
            if let Some(floor) = floors.get(name)
                && version != *floor
            {
                problems.push(format!(
                    "{label}: bazel_dep {name:?} is {version} but its floor is {floor}"
                ));
            }
        }
        problems
    }

    #[test]
    fn consumer_fragments_pin_consumer_deps_at_their_floors() {
        let root = ModuleFile::parse(&dx_testing::read_runfiles("MODULE.bazel"))
            .expect("parse MODULE.bazel");
        let floors: BTreeMap<&str, &str> = consumer_deps(&root)
            .map(|name| {
                let floor = root.bazel_dep_version(name).expect("bazel_dep version");
                (name, floor.value.as_str())
            })
            .collect();
        assert!(!floors.is_empty(), "MODULE.bazel has no consumer bazel_dep");
        let probe = dx_testing::resolve_runfiles(
            "tools/testing/hermetic/consumers/cpp_rust/module_fragment.bazel",
        );
        let consumers = probe
            .parent()
            .and_then(Path::parent)
            .expect("consumers directory");
        let mut problems = Vec::new();
        let mut seen = 0usize;
        for entry in fs::read_dir(consumers).expect("read consumers") {
            let path = entry
                .expect("consumer entry")
                .path()
                .join("module_fragment.bazel");
            if let Ok(source) = fs::read_to_string(&path) {
                seen += 1;
                let label = path
                    .parent()
                    .and_then(|dir| dir.file_name())
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                problems.extend(fragment_violations(&source, &label, &floors));
            }
        }
        assert!(
            seen >= 10,
            "found only {seen} module fragments under {consumers:?}"
        );
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn a_fragment_above_its_floor_fails() {
        let floors = BTreeMap::from([("demo", "1.2.0")]);
        let at_floor = "bazel_dep(name = \"demo\", version = \"1.2.0\")\nbazel_dep(name = \"other\", version = \"9\")\n";
        assert_eq!(
            fragment_violations(at_floor, "f", &floors),
            Vec::<String>::new()
        );
        let problems = fragment_violations(&at_floor.replace("1.2.0", "1.4.0"), "f", &floors);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("is 1.4.0 but its floor is 1.2.0"),
            "{problems:?}"
        );
    }

    #[test]
    fn root_module_floors_equal_the_tested_versions() {
        let problems = violations(&dx_testing::read_runfiles("MODULE.bazel"));
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    fn go_deps_violations(source: &str, go_sum: &str) -> Vec<String> {
        const ROOT_ONLY: &[&str] = &[
            "module_override",
            "gazelle_override",
            "archive_override",
            "gazelle_default_attributes",
        ];
        let module = match ModuleFile::parse(source) {
            Ok(module) => module,
            Err(error) => return vec![error.to_string()],
        };
        let mut problems = Vec::new();
        for (binding, _) in module.extension_bindings("@gazelle//:extensions.bzl", "go_deps") {
            let dev = module.calls_named("use_extension").any(|call| {
                call.binding.as_deref() == Some(binding)
                    && matches!(call.arg("dev_dependency"), Some(Value::Ident(ident)) if ident == "True")
            });
            if dev {
                continue;
            }
            for call in module.calls() {
                let Some((name, tag)) = call.name.rsplit_once('.') else {
                    continue;
                };
                if name == binding && ROOT_ONLY.contains(&tag) {
                    problems.push(format!(
                        "{binding}.{tag} at line {} is rejected by gazelle in a non-root module",
                        call.line
                    ));
                }
            }
        }
        for call in module.calls_named("go_repository") {
            let (Some(path), Some(version), Some(sum)) =
                (call.str("importpath"), call.str("version"), call.str("sum"))
            else {
                continue;
            };
            let line = format!("{path} {version} {sum}");
            if !go_sum.lines().any(|candidate| candidate == line) {
                problems.push(format!(
                    "go_repository at line {} does not match go.sum: {line}",
                    call.line
                ));
            }
        }
        problems
    }

    #[test]
    fn root_module_keeps_root_only_go_deps_tags_out() {
        let source = dx_testing::read_runfiles("MODULE.bazel");
        let go_sum = dx_testing::read_runfiles("go/private/deps/go.sum");
        let problems = go_deps_violations(&source, &go_sum);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn go_deps_override_and_stale_go_repository_are_rejected() {
        let go_sum = "example.com/m v1.0.0 h1:abc=\n";
        let good = "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\n\
            go_repository(name = \"m\", importpath = \"example.com/m\", version = \"v1.0.0\", sum = \"h1:abc=\")\n";
        assert_eq!(go_deps_violations(good, go_sum), Vec::<String>::new());
        let overridden = format!("{good}go_deps.module_override(path = \"example.com/m\")\n");
        let problems = go_deps_violations(&overridden, go_sum);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("go_deps.module_override"),
            "{problems:?}"
        );
        let stale = good.replace("v1.0.0\"", "v1.1.0\"");
        let stale_problems = go_deps_violations(&stale, go_sum);
        assert_eq!(stale_problems.len(), 1, "{stale_problems:?}");
        assert!(
            stale_problems[0].contains("does not match go.sum"),
            "{stale_problems:?}"
        );
    }

    fn good(dep: &str, over: Option<&str>) -> String {
        let pinned = over.map_or_else(String::new, |version| {
            format!(
                "single_version_override(\n    module_name = \"demo\",\n    version = \"{version}\",\n)\n"
            )
        });
        format!(
            "# floor: equals tested\nbazel_dep(name = \"demo\", version = \"{dep}\")\n{pinned}\nbazel_dep(name = \"dev\", version = \"9.0.0\", dev_dependency = True)\n"
        )
    }

    #[test]
    fn a_dep_at_its_tested_version_passes_with_and_without_an_override() {
        for over in [Some("1.2.0"), None] {
            assert_eq!(
                violations(&good("1.2.0", over)),
                Vec::<String>::new(),
                "{over:?}"
            );
        }
    }

    #[test]
    fn a_dx_version_is_rejected() {
        let problems = violations(&good("1.2.0.dx.1", Some("1.2.0.dx.1")));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("BCR versions only")),
            "{problems:?}"
        );
    }

    #[test]
    fn disagreeing_fixtures_fail() {
        for (source, needle) in [
            (
                good("1.2.0", Some("1.3.0")),
                "is 1.3.0 but its bazel_dep is 1.2.0",
            ),
            (
                good("1.3.0", Some("1.2.0")),
                "is 1.2.0 but its bazel_dep is 1.3.0",
            ),
            (
                good("1.2.0", None).replace("# floor: equals tested\n", ""),
                "has no `# floor: <reason>` comment",
            ),
            (
                good("1.2.0", None).replace("equals tested", "not yet searched"),
                "floor comment must start with \"equals tested\"",
            ),
        ] {
            let problems = violations(&source);
            assert_eq!(problems.len(), 1, "{needle}: {problems:?}");
            assert!(problems[0].contains(needle), "{needle}: {problems:?}");
        }
    }

    fn protobuf_violations(source: &str, paket_lock: &str) -> Vec<String> {
        let module = match ModuleFile::parse(source) {
            Ok(module) => module,
            Err(error) => return vec![error.to_string()],
        };
        let version = match module.bazel_dep_version("protobuf") {
            Ok(version) => version.value.as_str(),
            Err(error) => return vec![error.to_string()],
        };
        let release = version.split('-').next().unwrap_or_default();
        let expected = format!("3.{}", release.trim_end_matches(".0"));
        let locked = paket_lock.lines().find_map(|line| {
            line.trim()
                .strip_prefix("Google.Protobuf (")?
                .strip_suffix(')')
                .filter(|locked| locked.starts_with(|first: char| first.is_ascii_digit()))
        });
        if locked == Some(expected.as_str()) {
            Vec::new()
        } else {
            vec![format!(
                "protobuf {version} needs Google.Protobuf {expected}, but paket.lock has {locked:?}"
            )]
        }
    }

    #[test]
    fn the_nuget_protobuf_runtime_matches_the_protobuf_module() {
        let problems = protobuf_violations(
            &dx_testing::read_runfiles("MODULE.bazel"),
            &dx_testing::read_runfiles("dotnet/private/deps/paket.lock"),
        );
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn a_protobuf_runtime_of_another_release_is_found() {
        let source =
            |version: &str| format!("bazel_dep(name = \"protobuf\", version = \"{version}\")\n");
        let lock = |version: &str| {
            format!("      Google.Protobuf (>= 3.2)\n    Google.Protobuf ({version})\n")
        };
        for (module, runtime) in [("37.0-rc3", "3.37"), ("37.1", "3.37.1")] {
            assert_eq!(
                protobuf_violations(&source(module), &lock(runtime)),
                Vec::<String>::new(),
                "{module} {runtime}"
            );
        }
        for (module, paket_lock) in [
            ("37.0", lock("3.36")),
            ("37.1", lock("3.37")),
            ("37.0", String::new()),
        ] {
            let problems = protobuf_violations(&source(module), &paket_lock);
            assert_eq!(problems.len(), 1, "{module} {paket_lock:?}: {problems:?}");
        }
    }

    fn lock_violations(source: &str, lock_json: &str) -> Vec<String> {
        let module = match ModuleFile::parse(source) {
            Ok(module) => module,
            Err(error) => return vec![error.to_string()],
        };
        let lock: serde_json::Value = match serde_json::from_str(lock_json) {
            Ok(lock) => lock,
            Err(error) => return vec![format!("MODULE.bazel.lock: {error}")],
        };
        let Some(hashes) = lock["registryFileHashes"].as_object() else {
            return vec!["MODULE.bazel.lock has no registryFileHashes".to_owned()];
        };
        let mut problems = Vec::new();
        for call in module.calls_named("bazel_dep") {
            let Some(name) = call.str("name") else {
                continue;
            };
            let outside = NON_REGISTRY_OVERRIDES.iter().any(|kind| {
                module
                    .calls_named(kind)
                    .any(|candidate| candidate.str("module_name") == Some(name))
            });
            let Ok(declared) = module.bazel_dep_version(name) else {
                continue;
            };
            if outside {
                continue;
            }
            let marker = format!("/modules/{name}/");
            for key in hashes.keys() {
                let Some((_, rest)) = key.split_once(&marker) else {
                    continue;
                };
                let Some(version) = rest.strip_suffix("/MODULE.bazel") else {
                    continue;
                };
                if compare_module_versions(version, &declared.value) == Ordering::Greater {
                    problems.push(format!(
                        "bazel_dep {name:?} is {} but the lock resolves a module asking for {version}",
                        declared.value
                    ));
                }
            }
        }
        problems
    }

    #[test]
    fn no_module_asks_for_more_than_the_root_declares() {
        let problems = lock_violations(
            &dx_testing::read_runfiles("MODULE.bazel"),
            &dx_testing::read_runfiles("MODULE.bazel.lock"),
        );
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn lock_versions_above_a_bazel_dep_are_found() {
        let lock = r#"{"registryFileHashes": {
            "https://bcr.bazel.build/modules/demo/1.2.0/MODULE.bazel": "a",
            "https://bcr.bazel.build/modules/demo/1.3.0/MODULE.bazel": "b",
            "https://bcr.bazel.build/modules/other/9.0.0/MODULE.bazel": "c"
        }}"#;
        let problems = lock_violations(&good("1.2.0", None), lock);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("asking for 1.3.0"), "{problems:?}");
        let archived = format!(
            "{}archive_override(module_name = \"demo\", urls = [\"u\"])\n",
            good("1.2.0", None)
        );
        assert_eq!(lock_violations(&archived, lock), Vec::<String>::new());
    }
}
