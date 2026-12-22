#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::{BTreeMap, BTreeSet};

    use dx_families as _;
    use dx_lock::{Archive, Lock, Package, SCHEMA};
    use dx_lock_testing::TempDir;
    use haskell_lock::{
        Freeze, GhcTree, Revisions, StackLock, StackPackage, boot_versions, check_stack_pins,
        fetch_packages, freeze_text, index_state, locked_ghc, package_confs, packages,
        pins_follow_ghc, plan_pins, remote_packages, remote_tarballs, revisions, stack_lock,
        stack_pins, target_settings,
    };
    use serde_json::{Value, json};
    use std::env;
    use std::env::consts::EXE_SUFFIX;
    use std::fs;

    const SPLITMIX: &[u8] = b"name: splitmix\nversion: 0.1.1\n";
    const RANDOM_0: &[u8] = b"name: random\nversion: 1.2.1\n";
    const RANDOM_1: &[u8] = b"name: random\nversion: 1.2.1\nx-revision: 1\n";

    const PROJECT: &str = "packages: https://example.com/a-1.tar.gz\n  ./b\n  https://example.com/c-2.tar.gz\nindex-state: 2026-10-01T00:00:00Z\nsource: https://example.com/d.tar.gz\n";

    const SNAPSHOT: &[u8] = b"packages:\n- hackage: safe-0.3.21@sha256:aaaa,1\n  pantry-tree:\n    sha256: bbbb\n    size: 2\n- hackage: split-0.2.4@sha256:cccc,3\n";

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

    fn lock_packages(plans: &[(&str, Value)], found: &Revisions) -> Vec<Package> {
        packages(
            &plans
                .iter()
                .map(|(cell, plan)| ((*cell).to_owned(), plan.clone()))
                .collect(),
            &BTreeSet::from(["linux_x86_64", "windows_x86_64"]),
            found,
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
            groups: BTreeMap::new(),
            inputs: BTreeMap::new(),
            packages: lock_packages(&both(&plan()), &found),
            schema: SCHEMA,
        };
        assert_eq!(lock.shape_problems(), Vec::<String>::new());
        let golden = fs::read_to_string(env::var("GOLDEN").expect("GOLDEN")).expect("golden");
        assert_eq!(lock.to_bytes(), golden);
    }

    #[test]
    fn a_hackage_package_without_a_revision_fails() {
        let error = packages(
            &BTreeMap::from(both(&plan()).map(|(cell, plan)| (cell.to_owned(), plan))),
            &BTreeSet::from(["linux_x86_64", "windows_x86_64"]),
            &Revisions::new(),
        )
        .expect_err("no revision");
        assert!(error.to_string().contains("random-1.2.1"), "{error}");
    }

    #[test]
    fn the_index_state_comes_from_the_project() {
        let project = "packages: .\nindex-state: 2026-10-01T00:00:00Z\n";
        assert_eq!(index_state(project).expect("state"), "2026-10-01T00:00:00Z");
        assert!(index_state("packages: .\n").err().is_some());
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
    fn a_platform_without_a_plan_is_not_a_platform_of_any_package() {
        let plan =
            json!({"install-plan": [installed("base"), configured("top", "lib", &["base"], &[])]});
        let found = lock_packages(&[("linux_x86_64", plan)], &Revisions::new());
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
        merged.merge(Freeze::parse(FREEZE_LINUX));
        merged.merge(Freeze::parse(FREEZE_LINUX));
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
                merged.merge(Freeze::parse(freeze));
            }
            assert_eq!(merged.text(), want);
        }
    }

    #[test]
    fn the_next_platform_starts_from_versions_without_flags() {
        assert_eq!(
            Freeze::parse(FREEZE_WINDOWS).pins(),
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
    }

    #[test]
    fn a_ghc_tree_holds_one_platform_at_a_time() {
        let scratch = scratch();
        let bindist = scratch.path().join("bindist");
        let ghc = format!("ghc-9.12.5{EXE_SUFFIX}");
        let ghc_pkg = format!("ghc-pkg-9.12.5{EXE_SUFFIX}");
        for (path, text) in [
            (format!("bin/{ghc}"), "ghc"),
            (format!("bin/{ghc_pkg}"), "ghc-pkg"),
            ("lib/llvm-targets".to_owned(), "targets"),
            ("lib/package.conf.d/host-1.conf".to_owned(), "name: host"),
            ("lib/settings".to_owned(), SETTINGS),
        ] {
            let file = bindist.join(path);
            fs::create_dir_all(file.parent().expect("parent")).expect("directory");
            fs::write(file, text).expect("file");
        }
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
            pins_follow_ghc(freeze, &installed, &locked),
            "active-repositories: hackage.haskell.org:merge\nconstraints: any.Cabal-syntax ==3.16.1.0,\n             any.base ==4.21.3.0,\n             base +flag,\n             any.split ==0.2.5,\n             any.text ==2.1.4\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n"
        );
        assert_eq!(pins_follow_ghc(freeze, &BTreeMap::new(), &locked), freeze);
    }

    fn tarball(url: &str) -> Vec<u8> {
        let name = url
            .rsplit('/')
            .next()
            .and_then(|name| name.strip_suffix(".tar.gz"))
            .expect("name");
        let mut writer = dx_archive::TarWriter::new();
        writer
            .add_file(&format!("{name}/{name}.cabal"), url.as_bytes(), 0o644)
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
        assert_eq!(
            fs::read(dir_a.join("a-1.cabal")).expect("unpacked"),
            b"https://example.com/a-1.tar.gz"
        );
        let mut plan = json!({"install-plan": [
            {"type": "configured", "pkg-name": "a", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": format!("{}/", dir_a.display())}},
            {"type": "configured", "pkg-name": "b", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": "./b"}},
        ]});
        remote_tarballs(&mut plan, &fetched);
        let found = lock_packages(&both(&plan), &Revisions::new());
        assert_eq!(found.len(), 1);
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
            groups: BTreeMap::new(),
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
        let error = fetch_packages(PROJECT, scratch().path(), Some(&old), &|url| {
            Ok(tarball(url))
        })
        .expect_err("sha256 mismatch");
        assert!(error.to_string().contains("a-1.tar.gz"), "{error}");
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

    fn stack_text(snapshot_sha256: &str, cabal_sha256: &str) -> String {
        format!(
            "# comment\n\npackages:\n- completed:\n    hackage: split-0.2.5@sha256:{cabal_sha256},2625\n    pantry-tree:\n      sha256: {snapshot_sha256}\n      size: 443\n  original:\n    hackage: split-0.2.5\nsnapshots:\n- completed:\n    sha256: {snapshot_sha256}\n    size: 726103\n    url: https://example.invalid/lts.yaml\n  original: lts-24.15\n"
        )
    }

    #[test]
    fn a_stack_lock_gives_its_snapshot_and_extra_dep_pins() {
        let digest = dx_digest::sha256_hex(SNAPSHOT);
        let cabal = dx_digest::sha256_hex(SPLITMIX);
        let lock = stack_lock(&stack_text(&digest, &cabal)).expect("stack lock");
        assert_eq!(
            lock.snapshots,
            vec![("https://example.invalid/lts.yaml".to_owned(), digest)]
        );
        assert_eq!(
            lock.packages,
            vec![StackPackage {
                cabal_sha256: Some(cabal),
                name: "split".to_owned(),
                version: "0.2.5".to_owned(),
            }]
        );
        let pins = stack_pins(&lock, &|url| {
            assert_eq!(url, "https://example.invalid/lts.yaml");
            Ok(SNAPSHOT.to_vec())
        })
        .expect("pins");
        assert_eq!(
            freeze_text(&pins, Some("2026-10-01T00:00:00Z")),
            "constraints: any.safe ==0.3.21,\n             any.split ==0.2.5\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n"
        );
    }

    #[test]
    fn a_snapshot_of_another_sha256_fails() {
        let lock = stack_lock(&stack_text(&"0".repeat(64), &"1".repeat(64))).expect("stack lock");
        let error = stack_pins(&lock, &|_| Ok(SNAPSHOT.to_vec())).expect_err("mismatch");
        assert!(error.to_string().contains("stack.yaml.lock has"), "{error}");
    }

    #[test]
    fn a_stack_lock_without_sha256_pins_fails() {
        let short_hash = stack_text("feed", &"1".repeat(64));
        assert!(stack_lock(&short_hash).err().is_some());
        let short_snapshot = stack_text(&"0".repeat(64), "abc");
        assert!(stack_lock(&short_snapshot).err().is_some());
        assert!(stack_lock("packages: []\nsnapshots: []\n").err().is_some());
    }

    #[test]
    fn an_extra_dep_of_another_cabal_sha256_fails() {
        let plan = plan();
        let pins = plan_pins(&plan);
        assert_eq!(pins.get("splitmix").map(String::as_str), Some("0.1.1"));
        let pinned = |cabal: &str| StackLock {
            packages: vec![StackPackage {
                cabal_sha256: Some(cabal.to_owned()),
                name: "splitmix".to_owned(),
                version: "0.1.1".to_owned(),
            }],
            snapshots: Vec::new(),
        };
        check_stack_pins(&plan, &pinned(&dx_digest::sha256_hex(SPLITMIX))).expect("same sha256");
        let error = check_stack_pins(&plan, &pinned(&"2".repeat(64))).expect_err("mismatch");
        assert!(error.to_string().contains("splitmix-0.1.1"), "{error}");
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
}
