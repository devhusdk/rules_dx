#[cfg(test)]
mod tests {
    use core::cell::RefCell;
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

    const REFS: &str = "https://github.com/example/multi/info/refs?service=git-upload-pack";
    const OTHER: &str = "2222222222222222222222222222222222222222";

    fn advertised(references: &[(&str, &str)]) -> Vec<u8> {
        let mut out = b"001e# service=git-upload-pack\n0000".to_vec();
        for (sha, name) in references {
            let line = format!("{sha} {name}\n");
            out.extend(format!("{:04x}{line}", line.len() + 4).into_bytes());
        }
        out.extend(b"0000");
        out
    }

    struct Archives {
        archive: Vec<u8>,
        refs: Vec<u8>,
        urls: RefCell<Vec<String>>,
    }

    impl Archives {
        fn new(archive: Vec<u8>) -> Self {
            Self {
                archive,
                refs: advertised(&[(REVISION, "refs/tags/1.0.0")]),
                urls: RefCell::default(),
            }
        }
    }

    impl Download for Archives {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.urls.borrow_mut().push(url.to_owned());
            if url == REFS {
                return Ok(self.refs.clone());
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
            [REFS.to_owned(), archive_url()]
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

    #[test]
    fn a_version_is_found_at_each_kind_of_tag() {
        let cases: [&[(&str, &str)]; 3] = [
            &[(REVISION, "refs/tags/v1.0.0")],
            &[(OTHER, "refs/tags/1.0.0"), (REVISION, "refs/tags/1.0.0^{}")],
            &[(OTHER, "refs/tags/v1.0.0"), (REVISION, "refs/tags/1.0.0")],
        ];
        for references in cases {
            let dir = bare(MANIFEST);
            let mut archives =
                Archives::new(fs::read(dx_testing::env_file("ARCHIVE")).expect("archive"));
            archives.refs = advertised(references);
            assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
            let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
            let state = fs::read_to_string(dir.path().join(hub.state.as_deref().expect("state")))
                .expect("state");
            assert_eq!(state, self::state("https://github.com/example/multi"));
        }
    }

    #[test]
    fn a_version_with_no_tag_names_the_manifest_line_and_the_version() {
        let dir = bare(MANIFEST);
        let mut archives = Archives::new(Vec::new());
        archives.refs = advertised(&[(REVISION, "refs/tags/2.0.0")]);
        let error = lock(dir.path(), &archives).expect_err("no tag").to_string();
        assert!(error.contains("Package.swift:7: "), "{error}");
        assert!(error.contains("no tag 1.0.0 or v1.0.0"), "{error}");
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

    fn lock_with_state(requirement: &str, pins: &str) -> (Result<Outcome, Error>, String) {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let dir = set("https://github.com/example/multi");
        let state = dir.path().join(hub.state.as_deref().expect("state"));
        fs::write(&state, pins).expect("state");
        fs::write(
            dir.path().join(&hub.manifest),
            MANIFEST.replace("exact: \"1.0.0\"", requirement),
        )
        .expect("manifest");
        let archives = Archives::new(fs::read(dx_testing::env_file("ARCHIVE")).expect("archive"));
        let outcome = lock(dir.path(), &archives);
        (outcome, fs::read_to_string(&state).expect("state"))
    }

    #[test]
    fn an_exact_requirement_that_the_state_does_not_meet_is_resolved_again() {
        let good = state("https://github.com/example/multi");
        for stale in [
            good.replace("1.0.0", "1.1.0"),
            "{\n  \"pins\" : [],\n  \"version\" : 3\n}\n".to_owned(),
        ] {
            let (outcome, written) = lock_with_state("exact: \"1.0.0\"", &stale);
            assert_eq!(outcome, Ok(Outcome::Written));
            assert_eq!(written, good);
        }
    }

    #[test]
    fn a_state_inside_the_requirement_is_kept() {
        let good = state("https://github.com/example/multi");
        let on_main = good.replace("\"version\" : \"1.0.0\"", "\"branch\" : \"main\"");
        for (requirement, pins) in [
            ("from: \"1.0.0\"".to_owned(), &good),
            ("\"0.9.0\"..<\"1.0.1\"".to_owned(), &good),
            (format!("revision: \"{REVISION}\""), &good),
            ("branch: \"main\"".to_owned(), &on_main),
        ] {
            let (outcome, kept) = lock_with_state(&requirement, pins);
            assert_eq!(outcome, Ok(Outcome::Written), "{requirement}");
            assert_eq!(&kept, pins, "{requirement}");
        }
    }

    #[test]
    fn a_state_outside_a_requirement_that_is_not_exact_names_the_update_command() {
        let good = state("https://github.com/example/multi");
        for (requirement, problem) in [
            (
                "from: \"1.0.1\"",
                "multi 1.0.0 does not meet the requirement",
            ),
            (
                "\"0.8.0\"..<\"1.0.0\"",
                "multi 1.0.0 does not meet the requirement",
            ),
            (
                "branch: \"main\"",
                "multi 1.0.0 does not meet the requirement",
            ),
            (
                "revision: \"2222222222222222222222222222222222222222\"",
                "multi 1.0.0 does not meet the requirement",
            ),
        ] {
            let (outcome, kept) = lock_with_state(requirement, &good);
            let error = outcome.expect_err(requirement).to_string();
            assert!(error.contains(problem), "{error}");
            assert!(error.contains("run `dx update --apply <set>`"), "{error}");
            assert_eq!(kept, good, "{requirement}");
        }
    }

    #[test]
    fn a_lock_without_a_required_record_is_written_again() {
        let dir = set("https://github.com/example/multi");
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let path = dir.path().join(hub.lock.as_deref().expect("lock"));
        let archives = Archives::new(fs::read(dx_testing::env_file("ARCHIVE")).expect("archive"));
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        let current = fs::read_to_string(&path).expect("lock");
        let mut old: serde_json::Value = serde_json::from_str(&current).expect("json");
        let extra = old["packages"][0]["extra"].as_object_mut().expect("extra");
        for key in [
            "swift_c_standard",
            "swift_cxx_standard",
            "swift_requests",
            "swift_resources",
        ] {
            assert!(extra.remove(key).is_some(), "{key}");
        }
        for manifest in [MANIFEST.to_owned(), format!("{MANIFEST}\n")] {
            fs::write(dir.path().join(&hub.manifest), &manifest).expect("manifest");
            fs::write(&path, old.to_string()).expect("lock");
            assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
            let written: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&path).expect("lock")).expect("json");
            let want: serde_json::Value = serde_json::from_str(&current).expect("json");
            assert_eq!(written["packages"], want["packages"]);
        }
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
                "\"version\" : 4",
                "unsupported lock version 4",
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

    fn lock_with_dependency(
        pins: &str,
    ) -> (
        Result<Outcome, Error>,
        serde_json::Value,
        dx_lock_testing::TempDir,
    ) {
        let mut writer = dx_archive::TarWriter::new();
        for (path, text) in [
            (
                format!("multi-{REVISION}/Package.swift"),
                r#"// swift-tools-version:6.1
import PackageDescription

let package = Package(
    name: "multi",
    products: [.library(name: "Lib", targets: ["Lib"])],
    dependencies: [.package(url: "https://github.com/example/other", from: "1.0.0", traits: ["Quiet"])],
    targets: [
        .target(name: "Lib", dependencies: ["CMapped", "CSystem", .product(name: "Other", package: "other")]),
        .target(name: "CMapped"),
        .systemLibrary(name: "CSystem"),
    ]
)
"#,
            ),
            (
                format!("multi-{REVISION}/Sources/Lib/Lib.swift"),
                "import Other\n",
            ),
            (
                format!("multi-{REVISION}/Sources/CMapped/mapped.c"),
                "int mapped(void) { return 1; }\n",
            ),
            (
                format!("multi-{REVISION}/Sources/CMapped/include/mapped.h"),
                "int mapped(void);\n",
            ),
            (
                format!("multi-{REVISION}/Sources/CMapped/include/module.modulemap"),
                "module CMapped { header \"mapped.h\" export * }\n",
            ),
            (
                format!("multi-{REVISION}/Sources/CSystem/module.modulemap"),
                "module CSystem [system] { header \"system.h\" export * }\n",
            ),
            (
                format!("multi-{REVISION}/Sources/CSystem/system.h"),
                "#include <stdio.h>\n",
            ),
            (
                format!("other-{REVISION}/Package.swift"),
                r#"// swift-tools-version:6.1
import PackageDescription

let package = Package(
    name: "other",
    products: [.library(name: "Other", targets: ["Other"])],
    traits: [.default(enabledTraits: ["Fast"]), "Fast", "Quiet"],
    targets: [.target(name: "Other")]
)
"#,
            ),
            (
                format!("other-{REVISION}/Sources/Other/Other.swift"),
                "public let other = 1\n",
            ),
        ] {
            writer
                .add_file(&path, text.as_bytes(), 0o644)
                .expect("entry");
        }
        let archives = Archives::new(writer.finish().expect("tar.gz"));
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let dir = bare(MANIFEST);
        fs::write(dir.path().join(hub.state.as_deref().expect("state")), pins).expect("state");
        let outcome = lock(dir.path(), &archives);
        let written = fs::read(dir.path().join(hub.lock.as_deref().expect("lock")))
            .map_or(serde_json::Value::Null, |bytes| {
                serde_json::from_slice(&bytes).expect("json")
            });
        (outcome, written, dir)
    }

    #[test]
    fn a_package_that_depends_on_another_is_locked_with_it() {
        let mut pins: serde_json::Value =
            serde_json::from_str(&state("https://github.com/example/multi")).expect("json");
        let mut other = pins["pins"][0].clone();
        other["identity"] = "other".into();
        other["location"] = "https://github.com/example/other".into();
        pins["pins"].as_array_mut().expect("pins").push(other);
        let (outcome, first, dir) = lock_with_dependency(&pins.to_string());
        assert_eq!(outcome, Ok(Outcome::Written));
        let multi = &first["packages"][0];
        assert_eq!(multi["deps"], serde_json::json!(["other"]));
        let targets = &multi["extra"]["swift_targets"];
        assert_eq!(
            targets["Lib"]["product_deps"],
            serde_json::json!(["other:Other"])
        );
        assert_eq!(
            [
                (
                    &targets["CMapped"]["kind"],
                    &targets["CMapped"]["module_map"]
                ),
                (
                    &targets["CSystem"]["kind"],
                    &targets["CSystem"]["module_map"]
                ),
            ],
            [
                (
                    &"clang".into(),
                    &"Sources/CMapped/include/module.modulemap".into()
                ),
                (&"system".into(), &"Sources/CSystem/module.modulemap".into()),
            ]
        );
        let locked_other = &first["packages"][1];
        assert_eq!(locked_other["name"], "other");
        assert_eq!(
            locked_other["extra"]["swift_traits"],
            serde_json::json!(["Quiet"])
        );
        assert_eq!(
            locked_other["extra"]["swift_targets"]["Other"]["defines"],
            serde_json::json!(["Quiet"])
        );
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        fs::write(dir.path().join(&hub.manifest), format!("{MANIFEST}\n")).expect("manifest");
        let archives = Archives::new(Vec::new());
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.urls.borrow().as_slice(), Vec::<String>::new());
        let second: serde_json::Value = serde_json::from_slice(
            &fs::read(dir.path().join(hub.lock.as_deref().expect("lock"))).expect("lock"),
        )
        .expect("json");
        assert_eq!(second["packages"], first["packages"]);
    }

    #[test]
    fn a_package_whose_dependency_has_no_pin_names_the_update_command() {
        let (outcome, _, _) = lock_with_dependency(&state("https://github.com/example/multi"));
        let error = outcome.expect_err("no pin").to_string();
        assert!(
            error.contains("pin multi: product Other is in no pin that builds"),
            "{error}"
        );
        assert!(error.contains("`dx update --apply <set>`"), "{error}");
    }

    #[test]
    fn unsafe_flags_are_recorded_for_the_tool_they_name_without_failing_on_warnings() {
        let unsafe_flags = |tool: &str, flags: &[&str]| serde_json::json!({"tool": tool, "kind": {"unsafeFlags": {"_0": flags}}});
        for (module_type, tool, expected) in [
            (
                "SwiftTarget",
                "swift",
                serde_json::json!({
                    "copts": ["-Xfrontend", "-require-explicit-sendable"],
                    "defines": ["Fast", "Inline"],
                    "language_mode": "6",
                    "linkopts": ["-Xlinker", "-one", "-Xlinker", "-two"],
                }),
            ),
            (
                "ClangTarget",
                "c",
                serde_json::json!({
                    "copts": ["-Xfrontend", "-require-explicit-sendable"],
                    "include": "Sources/Lib/include",
                    "kind": "clang",
                    "linkopts": ["-Xlinker", "-one", "-Xlinker", "-two"],
                }),
            ),
        ] {
            let settings = settings_of(
                module_type,
                &serde_json::json!([
                    unsafe_flags(
                        tool,
                        &[
                            "-Xfrontend",
                            "-require-explicit-sendable",
                            "-warnings-as-errors"
                        ]
                    ),
                    unsafe_flags("linker", &["-Xlinker", "-one", "-Xlinker", "-two"]),
                ]),
            );
            assert_eq!(settings.expect("settings"), expected, "{module_type}");
        }
    }

    #[test]
    fn the_language_mode_is_the_newest_declared_one_else_that_of_the_tools_version() {
        for (tools, declared, mode) in [
            ("5.9.0", serde_json::Value::Null, "5"),
            ("6.1.0", serde_json::Value::Null, "6"),
            ("6.0.0", serde_json::json!(["5"]), "5"),
            ("5.9.0", serde_json::json!(["5", "6"]), "6"),
            ("4.0.0", serde_json::Value::Null, "4"),
            ("4.2.0", serde_json::Value::Null, "4.2"),
            ("5.0.0", serde_json::json!(["3", "4", "4.2"]), "4.2"),
        ] {
            let dumped = serde_json::json!({
                "swiftLanguageVersions": declared,
                "toolsVersion": {"_version": tools},
            });
            assert_eq!(
                swift_lock::package_language_mode(&dumped).expect("mode"),
                mode,
                "{dumped}"
            );
        }
    }

    #[test]
    fn a_package_with_only_unsupported_language_modes_is_refused() {
        let error = swift_lock::package_language_mode(&serde_json::json!({
            "swiftLanguageVersions": ["3"],
            "toolsVersion": {"_version": "5.0.0"},
        }))
        .expect_err("mode 3");
        assert_eq!(
            error,
            "declares the Swift language modes 3; supported are 4, 4.2, 5, 6"
        );
    }

    fn settings_of(
        module_type: &str,
        settings: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let dumped = serde_json::json!({
            "targets": [
                {"name": "Lib", "settings": settings},
                {"name": "LibTests", "settings": [
                    {"tool": "swift", "kind": {"unsafeFlags": {"_0": ["-Ounchecked"]}}},
                ]},
            ],
            "toolsVersion": {"_version": "6.0.0"},
            "traits": [
                {"name": "default", "enabledTraits": ["Fast"]},
                {"name": "Fast", "enabledTraits": ["Inline"]},
                {"name": "Inline", "enabledTraits": []},
                {"name": "Slow", "enabledTraits": []},
            ],
        });
        let targets = std::iter::once((
            "Lib".to_owned(),
            serde_json::json!({"module_type": module_type, "path": "Sources/Lib"}),
        ))
        .collect();
        let traits = swift_lock::TraitManifest::read(&dumped)?.enabled(None)?;
        swift_lock::target_settings(&dumped, &targets, &traits)
            .map(|all| serde_json::Value::Object(all["Lib"].clone()))
    }

    #[test]
    fn a_setting_that_applies_everywhere_is_recorded_once() {
        let settings = settings_of(
            "SwiftTarget",
            &serde_json::json!([
                {"tool": "swift", "kind": {"defaultIsolation": {"_0": "MainActor"}}},
                {"tool": "swift", "kind": {"interoperabilityMode": {"_0": "Cxx"}}},
                {"tool": "swift", "kind": {"strictMemorySafety": {}}},
                {"tool": "swift", "kind": {"swiftLanguageMode": {"_0": "4.2"}}},
                {"tool": "swift", "kind": {"define": {"_0": "INLINE"}}, "condition": {"platformNames": [], "traits": ["Inline"]}},
                {"tool": "swift", "kind": {"define": {"_0": "SLOW"}}, "condition": {"platformNames": [], "traits": ["Slow"]}},
            ]),
        );
        assert_eq!(
            settings.expect("settings"),
            serde_json::json!({
                "copts": [
                    "-cxx-interoperability-mode=default",
                    "-default-isolation",
                    "MainActor",
                    "-strict-memory-safety",
                ],
                "defines": ["Fast", "INLINE", "Inline"],
                "language_mode": "4.2",
            })
        );
    }

    #[test]
    fn a_conditional_setting_is_recorded_for_each_platform_and_configuration() {
        let settings = settings_of(
            "SwiftTarget",
            &serde_json::json!([
                {"tool": "swift", "kind": {"enableExperimentalFeature": {"_0": "Extern"}}, "condition": {"platformNames": ["linux", "windows"]}},
                {"tool": "swift", "kind": {"define": {"_0": "CHECKS"}}, "condition": {"platformNames": [], "config": "debug"}},
            ]),
        )
        .expect("settings");
        assert_eq!(
            settings,
            serde_json::json!({"variants": {
                "ios_debug": {"defines": ["CHECKS", "Fast", "Inline"], "language_mode": "6"},
                "ios_release": {"defines": ["Fast", "Inline"], "language_mode": "6"},
                "linux_debug": {"defines": ["CHECKS", "Fast", "Inline"], "experimental_features": ["Extern"], "language_mode": "6"},
                "linux_release": {"defines": ["Fast", "Inline"], "experimental_features": ["Extern"], "language_mode": "6"},
                "macos_debug": {"defines": ["CHECKS", "Fast", "Inline"], "language_mode": "6"},
                "macos_release": {"defines": ["Fast", "Inline"], "language_mode": "6"},
                "windows_debug": {"defines": ["CHECKS", "Fast", "Inline"], "experimental_features": ["Extern"], "language_mode": "6"},
                "windows_release": {"defines": ["Fast", "Inline"], "experimental_features": ["Extern"], "language_mode": "6"},
            }})
        );
    }

    #[test]
    fn a_conditional_c_setting_keeps_the_target() {
        let settings = settings_of(
            "ClangTarget",
            &serde_json::json!([
                {"tool": "c", "kind": {"headerSearchPath": {"_0": "win"}}, "condition": {"platformNames": ["windows"]}},
                {"tool": "swift", "kind": {"define": {"_0": "SWIFT_ONLY"}}},
            ]),
        )
        .expect("settings");
        assert_eq!(settings["include"], "Sources/Lib/include");
        assert_eq!(
            settings["variants"]["windows_debug"],
            serde_json::json!({"header_paths": ["Sources/Lib/win"]})
        );
        assert_eq!(settings["variants"]["linux_debug"], serde_json::json!({}));
    }

    #[test]
    fn the_last_repeated_language_mode_and_isolation_win() {
        let settings = settings_of(
            "SwiftTarget",
            &serde_json::json!([
                {"tool": "swift", "kind": {"swiftLanguageMode": {"_0": "6"}}},
                {"tool": "swift", "kind": {"defaultIsolation": {"_0": "MainActor"}}},
                {"tool": "swift", "kind": {"swiftLanguageMode": {"_0": "5"}}},
                {"tool": "swift", "kind": {"defaultIsolation": {"_0": "nonisolated"}}},
            ]),
        )
        .expect("settings");
        assert_eq!(settings["language_mode"], "5");
        assert_eq!(
            settings["copts"],
            serde_json::json!(["-default-isolation", "nonisolated"])
        );
    }

    #[test]
    fn linked_libraries_and_frameworks_are_recorded_for_each_platform() {
        for module_type in ["SwiftTarget", "ClangTarget"] {
            let settings = settings_of(
                module_type,
                &serde_json::json!([
                    {"tool": "linker", "kind": {"linkedLibrary": {"_0": "z"}}},
                    {"tool": "linker", "kind": {"linkedLibrary": {"_0": "z"}}, "condition": {"platformNames": ["linux"]}},
                    {"tool": "linker", "kind": {"linkedLibrary": {"_0": "Bcrypt.lib"}}, "condition": {"platformNames": ["windows"]}},
                    {"tool": "linker", "kind": {"linkedFramework": {"_0": "Metal"}}},
                    {"tool": "linker", "kind": {"linkedFramework": {"_0": "AppKit"}}, "condition": {"platformNames": ["macos"]}},
                ]),
            )
            .expect("settings");
            for (variant, linkopts) in [
                ("ios_debug", vec!["-lz", "-Wl,-framework,Metal"]),
                ("linux_release", vec!["-lz"]),
                (
                    "macos_debug",
                    vec!["-lz", "-Wl,-framework,Metal", "-Wl,-framework,AppKit"],
                ),
                (
                    "windows_release",
                    vec!["-DEFAULTLIB:z.lib", "-DEFAULTLIB:Bcrypt.lib"],
                ),
            ] {
                assert_eq!(
                    settings["variants"][variant]["linkopts"],
                    serde_json::json!(linkopts),
                    "{module_type} {variant}"
                );
            }
        }
    }

    const TRAITS_MANIFEST: &str = "// swift-tools-version: 6.1
import PackageDescription

let package = Package(
    name: \"multi\",
    products: [.library(name: \"Multi\", targets: [\"Multi\"])],
    traits: [.default(enabledTraits: [\"Fast\"]), \"Fast\", \"Quiet\"],
    targets: [
        .target(
            name: \"Multi\",
            dependencies: [.target(name: \"Silent\", condition: .when(traits: [\"Quiet\"]))],
            swiftSettings: [.define(\"NO_LOG\", .when(traits: [\"Quiet\"]))]
        ),
        .target(name: \"Silent\"),
    ]
)
";

    fn traits_archive() -> Vec<u8> {
        let mut writer = dx_archive::TarWriter::new();
        for (name, text) in [
            ("Package.swift", TRAITS_MANIFEST),
            ("Sources/Multi/Multi.swift", "public let multi = 1\n"),
            ("Sources/Silent/Silent.swift", "public let silent = 1\n"),
        ] {
            writer
                .add_file(&format!("multi-{REVISION}/{name}"), text.as_bytes(), 0o644)
                .expect("entry");
        }
        writer.finish().expect("tar.gz")
    }

    const C_PATHS_MANIFEST: &str = "// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: \"multi\",
    products: [.library(name: \"Multi\", targets: [\"Root\", \"Flat\", \"Sibling\"])],
    targets: [
        .target(
            name: \"Root\", path: \".\", sources: [\"src/root.c\"], publicHeadersPath: \"api\",
            cSettings: [.headerSearchPath(\"src\"), .headerSearchPath(\".\")]),
        .target(
            name: \"Flat\", path: \"flat\", publicHeadersPath: \"./\",
            cSettings: [.headerSearchPath(\".\")]),
        .target(name: \"Sibling\", cSettings: [.headerSearchPath(\"../Shared\")]),
    ]
)
";

    #[test]
    fn the_paths_of_a_c_target_have_no_dot_segments() {
        let mut writer = dx_archive::TarWriter::new();
        for (name, text) in [
            ("Package.swift", C_PATHS_MANIFEST),
            ("api/root.h", ""),
            ("src/root.c", "int root(void) { return 1; }\n"),
            ("flat/flat.h", ""),
            ("flat/flat.c", "int flat(void) { return 1; }\n"),
            ("Sources/Shared/shared.h", ""),
            ("Sources/Sibling/include/sibling.h", ""),
            (
                "Sources/Sibling/sibling.c",
                "int sibling(void) { return 1; }\n",
            ),
        ] {
            writer
                .add_file(&format!("multi-{REVISION}/{name}"), text.as_bytes(), 0o644)
                .expect("entry");
        }
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let dir = set("https://github.com/example/multi");
        let archives = Archives::new(writer.finish().expect("tar.gz"));
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        let text =
            fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let locked: serde_json::Value = serde_json::from_str(&text).expect("json");
        for (name, path, include, header_paths, srcs) in [
            (
                "Root",
                ".",
                "api",
                serde_json::json!(["src", "."]),
                "src/root.c",
            ),
            (
                "Flat",
                "flat",
                "flat",
                serde_json::json!(["flat"]),
                "flat/flat.c",
            ),
            (
                "Sibling",
                "Sources/Sibling",
                "Sources/Sibling/include",
                serde_json::json!(["Sources/Shared"]),
                "Sources/Sibling/sibling.c",
            ),
        ] {
            let target = &locked["packages"][0]["extra"]["swift_targets"][name];
            assert_eq!(target["path"], path, "{name}");
            assert_eq!(target["include"], include, "{name}");
            assert_eq!(target["header_paths"], header_paths, "{name}");
            assert_eq!(target["srcs"], serde_json::json!([srcs]), "{name}");
        }
    }

    fn manifest_with_traits(traits: &str) -> String {
        MANIFEST.replace("6.0", "6.1").replace(
            "exact: \"1.0.0\"",
            &format!("exact: \"1.0.0\", traits: [{traits}]"),
        )
    }

    #[test]
    fn the_traits_a_dependency_asks_for_replace_the_defaults() {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let dir = set("https://github.com/example/multi");
        for (traits, recorded, defines, deps) in [
            (
                "\"Quiet\"",
                serde_json::json!(["Quiet"]),
                serde_json::json!(["NO_LOG", "Quiet"]),
                serde_json::json!(["Silent"]),
            ),
            (
                "",
                serde_json::json!([]),
                serde_json::Value::Null,
                serde_json::json!([]),
            ),
            (
                ".defaults, \"Quiet\"",
                serde_json::json!(["Quiet", "default"]),
                serde_json::json!(["Fast", "NO_LOG", "Quiet"]),
                serde_json::json!(["Silent"]),
            ),
            (
                ".defaults",
                serde_json::Value::Null,
                serde_json::json!(["Fast"]),
                serde_json::json!([]),
            ),
        ] {
            fs::write(dir.path().join(&hub.manifest), manifest_with_traits(traits))
                .expect("manifest");
            let archives = Archives::new(traits_archive());
            assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
            let text = fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock")))
                .expect("lock");
            let locked: serde_json::Value = serde_json::from_str(&text).expect("json");
            let extra = &locked["packages"][0]["extra"];
            assert_eq!(extra["swift_traits"], recorded, "{traits}");
            let target = &extra["swift_targets"]["Multi"];
            assert_eq!(target["defines"], defines, "{traits}");
            assert_eq!(target["deps"], deps, "{traits}");
        }
    }

    #[test]
    fn a_trait_the_package_does_not_have_is_refused() {
        let hub = dx_families::hub("swiftpm").expect("swiftpm is registered");
        let dir = set("https://github.com/example/multi");
        fs::write(
            dir.path().join(&hub.manifest),
            manifest_with_traits("\"Loud\""),
        )
        .expect("manifest");
        let error = lock(dir.path(), &Archives::new(traits_archive())).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("pin multi: has no trait Loud; it declares Fast, Quiet, default"),
            "{error}"
        );
    }

    #[test]
    fn a_conditional_trait_follows_the_traits_of_the_manifest() {
        let dumped = serde_json::json!({
            "dependencies": [{"sourceControl": [{"identity": "log", "traits": [
                {"name": "Quiet", "condition": {"traits": ["Fast"]}},
                {"name": "Loud", "condition": {"traits": ["Slow"]}},
            ]}]}],
            "traits": [
                {"name": "default", "enabledTraits": ["Fast"]},
                {"name": "Fast", "enabledTraits": []},
                {"name": "Slow", "enabledTraits": []},
            ],
        });
        let root = swift_lock::TraitManifest::read(&dumped).expect("traits");
        let requested = swift_lock::requested_traits(&root, &std::collections::BTreeMap::new());
        assert_eq!(
            serde_json::json!(requested),
            serde_json::json!({"log": ["Quiet"]})
        );
    }

    fn trait_manifest(value: &serde_json::Value) -> swift_lock::TraitManifest {
        swift_lock::TraitManifest::read(value).expect("traits")
    }

    fn asks(identity: &str, traits: &serde_json::Value) -> serde_json::Value {
        serde_json::json!({"sourceControl": [{"identity": identity, "traits": traits}]})
    }

    #[test]
    fn a_package_gets_the_traits_that_every_package_asks_for() {
        let default = serde_json::json!([{"name": "default"}]);
        let quiet = serde_json::json!([{"name": "Quiet"}]);
        let quiet_when_fast =
            serde_json::json!([{"name": "Quiet", "condition": {"traits": ["Fast"]}}]);
        let fast = serde_json::json!([{"name": "Fast"}]);
        let declared = serde_json::json!([
            {"name": "default", "enabledTraits": []},
            {"name": "Fast", "enabledTraits": []},
        ]);
        for (name, root, one, two, want) in [
            (
                "only a package asks",
                vec![asks("one", &default)],
                vec![asks("log", &quiet)],
                vec![],
                serde_json::json!({"log": ["Quiet"]}),
            ),
            (
                "the defaults of another package stay on",
                vec![asks("one", &default), asks("two", &default)],
                vec![asks("log", &quiet)],
                vec![asks("log", &default)],
                serde_json::json!({"log": ["Quiet", "default"]}),
            ),
            (
                "the project and a package ask",
                vec![asks("one", &default), asks("log", &fast)],
                vec![asks("log", &quiet)],
                vec![],
                serde_json::json!({"log": ["Fast", "Quiet"]}),
            ),
            (
                "a condition that does not hold",
                vec![asks("one", &default)],
                vec![asks("log", &quiet_when_fast)],
                vec![],
                serde_json::json!({"log": []}),
            ),
            (
                "a condition that a later package turns on",
                vec![asks("one", &default), asks("two", &default)],
                vec![asks("log", &quiet_when_fast)],
                vec![asks("one", &fast)],
                serde_json::json!({"log": ["Quiet"], "one": ["Fast", "default"]}),
            ),
            (
                "a package that nothing depends on",
                vec![asks("log", &default)],
                vec![asks("log", &quiet)],
                vec![],
                serde_json::json!({}),
            ),
        ] {
            let packages = [
                ("log", serde_json::json!({"dependencies": [], "traits": []})),
                (
                    "one",
                    serde_json::json!({"dependencies": one, "traits": declared}),
                ),
                ("two", serde_json::json!({"dependencies": two})),
            ]
            .into_iter()
            .map(|(identity, manifest)| (identity.to_owned(), trait_manifest(&manifest)))
            .collect();
            let root = trait_manifest(&serde_json::json!({"dependencies": root}));
            assert_eq!(
                serde_json::json!(swift_lock::requested_traits(&root, &packages)),
                want,
                "{name}"
            );
        }
    }

    #[test]
    fn traits_cannot_be_turned_off_in_a_package_without_traits() {
        let none = std::collections::BTreeSet::new();
        let error = swift_lock::TraitManifest::read(&serde_json::json!({"traits": []}))
            .expect("traits")
            .enabled(Some(&none))
            .expect_err("refused");
        assert_eq!(
            error,
            "declares no traits, so `traits: []` cannot turn any off"
        );
    }

    #[test]
    fn a_setting_that_cannot_be_recorded_is_refused_with_its_target() {
        for (kind, message) in [
            (
                serde_json::json!({"swiftLanguageMode": {"_0": "7"}}),
                "target Lib uses swiftLanguageMode 7; supported are 4, 4.2, 5, 6",
            ),
            (
                serde_json::json!({"futureSetting": {"_0": "x"}}),
                "target Lib uses the unknown setting futureSetting",
            ),
        ] {
            let error = settings_of(
                "SwiftTarget",
                &serde_json::json!([{"tool": "swift", "kind": kind}]),
            )
            .expect_err("refused");
            assert_eq!(error, message);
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
        let (products, targets) = swift_lock::library_targets(&value).expect("targets");
        assert_eq!(products["Both"], ["Swifty", "Native"]);
        assert_eq!(targets.keys().collect::<Vec<_>>(), ["Native", "Swifty"]);
    }

    #[test]
    fn resources_are_recorded_below_the_package_by_their_rule() {
        let root = Path::new("/pkg");
        let cases = [
            (serde_json::json!({"name": "A"}), Ok(serde_json::json!({}))),
            (
                serde_json::json!({"name": "A", "resources": [
                    {"path": "/pkg/Sources/A/b.txt", "rule": {"process": {}}},
                    {"path": "/pkg/Sources/A/a.txt", "rule": {"process": {"localization": "en"}}},
                    {"path": "/pkg/Sources/A/Kept", "rule": {"copy": {}}},
                ]}),
                Ok(serde_json::json!({
                    "copied_resources": ["Sources/A/Kept"],
                    "resources": ["Sources/A/a.txt", "Sources/A/b.txt"],
                })),
            ),
            (
                serde_json::json!({"name": "A", "resources": [{"path": "/other/a", "rule": {"copy": {}}}]}),
                Err("target A has a resource outside its package: /other/a"),
            ),
            (
                serde_json::json!({"name": "A", "resources": [{"path": "/pkg/a", "rule": {"embed_in_code": {}}}]}),
                Err("target A uses the resource rule embed_in_code"),
            ),
        ];
        for (target, expected) in cases {
            assert_eq!(
                swift_lock::resources(&target, root).map(serde_json::Value::Object),
                expected.map_err(str::to_owned),
            );
        }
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
        let (products, targets) = swift_lock::library_targets(&value).expect("targets");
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
        let (products, _) = swift_lock::library_targets(&value).expect("targets");
        assert!(products.is_empty());
    }

    #[test]
    fn target_paths_described_on_windows_are_recorded_with_slashes() {
        let value = described(
            r#"[{"name": "Lib", "targets": ["Lib"], "type": {"library": ["automatic"]}}]"#,
            r#"[{"name": "Lib", "module_type": "SwiftTarget", "type": "library", "target_dependencies": [],
            "path": "Sources\\Lib", "sources": ["sub\\a.swift"]}]"#,
        );
        let (_, targets) = swift_lock::library_targets(&value).expect("targets");
        assert_eq!(targets["Lib"]["path"], "Sources/Lib");
        assert_eq!(
            targets["Lib"]["sources"],
            serde_json::json!(["sub/a.swift"])
        );
    }
}
