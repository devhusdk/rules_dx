#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::{BTreeMap, BTreeSet};

    use dx_families as _;
    use dx_lock::{Archive, Lock, Package, SCHEMA};
    use dx_lock_testing::TempDir;
    use haskell_lock::{
        Revisions, StackLock, StackPackage, check_stack_pins, fetch_packages, freeze_text,
        index_state, installed_versions, packages, pins_follow_ghc, plan_pins, remote_packages,
        remote_tarballs, revisions, stack_lock, stack_pins,
    };
    use std::env;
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

    fn plan() -> serde_json::Value {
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
            packages: packages(&plan(), &found).expect("packages"),
            schema: SCHEMA,
        };
        assert_eq!(lock.shape_problems(), Vec::<String>::new());
        let golden = fs::read_to_string(env::var("GOLDEN").expect("GOLDEN")).expect("golden");
        assert_eq!(lock.to_bytes(), golden);
    }

    #[test]
    fn a_hackage_package_without_a_revision_fails() {
        let error = packages(&plan(), &Revisions::new()).expect_err("no revision");
        assert!(error.to_string().contains("random-1.2.1"), "{error}");
    }

    #[test]
    fn the_index_state_comes_from_the_project() {
        let project = "packages: .\nindex-state: 2026-10-01T00:00:00Z\n";
        assert_eq!(index_state(project).expect("state"), "2026-10-01T00:00:00Z");
        assert!(index_state("packages: .\n").err().is_some());
    }

    #[test]
    fn ghc_pkg_lists_name_and_version_pairs() {
        let installed = installed_versions("Cabal-syntax-3.14.2.0 base-4.21.3.0\nghc-9.12.5\n");
        assert_eq!(
            installed.into_iter().collect::<Vec<_>>(),
            [
                ("Cabal-syntax".to_owned(), "3.14.2.0".to_owned()),
                ("base".to_owned(), "4.21.3.0".to_owned()),
                ("ghc".to_owned(), "9.12.5".to_owned()),
            ]
        );
    }

    #[test]
    fn boot_pins_follow_the_ghc_and_hackage_pins_stay() {
        let freeze = "active-repositories: hackage.haskell.org:merge\nconstraints: any.Cabal-syntax ==3.16.1.0,\n             any.base ==4.20.2.0,\n             base +flag,\n             any.split ==0.2.5,\n             any.text ==2.1.1\nindex-state: hackage.haskell.org 2026-10-01T00:00:00Z\n";
        let installed = installed_versions("Cabal-syntax-3.14.2.0 base-4.21.3.0 text-2.1.4");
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
        let mut plan = serde_json::json!({"install-plan": [
            {"type": "configured", "pkg-name": "a", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": format!("{}/", dir_a.display())}},
            {"type": "configured", "pkg-name": "b", "pkg-version": "1", "component-name": "lib",
             "pkg-src": {"type": "local", "path": "./b"}},
        ]});
        remote_tarballs(&mut plan, &fetched);
        let found = packages(&plan, &Revisions::new()).expect("packages");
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
