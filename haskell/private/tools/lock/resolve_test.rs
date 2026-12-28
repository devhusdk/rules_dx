#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::{BTreeMap, BTreeSet};

    use dx_families as _;
    use dx_lock::{Archive, Error, Lock, Package, Resolver as _, SCHEMA};
    use dx_lock_testing::TempDir;
    use haskell_lock::{
        Cabal, Fetched, Freeze, GhcTree, Revisions, boot_versions, bundles_zlib, fetch_packages,
        index_state, locked_ghc, package_confs, packages, pins_follow_ghc, remote_packages,
        remote_tarballs, revisions, shared_index, target_settings,
    };
    use serde_json::{Value, json};
    use std::env;
    use std::env::consts::EXE_SUFFIX;
    use std::fs;
    use std::path::Path;

    const SPLITMIX: &[u8] =
        b"name: splitmix\nversion: 0.1.1\nlibrary\n  exposed-modules: System.Random.SplitMix\n";
    const RANDOM_0: &[u8] = b"name: random\nversion: 1.2.1\n";
    const RANDOM_1: &[u8] = b"name: random\nversion: 1.2.1\nx-revision: 1\nlibrary\n  exposed-modules: System.Random, System.Random.Stateful\n";

    const PROJECT: &str = "packages: https://example.com/a-1.tar.gz\n  ./b\n  https://example.com/c-2.tar.gz\nindex-state: 2026-10-01T00:00:00Z\nsource: https://example.com/d.tar.gz\n";

    fn index() -> Vec<u8> {
        let mut writer = dx_archive_testing::RawTar::new();
        for (path, bytes) in [
            ("splitmix/0.1.1/splitmix.cabal", SPLITMIX),
            ("random/1.2.1/random.cabal", RANDOM_0),
            ("other/1.0/other.cabal", SPLITMIX),
            ("random/1.2.1/random.cabal", RANDOM_1),
        ] {
            writer.add_file(path, bytes).expect("append");
        }
        writer.finish().expect("tar")
    }

    #[test]
    fn a_project_locks_the_cabal_files_of_its_packages() {
        let dir = TempDir::new().expect("dir");
        for file in [
            "one/one.cabal",
            "two/two.cabal",
            "two/notes.txt",
            "libs/a/a.cabal",
            "libs/b/b.cabal",
            "other/other.cabal",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().expect("folder")).expect("folder");
            fs::write(path, "").expect("file");
        }
        let cabal = Cabal::new(
            "cabal".into(),
            "ghc".into(),
            "ghc_version".into(),
            Vec::new(),
        );
        for (project, want) in [
            ("tests: True\n", [].as_slice()),
            ("packages: one\n", &["one/one.cabal"]),
            ("packages: ./two/, gone\n", &["two/two.cabal"]),
            (
                "packages:\n  libs/*/*.cabal\n  libs/a\n  https://example.com/c-1.tar.gz\n",
                &["libs/a/a.cabal", "libs/b/b.cabal"],
            ),
            ("packages: ../one *.cabal\n", &[]),
        ] {
            fs::write(dir.path().join("cabal.project"), project).expect("project");
            assert_eq!(
                cabal.members(dir.path()).expect("members"),
                want,
                "{project}"
            );
        }
    }

    #[track_caller]
    fn assert_refused<T>(case: &str, result: Result<T, Error>, wanted: &str) {
        let error = result.err().map(|error| error.to_string());
        assert!(
            error.as_ref().is_some_and(|text| text.contains(wanted)),
            "{case}: {error:?}"
        );
    }

    const GHC: &str = r#"{"platforms": {
        "linux_x86_64": {"triple": "x86_64-unknown-linux", "packages": {
            "base": {"depends": [], "version": "4.21.3.0"},
            "unix": {"depends": ["base"], "version": "2.8.8.0"}
        }},
        "windows_x86_64": {"triple": "x86_64-unknown-mingw32", "packages": {
            "Win32": {"depends": ["base"], "version": "2.14.2.1"},
            "base": {"depends": [], "version": "4.21.3.0"}
        }}
    }, "version": "9.12.5"}"#;

    const SETTINGS: &str = "[(\"C compiler command\", \"cc\")\n,(\"target platform string\", \"x86_64-unknown-linux\")\n,(\"target word size\", \"8\")\n]\n";

    fn lock_packages(
        plans: &[(&str, Value)],
        found: &Revisions,
        fetched: &Fetched,
    ) -> Vec<Package> {
        packages(
            &plans
                .iter()
                .map(|(cell, plan)| ((*cell).to_owned(), plan.clone()))
                .collect(),
            &BTreeSet::from(["linux_x86_64", "windows_x86_64"]),
            found,
            fetched,
        )
        .expect("packages")
    }

    fn both(plan: &Value) -> [(&'static str, Value); 2] {
        [
            ("linux_x86_64", plan.clone()),
            ("windows_x86_64", plan.clone()),
        ]
    }

    fn plan() -> Value {
        let raw = fs::read_to_string(env::var("PLAN").expect("PLAN")).expect("plan");
        let text = raw
            .replace("SPLITMIX_CABAL", &dx_digest::sha256_hex(SPLITMIX))
            .replace("RANDOM_CABAL", &dx_digest::sha256_hex(RANDOM_1));
        serde_json::from_str(&text).expect("json")
    }

    #[test]
    fn a_plan_and_an_index_give_the_golden_lock() {
        let wanted = [("random", "1.2.1"), ("splitmix", "0.1.1")]
            .into_iter()
            .map(|(name, version)| (name.to_owned(), version.to_owned()))
            .collect();
        let found = revisions(index().as_slice(), &wanted).expect("revisions");
        let lock = Lock {
            ecosystem: "cabal".to_owned(),
            inputs: BTreeMap::new(),
            packages: lock_packages(&both(&plan()), &found, &Fetched::new()),
            schema: SCHEMA,
        };
        assert_eq!(lock.shape_problems(), Vec::<String>::new());
        let golden = fs::read_to_string(env::var("GOLDEN").expect("GOLDEN")).expect("golden");
        assert_eq!(lock.to_bytes(), golden);
    }

    #[test]
    fn a_hackage_package_without_a_revision_fails() {
        let locked = |plan: Value| {
            packages(
                &BTreeMap::from([("linux_x86_64".to_owned(), plan)]),
                &BTreeSet::from(["linux_x86_64"]),
                &Revisions::new(),
                &Fetched::new(),
            )
        };
        assert_refused(
            "no revision",
            locked(plan()),
            "no index entry matches the .cabal of random-1.2.1",
        );
        assert_refused("no plan", locked(json!({})), "no install-plan");
    }

    #[test]
    fn the_index_state_is_the_time_of_the_field() {
        for (text, wanted) in [
            (
                "packages: .\nindex-state: 2026-10-01T00:00:00Z\n",
                Some("2026-10-01T00:00:00Z"),
            ),
            (
                "index-state: hackage.haskell.org 2026-10-01T00:00:00Z\n",
                Some("2026-10-01T00:00:00Z"),
            ),
            (
                "index-state:\n  -- a note\n  , hackage.haskell.org @1790000000\n",
                Some("@1790000000"),
            ),
            ("-- index-state: 2026-10-01T00:00:00Z\n", None),
            ("index-state: HEAD\npackages:\n  2026/app\n", None),
        ] {
            assert_eq!(index_state(text).as_deref(), wanted, "{text}");
        }
    }

    fn configured(name: &str, component: &str, depends: &[&str], tools: &[&str]) -> Value {
        json!({
            "type": "configured", "id": format!("{name}-{component}"),
            "pkg-name": name, "pkg-version": "1", "component-name": component,
            "pkg-src": {"type": "remote-tar", "uri": format!("https://example.com/{name}-1.tar.gz")},
            "pkg-src-sha256": "a".repeat(64), "depends": depends, "exe-depends": tools,
        })
    }

    fn installed(name: &str) -> Value {
        json!({"type": "pre-existing", "id": name, "pkg-name": name, "pkg-version": "1", "depends": []})
    }

    #[test]
    fn what_differs_between_the_platforms_is_kept_per_platform() {
        let linux = json!({"install-plan": [
            installed("base"), installed("unix"),
            configured("term", "lib", &["base", "unix"], &[]),
            configured("gen", "exe:gen", &["base"], &[]),
            configured("top", "lib", &["base", "unix", "term-lib"], &["gen-exe:gen"]),
        ]});
        let windows = json!({"install-plan": [
            installed("base"), installed("Win32"),
            configured("top", "lib", &["base", "Win32"], &[]),
        ]});
        let found = lock_packages(
            &[("linux_x86_64", linux), ("windows_x86_64", windows)],
            &Revisions::new(),
            &Fetched::new(),
        );
        let extra = |name: &str| {
            let package = found.iter().find(|package| package.name == name);
            json!(package.map(|package| &package.extra))
        };
        assert_eq!(
            extra("top"),
            json!({
                "cabal_components": ["lib"],
                "cabal_deps": ["base"],
                "cabal_platform_deps": {"linux_x86_64": ["term", "unix"], "windows_x86_64": ["Win32"]},
                "cabal_platform_tools": {"linux_x86_64": ["gen:gen"]},
            })
        );
        assert_eq!(
            extra("term"),
            json!({
                "cabal_components": ["lib"],
                "cabal_deps": ["base", "unix"],
                "cabal_platforms": ["linux_x86_64"],
            })
        );
        let deps = found
            .iter()
            .map(|package| (package.name.as_str(), package.deps.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            deps,
            [
                ("gen", vec![]),
                ("term", vec![]),
                ("top", vec!["term".to_owned()])
            ]
        );
    }

    #[test]
    fn a_custom_setup_has_its_own_deps() {
        let mut xml = configured("xml", "lib", &[], &[]);
        xml["components"] = json!({
            "exe:fmt": {"depends": ["base"], "exe-depends": ["gen-exe:gen"]},
            "lib": {"depends": ["base", "text-lib"], "exe-depends": []},
            "setup": {"depends": ["base", "doctest-lib"], "exe-depends": []},
            "test:spec": {"depends": ["spec-lib"], "exe-depends": []},
        });
        let entry = xml.as_object_mut().expect("entry");
        for field in ["component-name", "depends", "exe-depends"] {
            drop(entry.remove(field));
        }
        let plan = json!({"install-plan": [
            installed("base"),
            configured("doctest", "lib", &["base"], &[]),
            configured("gen", "exe:gen", &["base"], &[]),
            configured("text", "lib", &["base"], &[]),
            xml,
        ]});
        let found = lock_packages(&both(&plan), &Revisions::new(), &Fetched::new());
        let package = found.iter().find(|package| package.name == "xml");
        assert_eq!(
            json!(package.map(|package| (&package.extra, &package.deps))),
            json!([{
                "cabal_components": ["exe:fmt", "lib"],
                "cabal_deps": ["base", "text"],
                "cabal_setup_deps": ["base", "doctest"],
                "cabal_tools": ["gen:gen"],
            }, ["doctest", "text"]])
        );
    }

    #[test]
    fn a_platform_without_a_plan_is_not_a_platform_of_any_package() {
        let plan =
            json!({"install-plan": [installed("base"), configured("top", "lib", &["base"], &[])]});
        let found = lock_packages(
            &[("linux_x86_64", plan)],
            &Revisions::new(),
            &Fetched::new(),
        );
        let platforms = found
            .first()
            .and_then(|package| package.extra.get("cabal_platforms"));
        assert_eq!(platforms, Some(&json!(["linux_x86_64"])));
    }

    const FREEZE_LINUX: &str = "active-repositories: hackage.haskell.org:merge\nconstraints: any.Zed ==1,\n             any.base ==4.21.3.0,\n             any.split ==0.2.5,\n             split -old +fast,\n             any.text ==2.1.4,\n             text +simd,\n             tool -dev,\n             any.unix ==2.8.8.0\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n";

    const FREEZE_WINDOWS: &str = "active-repositories: hackage.haskell.org:merge\nconstraints: any.Win32 ==2.14.2.1,\n             any.base ==4.21.3.0,\n             any.split ==0.2.5,\n             split -old +fast,\n             any.text ==2.1.4,\n             text -simd,\n             tool -dev\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n";

    #[test]
    fn equal_freezes_merge_to_the_same_file() {
        let mut merged = Freeze::default();
        merged.merge(Freeze::parse(FREEZE_LINUX).expect("freeze"));
        merged.merge(Freeze::parse(FREEZE_LINUX).expect("freeze"));
        assert_eq!(merged.text(), FREEZE_LINUX);
    }

    #[test]
    fn merged_freezes_hold_every_pin_and_the_flags_all_platforms_share() {
        let want = "active-repositories: hackage.haskell.org:merge\nconstraints: any.Win32 ==2.14.2.1,\n             any.Zed ==1,\n             any.base ==4.21.3.0,\n             any.split ==0.2.5,\n             split -old +fast,\n             any.text ==2.1.4,\n             tool -dev,\n             any.unix ==2.8.8.0\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n";
        for order in [
            [FREEZE_LINUX, FREEZE_WINDOWS, FREEZE_LINUX],
            [FREEZE_WINDOWS, FREEZE_LINUX, FREEZE_WINDOWS],
        ] {
            let mut merged = Freeze::default();
            for freeze in order {
                merged.merge(Freeze::parse(freeze).expect("freeze"));
            }
            assert_eq!(merged.text(), want);
        }
    }

    #[test]
    fn the_next_platform_starts_from_versions_without_flags() {
        assert_eq!(
            Freeze::parse(FREEZE_WINDOWS).expect("freeze").pins(),
            "constraints: any.Win32 ==2.14.2.1,\n             any.base ==4.21.3.0,\n             any.split ==0.2.5,\n             any.text ==2.1.4\n"
        );
        assert_eq!(Freeze::default().pins(), "");
    }

    #[test]
    fn the_ghc_file_gives_the_boot_packages_of_each_platform() {
        let found = locked_ghc(GHC).expect("ghc");
        assert_eq!(found.version, "9.12.5");
        let found = found.platforms;
        assert_eq!(
            boot_versions(&found).into_iter().collect::<Vec<_>>(),
            [
                ("Win32".to_owned(), "2.14.2.1".to_owned()),
                ("base".to_owned(), "4.21.3.0".to_owned()),
                ("unix".to_owned(), "2.8.8.0".to_owned()),
            ]
        );
        let windows = found.get("windows_x86_64").expect("windows");
        assert_eq!(
            package_confs(&windows.packages)
                .get("Win32-2.14.2.1")
                .map(String::as_str),
            Some(
                "name: Win32\nversion: 2.14.2.1\nid: Win32-2.14.2.1\nkey: Win32-2.14.2.1\ndepends: base-4.21.3.0\n"
            )
        );
        for malformed in [
            "9.12.5",
            r#"{"platforms": {}}"#,
            r#"{"platforms": {"linux_x86_64": {"packages": {}}}, "version": "9.12.5"}"#,
            r#"{"platforms": {"linux_x86_64": {"packages": {"base": {"depends": []}}, "triple": "x"}}, "version": "9.12.5"}"#,
        ] {
            assert_eq!(locked_ghc(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn the_settings_name_the_target_and_keep_the_rest() {
        assert_eq!(
            target_settings(SETTINGS, "aarch64-apple-darwin"),
            Some(SETTINGS.replace("x86_64-unknown-linux", "aarch64-apple-darwin"))
        );
        assert_eq!(target_settings("[]", "aarch64-apple-darwin"), None);
        let bindist = scratch();
        write_bindist(bindist.path(), "[]");
        let tree = GhcTree::new(
            bindist.path().to_owned(),
            "9.12.5",
            bindist.path().join("tree"),
        )
        .expect("tree");
        let platform = locked_ghc(GHC)
            .expect("ghc")
            .platforms
            .remove("linux_x86_64")
            .expect("cell");
        assert_refused(
            "settings without a target",
            tree.target(&platform),
            "names no target platform string",
        );
    }

    fn write_bindist(bindist: &Path, settings: &str) {
        let ghc = format!("ghc-9.12.5{EXE_SUFFIX}");
        let ghc_pkg = format!("ghc-pkg-9.12.5{EXE_SUFFIX}");
        for (path, text) in [
            (format!("bin/{ghc}"), "ghc"),
            (format!("bin/{ghc_pkg}"), "ghc-pkg"),
            ("lib/llvm-targets".to_owned(), "targets"),
            ("lib/package.conf.d/host-1.conf".to_owned(), "name: host"),
            ("lib/settings".to_owned(), settings),
        ] {
            dx_testing::write(&bindist.join(path), text);
        }
    }

    #[test]
    fn a_ghc_tree_holds_one_platform_at_a_time() {
        let scratch = scratch();
        let bindist = scratch.path().join("bindist");
        write_bindist(&bindist, SETTINGS);
        let root = scratch.path().join("tree");
        let tree = GhcTree::new(bindist, "9.12.5", root.clone()).expect("tree");
        let read = |path: &str| fs::read_to_string(root.join(path)).expect("file");
        assert_eq!(
            fs::read_to_string(tree.bin().join(format!("ghc{EXE_SUFFIX}"))).expect("ghc"),
            "ghc"
        );
        assert_eq!(read("lib/llvm-targets"), "targets");
        for (cell, confs) in [
            ("linux_x86_64", ["base-4.21.3.0.conf", "unix-2.8.8.0.conf"]),
            (
                "windows_x86_64",
                ["Win32-2.14.2.1.conf", "base-4.21.3.0.conf"],
            ),
        ] {
            let platform = locked_ghc(GHC)
                .expect("ghc")
                .platforms
                .remove(cell)
                .expect("cell");
            tree.target(&platform).expect("target");
            assert!(read("lib/settings").contains(&format!("\"{}\"", platform.triple)));
            let mut names = fs::read_dir(root.join("lib/package.conf.d"))
                .expect("database")
                .map(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .into_string()
                        .expect("name")
                })
                .collect::<Vec<_>>();
            names.sort();
            assert_eq!(names, confs);
        }
    }

    #[test]
    fn boot_pins_follow_the_ghc_and_hackage_pins_stay() {
        let freeze = "active-repositories: hackage.haskell.org:merge\nconstraints: any.Cabal-syntax ==3.16.1.0,\n             any.base ==4.20.2.0,\n             base +flag,\n             any.split ==0.2.5,\n             any.text ==2.1.1\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n";
        let installed = [
            ("Cabal-syntax", "3.14.2.0"),
            ("base", "4.21.3.0"),
            ("text", "2.1.4"),
        ]
        .map(|(name, version)| (name.to_owned(), version.to_owned()))
        .into();
        let locked = BTreeSet::from(["Cabal-syntax", "split"]);
        assert_eq!(
            pins_follow_ghc(freeze, &installed, &locked, false).expect("freeze"),
            "active-repositories: hackage.haskell.org:merge\nconstraints: any.Cabal-syntax ==3.16.1.0,\n             any.base ==4.21.3.0,\n             base +flag,\n             any.split ==0.2.5,\n             any.text ==2.1.4\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n"
        );
        assert_eq!(
            pins_follow_ghc(freeze, &BTreeMap::new(), &locked, false).expect("freeze"),
            freeze
        );
        assert_refused(
            "a freeze that ends inside an entry",
            pins_follow_ghc("constraints: any.base ==\n", &installed, &locked, false),
            "on line 1",
        );
    }

    #[test]
    fn the_lock_has_the_flags_that_differ_from_the_defaults() {
        const ZLIB: &[u8] = b"name: zlib\nversion: 1\nflag Bundled-C-Zlib\n  default: False\n  manual: True\nflag non-blocking-ffi\n  default: True\nflag pkg-config\n  manual: False\nflag native {\n  default: false }\nlibrary\n  exposed-modules: Codec.Compression.Zlib\n";
        let flagged = |windows: bool| {
            let mut package = configured("zlib", "lib", &[], &[]);
            package["pkg-src"] = json!({"type": "repo-tar"});
            package["pkg-cabal-sha256"] = json!(dx_digest::sha256_hex(ZLIB));
            package["flags"] = json!({
                "bundled-c-zlib": true, "non-blocking-ffi": true, "pkg-config": false, "native": windows,
            });
            json!({"install-plan": [package]})
        };
        let mut index = dx_archive_testing::RawTar::new();
        index.add_file("zlib/1/zlib.cabal", ZLIB).expect("append");
        let wanted = BTreeSet::from([("zlib".to_owned(), "1".to_owned())]);
        let found = lock_packages(
            &[
                ("linux_x86_64", flagged(false)),
                ("windows_x86_64", flagged(true)),
            ],
            &revisions(index.finish().expect("tar").as_slice(), &wanted).expect("revisions"),
            &Fetched::new(),
        );
        assert_eq!(
            json!([
                found[0].extra.get("cabal_flags"),
                found[0].extra.get("cabal_platform_flags")
            ]),
            json!([["-pkg-config", "bundled-c-zlib"], {"windows_x86_64": ["native"]}])
        );
    }

    #[test]
    fn zlib_is_bundled_unless_the_project_says_otherwise() {
        assert!(bundles_zlib("packages: .\n-- bundled-c-zlib\n"));
        assert!(!bundles_zlib("package zlib\n  flags: -bundled-c-zlib\n"));
        let freeze =
            "constraints: any.zlib ==0.7.1.0,\n             zlib -bundled-c-zlib +pkg-config\n";
        let pins = |bundled| {
            pins_follow_ghc(freeze, &BTreeMap::new(), &BTreeSet::from(["zlib"]), bundled)
                .expect("freeze")
        };
        assert_eq!(pins(false), freeze);
        assert_eq!(pins(true), "constraints: any.zlib ==0.7.1.0\n");
    }

    fn tarball(url: &str) -> Vec<u8> {
        let name = url
            .rsplit('/')
            .next()
            .and_then(|name| name.strip_suffix(".tar.gz"))
            .expect("name");
        let mut writer = dx_archive::TarWriter::new();
        let cabal = format!("homepage: {url}\nlibrary\n  exposed-modules: Fetched\n");
        writer
            .add_file(&format!("{name}/{name}.cabal"), cabal.as_bytes(), 0o644)
            .expect("append");
        writer.finish().expect("tar.gz")
    }

    fn scratch() -> TempDir {
        dx_lock_testing::dir_with(&[])
    }

    #[test]
    fn the_remote_packages_are_the_urls_of_the_packages_field() {
        assert_eq!(
            remote_packages(PROJECT),
            [
                "https://example.com/a-1.tar.gz",
                "https://example.com/c-2.tar.gz"
            ]
        );
        assert_eq!(remote_packages("packages: .\n"), Vec::<String>::new());
    }

    #[test]
    fn fetched_packages_are_local_directories_in_the_project_and_urls_in_the_plan() {
        let scratch = scratch();
        let dir = scratch.path();
        let (project, fetched) =
            fetch_packages(PROJECT, dir, None, &|url| Ok(tarball(url))).expect("fetch");
        let dir_a = dir.join("0").join("a-1");
        let dir_c = dir.join("1").join("c-2");
        assert_eq!(
            project,
            PROJECT
                .replace("https://example.com/a-1.tar.gz", &dir_a.to_string_lossy())
                .replace("https://example.com/c-2.tar.gz", &dir_c.to_string_lossy())
        );
        assert!(dir_a.join("a-1.cabal").exists());
        let mut plan = json!({"install-plan": [
            {"type": "configured", "pkg-name": "a", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": format!("{}/", dir_a.display())}},
            {"type": "configured", "pkg-name": "b", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": "./b"}},
        ]});
        remote_tarballs(&mut plan, &fetched);
        let found = lock_packages(&both(&plan), &Revisions::new(), &fetched);
        assert_eq!(
            found
                .iter()
                .map(|package| package.provides.as_slice())
                .collect::<Vec<_>>(),
            [["Fetched"]]
        );
        let archive = found.first().and_then(|package| package.archives.first());
        assert_eq!(
            archive.map(|entry| (entry.urls.clone(), entry.sha256.clone())),
            Some((
                vec!["https://example.com/a-1.tar.gz".to_owned()],
                dx_digest::sha256_hex(&tarball("https://example.com/a-1.tar.gz"))
            ))
        );
    }

    #[test]
    fn a_tarball_that_differs_from_the_lock_fails() {
        let old = Lock {
            ecosystem: "cabal".to_owned(),
            inputs: BTreeMap::new(),
            packages: vec![Package {
                archives: vec![Archive {
                    sha256: "0".repeat(64),
                    urls: vec!["https://example.com/a-1.tar.gz".to_owned()],
                    ..Archive::default()
                }],
                name: "a".to_owned(),
                version: "1".to_owned(),
                ..Package::default()
            }],
            schema: SCHEMA,
        };
        let fetched = fetch_packages(PROJECT, scratch().path(), Some(&old), &|url| {
            Ok(tarball(url))
        });
        assert_refused(
            "sha256 mismatch",
            fetched,
            &format!(
                "https://example.com/a-1.tar.gz has the sha256 {}, the lock has {}",
                dx_digest::sha256_hex(&tarball("https://example.com/a-1.tar.gz")),
                "0".repeat(64)
            ),
        );
    }

    #[test]
    fn a_tarball_without_one_top_directory_names_its_url() {
        let packed = |paths: &[&str]| {
            let mut writer = dx_archive::TarWriter::new();
            for path in paths {
                writer.add_file(path, b"", 0o644).expect("append");
            }
            writer.finish().expect("tar.gz")
        };
        for (case, paths) in [
            ("two directories", ["a-1/a.cabal", "b-1/b.cabal"].as_slice()),
            ("no directory", ["a.cabal"].as_slice()),
        ] {
            assert_refused(
                case,
                fetch_packages(PROJECT, scratch().path(), None, &|_| Ok(packed(paths))),
                "https://example.com/a-1.tar.gz: ",
            );
        }
    }

    #[test]
    fn an_http_package_is_not_fetched() {
        let project =
            "packages: http://example.com/a-1.tar.gz\nindex-state: 2026-10-01T00:00:00Z\n";
        assert_eq!(remote_packages(project), Vec::<String>::new());
        let error = fetch_packages(project, scratch().path(), None, &|url| {
            panic!("fetched {url}")
        })
        .expect_err("http URL");
        assert!(
            error.to_string().contains("http://example.com/a-1.tar.gz"),
            "{error}"
        );
    }

    #[test]
    fn only_the_packages_field_is_localized() {
        let url = "https://example.com/a-1.tar.gz";
        let project = format!(
            "packages: {url}\nindex-state: 2026-10-01T00:00:00Z\nsource-repository-package\n  type: git\n  location: {url}\n  subdir: {url}/sub\n"
        );
        let scratch = scratch();
        let dir = scratch.path();
        let (localized, _) =
            fetch_packages(&project, dir, None, &|name| Ok(tarball(name))).expect("fetch");
        let dir_a = dir.join("0").join("a-1");
        assert_eq!(
            localized,
            format!(
                "packages: {}\nindex-state: 2026-10-01T00:00:00Z\nsource-repository-package\n  type: git\n  location: {url}\n  subdir: {url}/sub\n",
                dir_a.display()
            )
        );
    }

    #[test]
    fn a_comment_neither_names_a_package_nor_ends_the_field() {
        let project = "packages:\n  -- http://example.com/old-1.tar.gz\n  https://example.com/a-1.tar.gz\n-- https://example.com/b-1.tar.gz\n  https://example.com/c-2.tar.gz\n";
        let scratch = scratch();
        let dir = scratch.path();
        let (localized, fetched) =
            fetch_packages(project, dir, None, &|url| Ok(tarball(url))).expect("fetch");
        assert_eq!(
            fetched.keys().collect::<Vec<_>>(),
            [
                "https://example.com/a-1.tar.gz",
                "https://example.com/c-2.tar.gz"
            ]
        );
        assert_eq!(
            localized,
            format!(
                "packages:\n  -- http://example.com/old-1.tar.gz\n  {}\n-- https://example.com/b-1.tar.gz\n  {}\n",
                dir.join("0").join("a-1").display(),
                dir.join("1").join("c-2").display()
            )
        );
    }

    #[test]
    fn the_shared_index_is_in_the_cache_folder_of_the_user() {
        for (variables, wanted) in [
            (
                [("XDG_CACHE_HOME", "/x"), ("HOME", "/h")].as_slice(),
                Some("/x"),
            ),
            (&[("XDG_CACHE_HOME", ""), ("HOME", "/h")], Some("/h/.cache")),
            (
                &[("XDG_CACHE_HOME", "relative"), ("HOME", "/h")],
                Some("/h/.cache"),
            ),
            (&[("LOCALAPPDATA", "C:/L")], Some("C:/L")),
            (&[], None),
        ] {
            let found = shared_index(&|name| {
                variables
                    .iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|&(_, value)| value.into())
            });
            assert_eq!(
                found,
                wanted.map(|cache| Path::new(cache).join("dx/update/cabal/01-index.tar.gz")),
                "{variables:?}"
            );
        }
    }

    #[test]
    fn an_index_with_an_unsafe_member_is_refused() {
        let mut writer = dx_archive_testing::RawTar::new();
        writer
            .add_file("../random/1.2.1/random.cabal", RANDOM_0)
            .expect("append");
        let index = writer.finish().expect("tar");
        let wanted = BTreeSet::from([("random".to_owned(), "1.2.1".to_owned())]);
        let error = revisions(index.as_slice(), &wanted).expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }

    #[cfg(unix)]
    mod resolver {
        use super::*;
        use dx_lock::{Resolution, Scratch, Upgrade};
        use std::path::PathBuf;
        use std::{iter, thread};

        const FAKE_CABAL: &str = r#"#!/bin/sh
here=${0%/*}
case "$*" in
  *update*)
    held="$CABAL_DIR/packages/hackage.haskell.org"
    /bin/mkdir -p "$held"
    if [ -e "$held/01-index.tar.gz" ]; then /bin/cp "$held/01-index.tar.gz" "$here/found"; fi
    /bin/cp "$here/index.tar.gz" "$held/.new"
    /bin/mv "$held/.new" "$held/01-index.tar.gz"
    if [ -e "$here/update.error" ]; then
      /bin/cat "$here/update.error" >&2
      exit 1
    fi
    /bin/cp "$here/index.tar" "$held/01-index.tar"
    printf '%s\n' "$4" > "$here/update"
    exit 0 ;;
esac
cell=linux
while read -r line; do
  case $line in *mingw32*) cell=windows ;; esac
done < "$PATH/../lib/settings"
if [ -e "$here/$cell.error" ]; then
  /bin/cat "$here/$cell.error" >&2
  exit 1
fi
case "$*" in
  *freeze)
    if [ -e cabal.project.freeze ]; then /bin/cp cabal.project.freeze "$here/$cell.start"; fi
    /bin/cp "$here/$cell.freeze" cabal.project.freeze ;;
  *build*)
    /bin/mkdir -p dist-newstyle/cache
    /bin/cp "$here/$cell.json" dist-newstyle/cache/plan.json ;;
esac
"#;

        const PUBLISHED: &[u8] = b"the index that Hackage publishes";

        const UNSOLVED: &str = "Error: [Cabal-7107]\nCould not resolve dependencies\n";

        struct Run {
            dir: TempDir,
            result: Result<Resolution, Error>,
            scratch: Scratch,
        }

        const DATED: &str = "packages: .\nindex-state: 2026-10-01T00:00:00Z\n";

        fn resolve(errors: &[(&str, &str)]) -> Run {
            resolve_set(&[("cabal.project", DATED)], errors, None)
        }

        fn resolve_set(
            set: &[(&str, &str)],
            errors: &[(&str, &str)],
            upgrade: Option<Upgrade<'_>>,
        ) -> Run {
            resolve_sharing(set, errors, upgrade, None)
        }

        fn resolve_sharing(
            set: &[(&str, &str)],
            errors: &[(&str, &str)],
            upgrade: Option<Upgrade<'_>>,
            shared: Option<PathBuf>,
        ) -> Run {
            let dir = scratch();
            let root = dir.path();
            write_bindist(root, SETTINGS);
            fs::write(root.join("index.tar"), index()).expect("index");
            fs::write(root.join("index.tar.gz"), PUBLISHED).expect("compressed index");
            for (name, text) in [
                ("ghc.json", GHC.to_owned()),
                ("linux.freeze", FREEZE_LINUX.to_owned()),
                ("linux.json", plan().to_string()),
                ("windows.freeze", FREEZE_WINDOWS.to_owned()),
                ("windows.json", plan().to_string()),
            ]
            .into_iter()
            .chain(errors.iter().map(|&(name, text)| (name, text.to_owned())))
            {
                dx_testing::write(&root.join(name), text);
            }
            let cabal = root.join("cabal");
            dx_testing::executable_script(&cabal, FAKE_CABAL);
            let scratch = Scratch::new().expect("scratch");
            for &(name, text) in set {
                fs::write(scratch.set().join(name), text).expect("set");
            }
            let resolver = Cabal::new(
                cabal,
                root.join("bin/ghc"),
                root.join("ghc.json"),
                Vec::new(),
            )
            .with_index(shared);
            if let Some(names) = upgrade {
                resolver.upgrade(&scratch, &names).expect("upgrade");
            }
            let result = resolver.resolve(&scratch, None, None);
            Run {
                dir,
                result,
                scratch,
            }
        }

        fn platforms(resolution: &Resolution) -> Vec<(&str, Option<&Value>)> {
            resolution
                .packages
                .iter()
                .map(|package| (package.name.as_str(), package.extra.get("cabal_platforms")))
                .collect()
        }

        #[test]
        fn every_platform_is_solved_from_the_pins_of_the_ones_before() {
            let run = resolve(&[]);
            let resolution = run.result.expect("resolution");
            assert_eq!(
                platforms(&resolution),
                [("happy", None), ("random", None), ("splitmix", None)]
            );
            let read = |name: &str| dx_testing::read(&run.dir.path().join(name));
            assert_eq!(read("update").trim(), "--index-state=2026-10-01T00:00:00Z");
            assert!(!run.dir.path().join("linux.start").exists());
            assert_eq!(
                read("windows.start").trim(),
                Freeze::parse(FREEZE_LINUX).expect("freeze").pins().trim()
            );
            let mut merged = Freeze::parse(FREEZE_LINUX).expect("freeze");
            merged.merge(Freeze::parse(FREEZE_WINDOWS).expect("freeze"));
            assert_eq!(
                dx_testing::read(&run.scratch.set().join("cabal.project.freeze")),
                merged.text()
            );
            assert!(!run.scratch.set().join("dist-newstyle").exists());
        }

        #[test]
        fn a_project_without_an_index_state_takes_the_one_it_was_frozen_at() {
            let undated = ("cabal.project", "packages: .\n");
            for (set, wanted) in [
                (vec![undated], ""),
                (
                    vec![
                        undated,
                        (
                            "cabal.project.freeze",
                            "constraints: any.split ==0.2.5\nindex-state: hackage.haskell.org 2026-09-01T00:00:00Z\n",
                        ),
                    ],
                    "--index-state=2026-09-01T00:00:00Z",
                ),
            ] {
                let run = resolve_set(&set, &[], None);
                drop(run.result.expect("resolution"));
                assert_eq!(
                    dx_testing::read(&run.dir.path().join("update")).trim(),
                    wanted
                );
            }
        }

        #[test]
        fn an_upgrade_drops_the_pins_it_names_and_the_frozen_index_state() {
            const FROZEN: &str = "constraints: any.safe ==0.3.19,\n             any.split ==0.2.4,\n             split +fast\nindex-state: hackage.haskell.org 2026-09-01T00:00:00Z\n";
            const UNDATED: &str = "packages: .\n";
            let split = ["split".to_owned()];
            let all = "constraints: any.safe ==0.3.19,\n             any.split ==0.2.4,\n             split +fast";
            let old = "--index-state=2026-09-01T00:00:00Z";
            let dated = "--index-state=2026-10-01T00:00:00Z";
            for (project, upgrade, pins, state) in [
                (UNDATED, None, all, old),
                (
                    UNDATED,
                    Some(Upgrade::Packages(&split)),
                    "constraints: any.safe ==0.3.19",
                    "",
                ),
                (UNDATED, Some(Upgrade::All), "", ""),
                (DATED, Some(Upgrade::All), "", dated),
            ] {
                let run = resolve_set(
                    &[("cabal.project", project), ("cabal.project.freeze", FROZEN)],
                    &[],
                    upgrade,
                );
                drop(run.result.expect("resolution"));
                let read = |name: &str| dx_testing::read(&run.dir.path().join(name));
                let start = read("linux.start");
                assert_eq!(
                    start.split("index-state").next().map(str::trim),
                    Some(pins),
                    "{upgrade:?}"
                );
                assert_eq!(read("update").trim(), state, "{upgrade:?}");
            }
        }

        #[test]
        fn a_platform_that_cabal_cannot_solve_is_left_out_of_the_lock() {
            let resolution = resolve(&[("windows.error", UNSOLVED)])
                .result
                .expect("resolution");
            let linux = json!(["linux_x86_64"]);
            assert_eq!(
                platforms(&resolution),
                ["happy", "random", "splitmix"].map(|name| (name, Some(&linux)))
            );
        }

        #[test]
        fn a_lock_without_any_plan_or_with_another_cabal_error_fails() {
            for (case, errors, wanted) in [
                (
                    "no platform has a plan",
                    [("linux.error", UNSOLVED), ("windows.error", UNSOLVED)].as_slice(),
                    "Could not resolve dependencies",
                ),
                (
                    "one platform fails otherwise",
                    [("windows.error", "Error: [Cabal-7125]\nno network\n")].as_slice(),
                    "no network",
                ),
            ] {
                assert_refused(case, resolve(errors).result, wanted);
            }
        }

        fn shared(cache: &TempDir) -> PathBuf {
            cache.path().join("dx/update/cabal/01-index.tar.gz")
        }

        fn sharing(errors: &[(&str, &str)], index: &Path) -> Run {
            resolve_sharing(
                &[("cabal.project", DATED)],
                errors,
                None,
                Some(index.to_path_buf()),
            )
        }

        fn names(dir: &Path) -> Vec<String> {
            fs::read_dir(dir)
                .expect("directory")
                .map(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        }

        #[test]
        fn the_lock_is_the_same_whatever_the_shared_index_holds() {
            let wanted = resolve(&[]).result.expect("resolution").packages;
            for (case, held) in [
                ("empty cache", None),
                ("current", Some(PUBLISHED)),
                ("outdated", Some(b"the index".as_slice())),
                ("cut off", Some(b"".as_slice())),
                (
                    "damaged",
                    Some(b"the index that nobody published!".as_slice()),
                ),
            ] {
                let cache = scratch();
                let index = shared(&cache);
                if let Some(bytes) = held {
                    fs::create_dir_all(index.parent().expect("parent")).expect("cache");
                    fs::write(&index, bytes).expect("held");
                }
                let run = sharing(&[], &index);
                assert_eq!(run.result.expect(case).packages, wanted, "{case}");
                assert_eq!(
                    fs::read(run.dir.path().join("found")).ok().as_deref(),
                    held,
                    "{case}: cabal starts from the shared index"
                );
                assert_eq!(fs::read(&index).expect(case), PUBLISHED, "{case}");
                assert_eq!(
                    names(index.parent().expect("parent")),
                    ["01-index.tar.gz"],
                    "{case}"
                );
            }
        }

        #[test]
        fn a_failed_update_leaves_the_shared_index_alone() {
            let cache = scratch();
            let index = shared(&cache);
            let refused = [("update.error", "no network\n")];
            assert_refused("no index", sharing(&refused, &index).result, "no network");
            assert!(!index.exists());
            fs::create_dir_all(index.parent().expect("parent")).expect("cache");
            fs::write(&index, "the index").expect("held");
            assert_refused("an index", sharing(&refused, &index).result, "no network");
            assert_eq!(dx_testing::read(&index), "the index");
        }

        #[test]
        fn a_cache_that_cannot_hold_the_index_does_not_stop_the_lock() {
            let cache = scratch();
            fs::write(cache.path().join("dx"), "a file").expect("blocker");
            let wanted = resolve(&[]).result.expect("resolution").packages;
            let run = sharing(&[], &shared(&cache));
            assert_eq!(run.result.expect("resolution").packages, wanted);
        }

        #[test]
        fn locks_at_the_same_time_share_one_index() {
            let cache = scratch();
            let index = shared(&cache);
            let wanted = resolve(&[]).result.expect("resolution").packages;
            thread::scope(|scope| {
                let runs: Vec<_> =
                    iter::repeat_with(|| scope.spawn(|| sharing(&[], &index).result))
                        .take(4)
                        .collect();
                for run in runs {
                    let resolution = run.join().expect("thread").expect("resolution");
                    assert_eq!(resolution.packages, wanted);
                }
            });
            assert_eq!(fs::read(&index).expect("index"), PUBLISHED);
            assert_eq!(names(index.parent().expect("parent")), ["01-index.tar.gz"]);
        }
    }
}
