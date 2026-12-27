#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use serde_json::{Value, json};
    use std::fs;
    use std::io;
    use std::path::Path;

    use d_lock::{Dub, archive_url, info_url};
    use dx_archive::ZipWriter;
    use dx_lock::{Download, Error, Lock, Outcome, Spec};
    use dx_lock_testing::NoFetch;

    const SILLY: &str = "https://code.dlang.org/packages/silly/1.1.1.zip";
    const BASE: &str = "https://code.dlang.org/packages/base/0.2.3.zip";

    const MANIFEST: &str = "{\"name\": \"app\", \"dependencies\": {\"silly\": \"~>1.1.0\"}}\n";

    fn info(versions: &[Value]) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(&json!({"versions": versions}))
            .map_err(|error| Error::new(error.to_string()))
    }

    struct Registry(RefCell<Vec<String>>);

    impl Download for Registry {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.borrow_mut().push(url.to_owned());
            match url {
                "https://code.dlang.org/api/packages/silly/info" => info(
                    &["~master", "1.0.0", "1.1.0", "1.1.1", "1.2.0", "2.0.0-rc.1"]
                        .map(|version| json!({"version": version})),
                ),
                "https://code.dlang.org/api/packages/base/info" => info(
                    &["0.1.0", "0.2.0", "0.2.3", "0.3.0"]
                        .map(|version| json!({"version": version})),
                ),
                SILLY => fs::read(dx_testing::env_file("SILLY"))
                    .map_err(|error| Error::new(error.to_string())),
                BASE => fs::read(dx_testing::env_file("BASE"))
                    .map_err(|error| Error::new(error.to_string())),
                other => Err(Error::new(format!("unexpected download of {other}"))),
            }
        }
    }

    const REGISTRY_RECIPE: &str = "registry recipe";

    type Files<'text> = &'text [(&'text str, &'text str)];

    struct Catalog<'text>(&'text [(&'text str, &'text str, Files<'text>)]);

    impl Download for Catalog<'_> {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            let failed = |error: io::Error| Error::new(error.to_string());
            for &(name, version, files) in self.0 {
                if url == archive_url(name, version) {
                    let mut writer = ZipWriter::new();
                    for &(file, text) in files.iter().filter(|file| file.0 != REGISTRY_RECIPE) {
                        writer
                            .add_file(&format!("{name}-{version}/{file}"), text.as_bytes(), 0o644)
                            .map_err(failed)?;
                    }
                    return writer.finish().map_err(failed);
                }
            }
            let versions: Vec<Value> = self
                .0
                .iter()
                .filter(|release| url == info_url(release.0))
                .map(|release| {
                    let mut recipe = release
                        .2
                        .iter()
                        .find(|file| file.0 == REGISTRY_RECIPE)
                        .map_or_else(
                            || json!({}),
                            |file| serde_json::from_str(file.1).expect("recipe"),
                        );
                    recipe["version"] = json!(release.1);
                    recipe
                })
                .collect();
            if versions.is_empty() {
                return Err(Error::new("not found"));
            }
            info(&versions)
        }
    }

    struct OversizedManifest;

    impl Download for OversizedManifest {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url != SILLY {
                return Registry(RefCell::default()).bytes(url);
            }
            let failed = |error: io::Error| Error::new(error.to_string());
            let mut writer = ZipWriter::new();
            writer
                .add_file("silly-1.1.1/dub.json", &vec![b' '; 9 << 20], 0o644)
                .map_err(failed)?;
            writer.finish().map_err(failed)
        }
    }

    fn set(manifest: &str) -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("dub").expect("dub is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, manifest)])
    }

    fn lock(dir: &Path, registry: &dyn Download) -> Result<Outcome, Error> {
        let hub = dx_families::hub("dub").expect("dub is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir, &Dub::new(&spec, registry), &NoFetch)
    }

    #[test]
    fn registry_fixtures_write_the_golden_lock() {
        let dir = set(MANIFEST);
        let registry = Registry(RefCell::default());
        assert_eq!(lock(dir.path(), &registry), Ok(Outcome::Written));
        let hub = dx_families::hub("dub").expect("dub is registered");
        let actual = dir.path().join(hub.lock.as_deref().expect("lock"));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &actual,
            "d/private/tools/lock/testdata/golden.lock.json",
        );
        let state = fs::read_to_string(dir.path().join("dub.selections.json")).expect("state");
        assert_eq!(
            state,
            "{\n\t\"fileVersion\": 1,\n\t\"versions\": {\n\t\t\"base\": \"0.2.3\",\n\t\t\"silly\": \"1.1.1\"\n\t}\n}\n"
        );
    }

    #[test]
    fn unchanged_packages_are_kept_without_a_download() {
        let dir = set(MANIFEST);
        assert_eq!(
            lock(dir.path(), &Registry(RefCell::default())),
            Ok(Outcome::Written)
        );
        fs::write(dir.path().join("dub.json"), format!("{MANIFEST}\n")).expect("manifest");
        let registry = Registry(RefCell::default());
        assert_eq!(lock(dir.path(), &registry), Ok(Outcome::Written));
        assert_eq!(registry.0.borrow().as_slice(), Vec::<String>::new());
    }

    fn locked(dir: &Path) -> Vec<String> {
        let hub = dx_families::hub("dub").expect("dub is registered");
        let text = fs::read_to_string(dir.join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let lock = Lock::from_json(&text).expect("json");
        lock.packages
            .iter()
            .map(|package| format!("{} {}", package.name, package.version))
            .collect()
    }

    #[test]
    fn a_range_picks_the_newest_version_it_allows() {
        const LIB: Files<'_> = &[("dub.json", "{}"), ("source/lib.d", "")];
        let catalog = Catalog(&[
            ("lib", "~master", LIB),
            ("lib", "0.9.0", LIB),
            ("lib", "1.2.0", LIB),
            ("lib", "1.2.9", LIB),
            ("lib", "1.10.0", LIB),
            ("lib", "1.11.0-beta.1", LIB),
            ("lib", "2.0.0-rc.9", LIB),
            ("lib", "2.0.0-rc.10", LIB),
            ("lib", "2.0.0-rc.1", LIB),
            ("lib", "2.0.0", LIB),
            ("lib", "3.0.0-beta.1", LIB),
        ]);
        for (range, want) in [
            ("*", "2.0.0"),
            ("~>1.2.0", "1.2.9"),
            ("~>1.2", "1.10.0"),
            ("~>1", "1.10.0"),
            ("^0.9.0", "0.9.0"),
            ("^1.2.0", "1.10.0"),
            ("1.2.0", "1.2.0"),
            ("==1.2.0", "1.2.0"),
            (">=1.2.0 <1.10.0", "1.2.9"),
            (">= 1.2.0 < 1.10.0", "1.2.9"),
            (">1.2.9 <=1.10.0", "1.10.0"),
            ("<1.2.0", "0.9.0"),
            (">=2.0.0-rc.1 <2.0.0", "2.0.0-rc.10"),
            (">=2.0.0-rc.1 <2.0.0-rc.10", "2.0.0-rc.9"),
            ("~>1.2-rc.1", "1.10.0"),
            (">1.10.0 <2.0.0-rc.1", "1.11.0-beta.1"),
            (">2.0.0", "3.0.0-beta.1"),
        ] {
            let dir = set(&format!("{{\"dependencies\": {{\"lib\": \"{range}\"}}}}"));
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written), "{range}");
            assert_eq!(locked(dir.path()), [format!("lib {want}")], "{range}");
        }
    }

    #[test]
    fn a_selected_version_is_kept_in_either_form() {
        const LIB: Files<'_> = &[("dub.json", "{}"), ("source/lib.d", "")];
        let catalog = Catalog(&[("lib", "1.0.0", LIB), ("lib", "2.0.0", LIB)]);
        for (selected, want) in [
            (r#""1.0.0""#, "lib 1.0.0"),
            (r#"{"version": "1.0.0"}"#, "lib 1.0.0"),
            (r#"{"path": "../lib"}"#, "lib 2.0.0"),
        ] {
            let dir = set(r#"{"name": "app", "dependencies": {"lib": "*"}}"#);
            fs::write(
                dir.path().join("dub.selections.json"),
                format!(r#"{{"fileVersion": 1, "versions": {{"lib": {selected}}}}}"#),
            )
            .expect("state");
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
            assert_eq!(locked(dir.path()), [want], "{selected}");
        }
    }

    #[test]
    fn a_broken_selections_file_is_refused() {
        const LIB: Files<'_> = &[("dub.json", "{}"), ("source/lib.d", "")];
        let catalog = Catalog(&[("lib", "1.0.0", LIB)]);
        for broken in [&b"{\"versions\": {"[..], b"{}", b"\xff"] {
            let dir = set(r#"{"name": "app", "dependencies": {"lib": "*"}}"#);
            fs::write(dir.path().join("dub.selections.json"), broken).expect("state");
            let error = lock(dir.path(), &catalog).expect_err("refused").to_string();
            assert!(error.contains("dub.selections.json: "), "{error}");
        }
    }

    #[test]
    fn a_manifest_that_cannot_be_locked_says_why() {
        for (dependency, want) in [
            (
                "\"lib\": {\"repository\": \"git+https://example.com/lib\", \"version\": \"0123\"}",
                "dub.json: dependency lib is selected by path or repository; only registry versions are supported",
            ),
            ("\"lib\": 1", "dub.json: dependency lib has no version"),
            (
                "\"lib\": \"~master\"",
                "dub.json: dependency lib: \"~master\" is not a supported version range",
            ),
            (
                "\"lib\": \"\"",
                "dub.json: dependency lib: \"\" is not a supported version range",
            ),
            (
                "\"lib\": \">=\"",
                "dub.json: dependency lib: \">=\" is not a supported version range",
            ),
            (
                "\"lib\": \">=1.0.0 <1.0.0\"",
                "no version of lib satisfies >=1.0.0 <1.0.0",
            ),
            (
                "\"lib\": \">=2.0.0\", \"lib:sub\": \"<2.0.0\"",
                "no version of lib satisfies >=2.0.0 and <2.0.0",
            ),
        ] {
            let dir = set(&format!("{{\"dependencies\": {{{dependency}}}}}"));
            let catalog = Catalog(&[("lib", "1.0.0", &[]), ("lib", "2.0.0", &[])]);
            let error = lock(dir.path(), &catalog).expect_err(dependency);
            assert_eq!(error.to_string(), want, "{dependency}");
        }
    }

    #[test]
    fn a_package_that_cannot_be_built_says_why() {
        for (files, want) in [
            (
                &[
                    ("dub.sdl", "dependency \"near\" path=\"near\""),
                    (
                        REGISTRY_RECIPE,
                        "{\"dependencies\": {\"near\": {\"path\": \"near\"}}}",
                    ),
                    ("source/lib.d", ""),
                ][..],
                "package lib 1.0.0: dependency near is selected by path or repository; only registry versions are supported",
            ),
            (
                &[("source/lib.d", "")][..],
                "package lib 1.0.0: has no dub.json",
            ),
            (
                &[
                    ("dub.json", "{\"dependencies\": {\"lib:gone\": \"*\"}}"),
                    ("source/lib.d", ""),
                ][..],
                "package lib.gone 1.0.0: the registry lists no sub-package gone of lib",
            ),
            (
                &[("dub.json", "{\"sourcePaths\": [\"../other\"]}")][..],
                "package lib 1.0.0: ../other is outside the package",
            ),
            (
                &[("dub.json", "{}"), ("lib/lib.d", "")][..],
                "package lib 1.0.0: has no sourcePaths or sourceFiles in dub.json and no source or src directory",
            ),
            (
                &[
                    (
                        "dub.json",
                        "{\"dependencies\": {\"near\": {\"path\": \"near\"}}}",
                    ),
                    ("source/lib.d", ""),
                ][..],
                "package lib 1.0.0: dependency near is selected by path or repository; only registry versions are supported",
            ),
        ] {
            let dir = set("{\"dependencies\": {\"lib\": \"1.0.0\"}}");
            let error = lock(dir.path(), &Catalog(&[("lib", "1.0.0", files)])).expect_err(want);
            assert_eq!(error.to_string(), want);
        }
    }

    #[test]
    fn the_package_layout_follows_its_manifest() {
        for (files, provides, layout) in [
            (
                &[
                    ("dub.json", "{}"),
                    ("source/lib/a.d", ""),
                    ("source/top.d", ""),
                    ("tests/check.d", ""),
                    ("views/page.txt", ""),
                ][..],
                &["lib", "top"][..],
                json!({
                    "imports": ["source"],
                    "srcs": ["source/**/*.d", "source/**/*.di"],
                    "string_imports": ["views"],
                }),
            ),
            (
                &[
                    (
                        "dub.json",
                        "{\"sourcePaths\": [\"code/\"], \"importPaths\": [\"include\", \"code\"], \"stringImportPaths\": [\"text\"]}",
                    ),
                    ("code/one.d", ""),
                    ("include/decl.di", ""),
                    ("source/ignored.d", ""),
                ][..],
                &["one"][..],
                json!({
                    "imports": ["include", "code"],
                    "srcs": ["code/**/*.d", "code/**/*.di"],
                    "string_imports": ["text"],
                }),
            ),
            (
                &[
                    (
                        "dub.json",
                        "{\"sourceFiles\": [\"./only.d\"], \"importPaths\": [\".\"]}",
                    ),
                    ("only.d", ""),
                    ("extra.d", ""),
                ][..],
                &["only"][..],
                json!({"imports": ["."], "srcs": ["only.d"]}),
            ),
            (
                &[
                    ("dub.sdl", "sourcePaths \"code\""),
                    (REGISTRY_RECIPE, "{\"sourcePaths\": [\"code\"]}"),
                    ("code/one.d", ""),
                ][..],
                &["one"][..],
                json!({
                    "imports": ["code"],
                    "srcs": ["code/**/*.d", "code/**/*.di"],
                }),
            ),
        ] {
            let dir = set("{\"dependencies\": {\"lib\": \"1.0.0\"}}");
            let catalog = Catalog(&[("lib", "1.0.0", files)]);
            assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
            let hub = dx_families::hub("dub").expect("dub is registered");
            let text = fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock")))
                .expect("lock");
            let lock = Lock::from_json(&text).expect("json");
            let package = lock.packages.first().expect("package");
            assert_eq!(package.provides, provides);
            assert_eq!(package.extra.get("d_library"), Some(&layout));
        }
    }

    #[test]
    fn a_selected_dub_sdl_package_brings_the_dependencies_of_its_registry_recipe() {
        let catalog = Catalog(&[
            (
                "base",
                "1.0.0",
                &[("dub.json", "{}"), ("source/base.d", "")],
            ),
            (
                "lib",
                "1.0.0",
                &[
                    ("dub.sdl", "dependency \"base\" version=\"~>1.0\""),
                    (REGISTRY_RECIPE, r#"{"dependencies": {"base": "~>1.0"}}"#),
                    ("source/lib.d", ""),
                ],
            ),
        ]);
        let dir = set(r#"{"dependencies": {"lib": "*"}}"#);
        fs::write(
            dir.path().join("dub.selections.json"),
            r#"{"fileVersion": 1, "versions": {"lib": "1.0.0"}}"#,
        )
        .expect("state");
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(locked(dir.path()), ["base 1.0.0", "lib 1.0.0"]);
    }

    #[test]
    fn a_sub_package_is_locked_beside_its_base_package() {
        const RECIPE: &str = r#"{
            "name": "web",
            "dependencies": {"web:text": "*"},
            "subPackages": [
                {"name": "http", "path": "http", "sourcePaths": ["."], "importPaths": ["."],
                 "dependencies": {"web:text": "*", "web": {"path": ".."}, "wire:core": "^1.0.0"}},
                {"name": "text", "path": "text"},
                {"name": "old", "targetType": "none", "dependencies": {"web:text": "*"}}
            ]
        }"#;
        const WIRE: &str = r#"{"subPackages": [{"name": "core", "sourcePaths": ["core/src"]}]}"#;
        let web: Files<'_> = &[
            (
                "dub.json",
                r#"{"dependencies": {"web:text": "*"}, "subPackages": ["./http/"]}"#,
            ),
            (REGISTRY_RECIPE, RECIPE),
            ("source/web.d", ""),
            ("http/http/client.d", ""),
            ("text/source/text.d", ""),
            ("text/views/page.txt", ""),
        ];
        let wire: Files<'_> = &[
            ("dub.json", WIRE),
            (REGISTRY_RECIPE, WIRE),
            ("core/src/wire.d", ""),
        ];
        let catalog = Catalog(&[
            ("web", "1.0.0", web),
            ("wire", "1.4.0", wire),
            ("wire", "2.0.0", wire),
        ]);
        let dir = set(
            r#"{"name": "app", "dependencies": {"web:http": "~>1.0", "web:old": "*", "app:core": "*", ":near": "*", "far": {"path": "../far"}}}"#,
        );
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        let hub = dx_families::hub("dub").expect("dub is registered");
        let text =
            fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let packages = Lock::from_json(&text).expect("json").packages;
        let found: Vec<Value> = packages
            .iter()
            .map(|package| {
                json!([
                    package.name,
                    package.version,
                    package.deps,
                    package.provides,
                    package.extra.get("d_library")
                ])
            })
            .collect();
        assert_eq!(
            found,
            [
                json!(["web", "1.0.0", ["web.text"], ["web"], {
                    "imports": ["source"], "srcs": ["source/**/*.d", "source/**/*.di"],
                }]),
                json!(["web.http", "1.0.0", ["web", "web.text", "wire.core"], ["http"], {
                    "imports": ["http"], "srcs": ["http/**/*.d", "http/**/*.di"],
                }]),
                json!(["web.old", "1.0.0", ["web.text"], [], {"imports": [], "srcs": []}]),
                json!(["web.text", "1.0.0", [], ["text"], {
                    "imports": ["text/source"],
                    "srcs": ["text/source/**/*.d", "text/source/**/*.di"],
                    "string_imports": ["text/views"],
                }]),
                json!(["wire.core", "1.4.0", [], ["wire"], {
                    "imports": ["core/src"], "srcs": ["core/src/**/*.d", "core/src/**/*.di"],
                }]),
            ]
        );
        let selections = fs::read_to_string(dir.path().join("dub.selections.json")).expect("state");
        assert_eq!(
            serde_json::from_str::<Value>(&selections).expect("json")["versions"],
            json!({"web": "1.0.0", "wire": "1.4.0"})
        );
    }

    #[test]
    fn an_optional_dependency_is_left_out() {
        let dir = set(
            "{\"dependencies\": {\"lib\": \"1.0.0\", \"extra\": {\"version\": \"1.0.0\", \"optional\": true}}}",
        );
        let catalog = Catalog(&[("lib", "1.0.0", &[("dub.json", "{}"), ("source/lib.d", "")])]);
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(locked(dir.path()), ["lib 1.0.0"]);
    }

    #[test]
    fn a_kept_package_still_limits_its_dependencies() {
        const BASE_FILES: Files<'_> = &[("dub.json", "{}"), ("source/base.d", "")];
        let catalog = Catalog(&[
            ("base", "1.0.0", BASE_FILES),
            ("base", "2.0.0", BASE_FILES),
            (
                "lib",
                "1.0.0",
                &[
                    ("dub.json", "{\"dependencies\": {\"base\": \"~>1.0\"}}"),
                    ("source/lib.d", ""),
                ],
            ),
        ]);
        let dir = set("{\"dependencies\": {\"lib\": \"1.0.0\"}}");
        assert_eq!(lock(dir.path(), &catalog), Ok(Outcome::Written));
        assert_eq!(locked(dir.path()), ["base 1.0.0", "lib 1.0.0"]);
        fs::write(
            dir.path().join("dub.json"),
            "{\"dependencies\": {\"base\": \">=2.0.0\", \"lib\": \"1.0.0\"}}",
        )
        .expect("manifest");
        let error = lock(dir.path(), &catalog).expect_err("conflict");
        assert_eq!(
            error.to_string(),
            "no version of base satisfies >=2.0.0 and ~>1.0"
        );
    }

    #[test]
    fn requirements_that_never_settle_write_no_lock() {
        let release = |dependencies: &str| format!("{{\"dependencies\": {{{dependencies}}}}}");
        let (needs_c, needs_b) = (release("\"c\": \"*\""), release("\"b\": \"*\""));
        let (old_a, new_a) = (release("\"a\": \"1.0.0\""), release("\"a\": \"2.0.0\""));
        let source = ("source/lib.d", "");
        let catalog = Catalog(&[
            ("a", "1.0.0", &[("dub.json", needs_c.as_str()), source]),
            ("a", "2.0.0", &[("dub.json", needs_b.as_str()), source]),
            ("b", "1.0.0", &[("dub.json", old_a.as_str()), source]),
            ("c", "1.0.0", &[("dub.json", new_a.as_str()), source]),
        ]);
        let dir = set("{\"dependencies\": {\"a\": \"*\"}}");
        let error = lock(dir.path(), &catalog).expect_err("unsettled");
        assert_eq!(
            error.to_string(),
            "the requirements do not settle on one version each"
        );
        assert!(!dir.path().join("dub.selections.json").exists());
    }

    #[test]
    fn an_oversized_archive_member_is_refused() {
        let dir = set(MANIFEST);
        let hub = dx_families::hub("dub").expect("dub is registered");
        let spec = Spec::from(hub);
        let error = dx_lock_testing::lock(
            &spec,
            dir.path(),
            &Dub::new(&spec, &OversizedManifest),
            &NoFetch,
        )
        .expect_err("oversized");
        assert!(error.to_string().contains("size cap"), "{error}");
    }
}
