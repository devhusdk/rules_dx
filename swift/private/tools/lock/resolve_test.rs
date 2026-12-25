#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;

    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::NoFetch;
    use swift_lock::Swift;

    const REVISION: &str = "1111111111111111111111111111111111111111";

    const MANIFEST: &str = "// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: \"app\",
    dependencies: [
        .package(url: \"https://github.com/example/multi\", exact: \"1.0.0\"),
    ],
    targets: []
)
";

    const TAG: &str = "https://api.github.com/repos/example/multi/git/ref/tags/1.0.0";

    struct Archives {
        archive: Vec<u8>,
        urls: RefCell<Vec<String>>,
    }

    impl Archives {
        fn new(archive: Vec<u8>) -> Self {
            Self {
                archive,
                urls: RefCell::default(),
            }
        }
    }

    impl Download for Archives {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.urls.borrow_mut().push(url.to_owned());
            if url == TAG {
                return Ok(format!(
                    "{{\"object\": {{\"type\": \"commit\", \"sha\": \"{REVISION}\"}}}}"
                )
                .into_bytes());
            }
            Ok(self.archive.clone())
        }
    }

    fn archive_url() -> String {
        format!("https://github.com/example/multi/archive/{REVISION}.tar.gz")
    }

    fn state(location: &str) -> String {
        format!(
            "{{\n  \"pins\" : [\n    {{\n      \"identity\" : \"multi\",\n      \"kind\" : \"remoteSourceControl\",\n      \"location\" : \"{location}\",\n      \"state\" : {{\n        \"revision\" : \"{REVISION}\",\n        \"version\" : \"1.0.0\"\n      }}\n    }}\n  ],\n  \"version\" : 3\n}}\n"
        )
    }

    fn set(location: &str) -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        dx_lock_testing::dir_with(&[
            (&hub.manifest, MANIFEST),
            (hub.state.as_deref().expect("state"), &state(location)),
        ])
    }

    fn swift() -> PathBuf {
        dx_testing::runfiles_root().join(dx_testing::env_text("SWIFT"))
    }

    fn lock(dir: &Path, archives: &Archives) -> Result<Outcome, Error> {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let spec = Spec::from(hub);
        let swift = swift();
        let resolver = Swift::new(swift, &spec, archives);
        dx_lock_testing::lock(&spec, dir, &resolver, &NoFetch)
    }

    fn bare(manifest: &str) -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, manifest)])
    }

    #[test]
    fn a_manifest_with_no_state_file_writes_the_golden_state_and_lock() {
        let dir = bare(MANIFEST);
        let archives = Archives::new(fs::read(dx_testing::env_file("ARCHIVE")).expect("archive"));
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(
            archives.urls.borrow().as_slice(),
            [TAG.to_owned(), archive_url()]
        );
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let state = fs::read_to_string(dir.path().join(hub.state.as_deref().expect("state")))
            .expect("state");
        assert_eq!(state, self::state("https://github.com/example/multi"));
        let actual = dir.path().join(hub.lock.as_deref().expect("lock"));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &actual,
            "swift/private/tools/lock/testdata/multi.lock.json",
        );
    }

    fn refused_dependency(url: &str, requirement: &serde_json::Value) -> String {
        let dumped = serde_json::json!({"dependencies": [{"sourceControl": [{
            "location": {"remote": [{"urlString": url}]},
            "requirement": requirement,
        }]}]});
        let manifest = MANIFEST.replace("https://github.com/example/multi", url);
        swift_lock::exact_dependencies("Package.swift", &manifest, &dumped)
            .expect_err("refused")
            .to_string()
    }

    #[test]
    fn a_range_requirement_fails_with_its_manifest_line() {
        let error = refused_dependency(
            "https://github.com/example/multi",
            &serde_json::json!({"range": [{"lowerBound": "1.0.0", "upperBound": "2.0.0"}]}),
        );
        assert!(
            error.contains("Package.swift:7: https://github.com/example/multi is not an exact"),
            "{error}"
        );
    }

    #[test]
    fn a_dependency_outside_github_fails_with_its_manifest_line() {
        let error = refused_dependency(
            "https://gitlab.com/example/multi",
            &serde_json::json!({"exact": ["1.0.0"]}),
        );
        assert!(
            error
                .contains("Package.swift:7: https://gitlab.com/example/multi is not on github.com"),
            "{error}"
        );
    }

    #[test]
    fn an_unchanged_pin_is_kept_without_a_download() {
        let dir = set("https://github.com/example/multi");
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let locked = fs::read(dx_testing::env_file("GOLDEN")).expect("golden");
        fs::write(dir.path().join(hub.lock.as_deref().expect("lock")), locked).expect("lock");
        fs::write(dir.path().join(&hub.manifest), format!("{MANIFEST}\n")).expect("manifest");
        let archives = Archives::new(Vec::new());
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.urls.borrow().as_slice(), Vec::<String>::new());
    }

    #[test]
    fn a_pin_outside_github_fails() {
        let dir = set("https://gitlab.com/example/multi");
        let error = lock(dir.path(), &Archives::new(Vec::new())).expect_err("refused");
        assert!(
            error.to_string().contains("only github.com is supported"),
            "{error}"
        );
    }

    #[test]
    fn a_state_file_that_cannot_be_read_exactly_is_refused_with_its_line() {
        let good = state("https://github.com/example/multi");
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let name = hub.state.as_deref().expect("state");
        for (from, to, message, line) in [
            (
                "\"version\" : 3",
                "\"version\" : 1",
                "unsupported lock version 1",
                13,
            ),
            ("\"pins\"", "\"pin\"", "unknown field `pin`", 2),
            (
                "      \"kind\" : \"remoteSourceControl\",\n",
                "",
                "missing field `kind`",
                10,
            ),
        ] {
            let dir = set("https://github.com/example/multi");
            fs::write(dir.path().join(name), good.replacen(from, to, 1)).expect("state");
            let error = lock(dir.path(), &Archives::new(Vec::new()))
                .expect_err(message)
                .to_string();
            assert!(error.contains(&format!("{name}: {message}")), "{error}");
            assert!(error.contains(&format!("on line {line}")), "{error}");
        }
    }

    #[test]
    fn a_registry_pin_fails() {
        let dir = set("https://github.com/example/multi");
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let registry = state("").replace("remoteSourceControl", "registry");
        fs::write(
            dir.path().join(hub.state.as_deref().expect("state")),
            registry,
        )
        .expect("state");
        let error = lock(dir.path(), &Archives::new(Vec::new())).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("pin multi is from a registry; only github.com is supported"),
            "{error}"
        );
    }

    #[test]
    fn a_pinned_package_with_dependencies_is_fetched_once_and_refused() {
        let manifest = MANIFEST.replace("name: \"app\"", "name: \"multi\"");
        let mut writer = dx_archive::TarWriter::new();
        writer
            .add_file(
                &format!("multi-{REVISION}/Package.swift"),
                manifest.as_bytes(),
                0o644,
            )
            .expect("entry");
        let bytes = writer.finish().expect("tar.gz");
        let dir = set("https://github.com/example/multi");
        let archives = Archives::new(bytes);
        let error = lock(dir.path(), &archives).expect_err("refused");
        assert_eq!(archives.urls.borrow().as_slice(), [archive_url()]);
        assert!(
            error.to_string().contains("declares dependencies"),
            "{error}"
        );
    }

    #[test]
    fn the_language_mode_is_the_newest_declared_one_else_that_of_the_tools_version() {
        for (tools, declared, mode) in [
            ("5.9.0", serde_json::Value::Null, "5"),
            ("6.1.0", serde_json::Value::Null, "6"),
            ("6.0.0", serde_json::json!(["5"]), "5"),
            ("5.9.0", serde_json::json!(["5", "6"]), "6"),
        ] {
            let dumped = serde_json::json!({
                "swiftLanguageVersions": declared,
                "toolsVersion": {"_version": tools},
            });
            assert_eq!(swift_lock::package_language_mode(&dumped), mode, "{dumped}");
        }
    }

    fn described(products: &str, targets: &str) -> serde_json::Value {
        serde_json::from_str(&format!(
            "{{\"products\": {products}, \"targets\": {targets}}}"
        ))
        .expect("json")
    }

    #[test]
    fn a_product_with_a_c_target_and_two_targets_is_kept() {
        let value = described(
            r#"[{"name": "Both", "targets": ["Swifty", "Native"], "type": {"library": ["automatic"]}}]"#,
            r#"[{"name": "Swifty", "module_type": "SwiftTarget", "type": "library", "target_dependencies": ["Native"]},
            {"name": "Native", "module_type": "ClangTarget", "type": "library", "target_dependencies": []}]"#,
        );
        let (products, targets) =
            swift_lock::library_targets(&value, &BTreeSet::default()).expect("targets");
        assert_eq!(products["Both"], ["Swifty", "Native"]);
        assert_eq!(targets.keys().collect::<Vec<_>>(), ["Native", "Swifty"]);
    }

    #[test]
    fn a_product_depending_on_a_macro_target_is_skipped() {
        let value = described(
            r#"[{"name": "Lib", "targets": ["Lib"], "type": {"library": ["automatic"]}},
            {"name": "Ok", "targets": ["Fine"], "type": {"library": ["automatic"]}}]"#,
            r#"[{"name": "Lib", "module_type": "SwiftTarget", "type": "library", "target_dependencies": ["Macros"]},
            {"name": "Fine", "module_type": "SwiftTarget", "type": "library", "target_dependencies": []},
            {"name": "Macros", "module_type": "SwiftTarget", "type": "macro", "target_dependencies": []}]"#,
        );
        let (products, targets) =
            swift_lock::library_targets(&value, &BTreeSet::default()).expect("targets");
        assert_eq!(products.keys().collect::<Vec<_>>(), ["Ok"]);
        assert_eq!(targets.keys().collect::<Vec<_>>(), ["Fine"]);
    }

    #[test]
    fn a_product_depending_on_a_plugin_target_is_skipped() {
        let value = described(
            r#"[{"name": "Lib", "targets": ["Lib"], "type": {"library": ["automatic"]}}]"#,
            r#"[{"name": "Lib", "module_type": "SwiftTarget", "type": "library", "target_dependencies": ["Gen"]},
            {"name": "Gen", "module_type": "PluginTarget", "type": "plugin", "target_dependencies": []}]"#,
        );
        let (products, _) =
            swift_lock::library_targets(&value, &BTreeSet::default()).expect("targets");
        assert!(products.is_empty());
    }

    #[test]
    fn a_product_with_an_unsupported_target_is_skipped() {
        let value = described(
            r#"[{"name": "Lib", "targets": ["Lib"], "type": {"library": ["automatic"]}}]"#,
            r#"[{"name": "Lib", "module_type": "SwiftTarget", "type": "library", "target_dependencies": []}]"#,
        );
        let unsupported = std::iter::once("Lib".to_owned()).collect();
        let (products, _) = swift_lock::library_targets(&value, &unsupported).expect("targets");
        assert!(products.is_empty());
    }
}
