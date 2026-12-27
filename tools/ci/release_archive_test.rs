#[cfg(test)]
mod tests {
    use dx_release_tools::candidate::ships;
    use dx_release_tools::modules::root_only_override_error;
    use serde_json::Value;
    use std::iter;
    use std::path::Path;

    fn split(label: &str) -> Option<(&str, &str)> {
        label.strip_prefix("//")?.split_once(':')
    }

    fn in_archive(package: &str, name: &str) -> bool {
        let path = format!("{package}/{name}");
        ships(Path::new(package), path.trim_start_matches('/'))
    }

    fn labels<'target>(target: &'target Value, field: &str) -> impl Iterator<Item = &'target str> {
        target
            .pointer(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    fn left_out(targets: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in targets.lines() {
            let target: Value =
                serde_json::from_str(line).unwrap_or_else(|error| panic!("{line}: {error}"));
            let name = ["/rule/name", "/sourceFile/name"]
                .into_iter()
                .find_map(|field| target.pointer(field)?.as_str())
                .unwrap_or_else(|| panic!("a target without a name: {line}"));
            let (package, _) =
                split(name).unwrap_or_else(|| panic!("{name} is not in the main repository"));
            if !in_archive(package, "BUILD.bazel") {
                continue;
            }
            found.extend(
                iter::once(name)
                    .chain(labels(&target, "/sourceFile/subinclude"))
                    .chain(labels(&target, "/rule/ruleInput"))
                    .filter(|label| {
                        split(label).is_some_and(|(owner, file)| !in_archive(owner, file))
                    })
                    .map(|label| format!("{label} (needed by //{package})")),
            );
        }
        found
    }

    #[test]
    fn the_release_archive_ships_every_file_and_package_its_packages_name() {
        let targets =
            dx_testing::read_runfiles(&dx_testing::env_text("DX_RELEASE_ARCHIVE_TARGETS"));
        assert!(!targets.is_empty(), "//:module_srcs has no target");
        let found = left_out(&targets);
        assert!(
            found.is_empty(),
            "the release archive leaves out what a package in it names; move the file to a shipped package, or mark the target that names it testonly:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn the_release_accepts_the_overrides_of_the_root_module() {
        root_only_override_error(&dx_testing::read_runfiles("MODULE.bazel"))
            .unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn each_kind_of_reference_to_a_left_out_file_is_reported() {
        for (reference, target, want) in [
            (
                "load",
                r#"{"type":"SOURCE_FILE","sourceFile":{"name":"//cc:BUILD.bazel","subinclude":["//cc:defs.bzl","//cc/tests:subject.bzl","@@rules_cc+//cc:defs.bzl"]}}"#,
                vec!["//cc/tests:subject.bzl (needed by //cc)"],
            ),
            (
                "deps",
                r#"{"type":"RULE","rule":{"name":"//cc:lib","ruleClass":"cc_library","ruleInput":["//cc/fixtures/app:lib","//core:lib"]}}"#,
                vec!["//cc/fixtures/app:lib (needed by //cc)"],
            ),
            (
                "alias",
                r#"{"type":"RULE","rule":{"name":"//:guide","ruleClass":"alias","ruleInput":["//docs:guide.md"]}}"#,
                vec!["//docs:guide.md (needed by //)"],
            ),
            (
                "file",
                r#"{"type":"SOURCE_FILE","sourceFile":{"name":"//:MODULE.bazel.lock"}}"#,
                vec!["//:MODULE.bazel.lock (needed by //)"],
            ),
            (
                "file in a test directory of a shipped package",
                r#"{"type":"SOURCE_FILE","sourceFile":{"name":"//cc:testdata/golden.txt"}}"#,
                vec![],
            ),
            (
                "package outside the archive",
                r#"{"type":"RULE","rule":{"name":"//cc/tests:lib","ruleClass":"cc_library","ruleInput":["//cc/tests:lib.cc"]}}"#,
                vec![],
            ),
        ] {
            assert_eq!(left_out(target), want, "{reference}");
        }
    }
}
