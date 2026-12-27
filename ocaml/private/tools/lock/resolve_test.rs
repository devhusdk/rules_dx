#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_lock::{Args, Download, Error, Lock, Outcome, Spec};
    use dx_lock_testing::NoFetch;
    use dx_lockfiles::opam;
    use ocaml_lock::{Opam, UNPINNED};

    const MANIFEST: &str = "opam-version: \"2.0\"\ndepends: [\"dune\" \"either-sum\"]\n";

    const LOCKED: &str = r#"opam-version: "2.0"
name: "app"
depends: [
  "base-unix" {= "base"}
  "dune" {= "3.20.2"}
  "either-sum" {= "1.0.0"}
  "fmt-lite" {= "0.9.0"}
  "odoc" {with-doc & = "2.4.0"}
  "ocaml" {= "5.5.2" & post}
]
"#;

    const EITHER_SUM: &str = r#"opam-version: "2.0"
depends: [
  "ocaml" {>= "4.08"}
  "dune" {>= "3.0"}
  "fmt-lite"
  "alcotest" {with-test}
]
url {
  src: "https://example.org/either-sum-1.0.0.tbz"
  checksum: [
    "sha256={sha256}"
    "sha512=00ff"
  ]
}
"#;

    const FMT_LITE: &str = r#"opam-version: "2.0"
depends: ["ocaml" "dune"]
# a comment with "quotes"
url {
  src:
    "https://example.org/fmt-lite-0.9.0.tbz"
  checksum: "sha512={sha512}"
}
"#;

    const COMPILER: &str = "5.5.2";

    const CONF_SUM: &str = "opam-version: \"2.0\"\ndepends: [\"fmt-lite\"]\nflags: conf\n";

    const CHECKER: &str = r#"opam-version: "2.0"
depends: ["ocaml" "conf-sum"]
url { src: "http://example.org/checker-2.0.0.tbz" checksum: "sha256={sha256}" }
"#;

    const EITHER_SUM_FILES: [(&str, &str); 4] = [
        ("dune-project", "(lang dune 3.0)"),
        (
            "src/dune",
            "(library (name either_sum) (public_name either-sum) (wrapped false))",
        ),
        ("src/either_sum.ml", ""),
        ("src/either_list.ml", ""),
    ];

    const FMT_LITE_FILES: [(&str, &str); 3] = [
        (
            "pkg/META",
            "archive(native) = \"fmt_lite.cmxa\"\npackage \"tty\" (\n requires = \"unix fmt-lite\"\n archive(native) = \"fmt_tty.cmxa\"\n)\n",
        ),
        ("src/fmt_lite.mllib", "Fmt_lite"),
        ("src/tty/fmt_tty.mllib", "Fmt_tty"),
    ];

    const CHECKER_FILES: [(&str, &str); 2] = [("configure", ""), ("check.mli", "")];

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = RawTar::new();
        for (name, text) in files {
            writer
                .add_file(&format!("top/{name}"), text.as_bytes())
                .expect("append");
        }
        gzip(&writer.finish().expect("tar")).expect("tar.gz")
    }

    #[derive(Default)]
    struct Site {
        asked: RefCell<Vec<String>>,
        is_changed: bool,
    }

    impl Download for Site {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.asked.borrow_mut().push(url.to_owned());
            if self.is_changed {
                return Ok(archive(&[]));
            }
            match url {
                "https://example.org/either-sum-1.0.0.tbz" => Ok(archive(&EITHER_SUM_FILES)),
                "https://example.org/fmt-lite-0.9.0.tbz" => Ok(archive(&FMT_LITE_FILES)),
                "https://example.org/checker-2.0.0.tbz" => Ok(archive(&CHECKER_FILES)),
                _ => Err(Error::new("not found".to_owned())),
            }
        }
    }

    fn with_checksum(opam: &str, files: &[(&str, &str)]) -> String {
        let bytes = archive(files);
        opam.replace("{sha256}", &dx_digest::sha256_hex(&bytes))
            .replace("{sha512}", &dx_digest::sha512_hex(&bytes))
    }

    fn repository() -> dx_lock_testing::TempDir {
        let checker = with_checksum(CHECKER, &CHECKER_FILES);
        let either_sum = with_checksum(EITHER_SUM, &EITHER_SUM_FILES);
        let fmt_lite = with_checksum(FMT_LITE, &FMT_LITE_FILES);
        dx_lock_testing::dir_with(&[
            ("repo", "opam-version: \"2.0\"\n"),
            ("packages/checker/checker.2.0.0/opam", &checker),
            ("packages/conf-sum/conf-sum.1/opam", CONF_SUM),
            ("packages/either-sum/either-sum.1.0.0/opam", &either_sum),
            ("packages/fmt-lite/fmt-lite.0.9.0/opam", &fmt_lite),
            ("packages/fmt-lite/fmt-lite.0.8.0/opam", &fmt_lite),
            ("packages/dune/dune.3.20.2/opam", "opam-version: \"2.0\"\n"),
            (
                "packages/ocaml/ocaml.5.5.2/opam",
                "opam-version: \"2.0\"\ndepends: [\"ocaml-base-compiler\" {= \"5.5.2\"}]\n",
            ),
            (
                "packages/ocaml-base-compiler/ocaml-base-compiler.5.5.2/opam",
                "opam-version: \"2.0\"\nflags: compiler\n",
            ),
            (
                "packages/ocaml/ocaml.5.6.0/opam",
                "opam-version: \"2.0\"\ndepends: [\"ocaml-base-compiler\" {= \"5.6.0\"}]\n",
            ),
            (
                "packages/ocaml-base-compiler/ocaml-base-compiler.5.6.0/opam",
                "opam-version: \"2.0\"\nflags: compiler\n",
            ),
        ])
    }

    fn opam<'site>(repository: &Path, site: &'site Site) -> Opam<'site> {
        Opam::new(
            dx_testing::env_file("OPAM"),
            repository.join("repo"),
            COMPILER.to_owned(),
            site,
        )
    }

    fn set() -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("app.opam", MANIFEST), ("app.opam.locked", LOCKED)])
    }

    fn lock(dir: &Path, site: &Site) -> Result<Outcome, Error> {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let source = repository();
        dx_lock_testing::lock(&Spec::from(hub), dir, &opam(source.path(), site), &NoFetch)
    }

    fn locked(dir: &Path) -> Vec<(String, String, Vec<String>)> {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let text = fs::read_to_string(dir.join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let lock: Lock = serde_json::from_str(&text).expect("json");
        lock.packages
            .into_iter()
            .map(|package| (package.name, package.version, package.deps))
            .collect()
    }

    #[test]
    fn the_locked_file_writes_the_golden_lock() {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let dir = set();
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Written));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join(hub.lock.as_deref().expect("lock")),
            "ocaml/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn a_fresh_lock_downloads_nothing() {
        let dir = set();
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Written));
        let site = Site::default();
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Fresh));
        assert_eq!(site.asked.into_inner(), Vec::<String>::new());
    }

    #[test]
    fn a_new_package_downloads_only_its_own_archive() {
        let dir = set();
        let one = LOCKED.replace("  \"either-sum\" {= \"1.0.0\"}\n", "");
        dx_testing::write(&dir.path().join("app.opam.locked"), &one);
        dx_testing::write(
            &dir.path().join("app.opam"),
            MANIFEST.replace("either-sum", "fmt-lite"),
        );
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Written));
        dx_testing::write(&dir.path().join("app.opam"), MANIFEST);
        dx_testing::write(&dir.path().join("app.opam.locked"), LOCKED);
        let site = Site::default();
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(
            site.asked.into_inner(),
            ["https://example.org/either-sum-1.0.0.tbz"]
        );
    }

    #[test]
    fn an_archive_with_another_checksum_is_an_error() {
        let site = Site {
            is_changed: true,
            ..Site::default()
        };
        let error = lock(set().path(), &site).expect_err("another archive");
        assert!(
            error.to_string().contains(
                "https://example.org/either-sum-1.0.0.tbz: the download does not have the checksum"
            ),
            "{error}"
        );
    }

    #[test]
    fn an_unresolved_merge_conflict_names_its_file_and_line_and_writes_no_lock() {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let ours = "  \"fmt-lite\" {= \"0.9.0\"}\n";
        let theirs = "  \"fmt-lite\" {= \"0.10.0\"}\n";
        let conflict = "has a merge conflict marker on line 7; resolve the conflict first";
        for (pins, problem) in [
            (
                format!("<<<<<<< HEAD\n{ours}=======\n{theirs}>>>>>>> branch\n"),
                conflict,
            ),
            (
                format!("<<<<<<< HEAD\r\n{ours}=======\r\n{theirs}>>>>>>> branch\r\n"),
                conflict,
            ),
            (
                format!("{ours}{theirs}"),
                "pins fmt-lite at both 0.9.0 and 0.10.0 on line 8",
            ),
        ] {
            let locked = LOCKED.replace(ours, &pins);
            let dir = dx_lock_testing::dir_with(&[
                ("app.opam", MANIFEST),
                ("app.opam.locked", locked.as_str()),
            ]);
            assert_eq!(
                lock(dir.path(), &Site::default()),
                Err(Error::new(format!("app.opam.locked {problem}"))),
                "{pins}"
            );
            assert!(
                !dir.path().join(hub.lock.as_deref().expect("lock")).exists(),
                "{pins}"
            );
        }
    }

    #[test]
    fn a_dependency_the_lock_leaves_out_is_listed() {
        let pins = BTreeMap::from([("either-sum".to_owned(), "1.0.0".to_owned())]);
        let source = repository();
        let site = Site::default();
        let packages = opam(source.path(), &site)
            .packages(&pins, None)
            .expect("packages");
        assert_eq!(packages[0].deps, Vec::<String>::new());
        assert_eq!(packages[0].extra[UNPINNED], serde_json::json!(["fmt-lite"]));
    }

    #[test]
    fn a_set_without_locked_files_gets_them_from_the_pinned_compiler_and_repository() {
        let dir = dx_lock_testing::dir_with(&[
            (
                "app.opam",
                "opam-version: \"2.0\"\ndepends: [\"app-core\" \"ocaml\" \"checker\" {with-test} \"odoc\" {with-doc}]\n",
            ),
            (
                "app-core.opam",
                "opam-version: \"2.0\"\ndepends: [\"either-sum\" \"fmt-lite\" {< \"0.9.0\"}]\n",
            ),
        ]);
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Written));
        let package = |name: &str, version: &str, deps: &[&str]| {
            (
                name.to_owned(),
                version.to_owned(),
                deps.iter().map(|&dep| dep.to_owned()).collect(),
            )
        };
        assert_eq!(
            locked(dir.path()),
            [
                package("checker", "2.0.0", &["fmt-lite"]),
                package("either-sum", "1.0.0", &["fmt-lite"]),
                package("fmt-lite", "0.8.0", &[]),
            ]
        );
        for name in ["app.opam.locked", "app-core.opam.locked"] {
            let pins =
                opam::pins(&fs::read_to_string(dir.path().join(name)).expect(name)).expect(name);
            assert_eq!(pins["ocaml"].version, COMPILER, "{name}");
        }
    }

    const OLD_FMT_LITE: &str = r#"opam-version: "2.0"
name: "app"
depends: [
  "fmt-lite" {= "0.8.0"}
  "ocaml" {= "5.5.2"}
]
"#;

    fn versions(dir: &Path) -> Vec<(String, String)> {
        locked(dir)
            .into_iter()
            .map(|(name, version, _)| (name, version))
            .collect()
    }

    fn pairs(wanted: &[(&str, &str)]) -> Vec<(String, String)> {
        wanted
            .iter()
            .map(|&(name, version)| (name.to_owned(), version.to_owned()))
            .collect()
    }

    #[test]
    fn a_dependency_missing_from_the_locked_file_is_added_and_the_other_versions_stay() {
        let dir = dx_lock_testing::dir_with(&[
            (
                "app.opam",
                "opam-version: \"2.0\"\ndepends: [\"fmt-lite\" \"either-sum\" {with-test} \"odoc\" {with-doc}]\n",
            ),
            ("app.opam.locked", OLD_FMT_LITE),
        ]);
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Written));
        assert_eq!(
            versions(dir.path()),
            pairs(&[("either-sum", "1.0.0"), ("fmt-lite", "0.8.0")])
        );
        assert_eq!(lock(dir.path(), &Site::default()), Ok(Outcome::Fresh));
    }

    #[test]
    fn an_upgrade_moves_only_the_packages_it_names() {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let source = repository();
        for (flags, wanted) in [
            (vec!["--upgrade", "either-sum"], "0.8.0"),
            (vec!["--upgrade", "fmt-lite"], "0.9.0"),
            (vec!["--upgrade-all"], "0.9.0"),
        ] {
            let dir = dx_lock_testing::dir_with(&[
                (
                    "app.opam",
                    "opam-version: \"2.0\"\ndepends: [\"either-sum\"]\n",
                ),
                (
                    "app.opam.locked",
                    &OLD_FMT_LITE
                        .replace("depends: [", "depends: [\n  \"either-sum\" {= \"1.0.0\"}"),
                ),
            ]);
            let mut words = vec!["--dir".to_owned(), dir.path().display().to_string()];
            words.extend(flags.iter().map(|&flag| flag.to_owned()));
            let site = Site::default();
            assert_eq!(
                dx_lock::run(
                    &Spec::from(hub),
                    &Args::parse(words).expect("flags"),
                    &opam(source.path(), &site),
                    &NoFetch,
                ),
                Ok(Outcome::Written),
                "{flags:?}"
            );
            assert_eq!(
                versions(dir.path()),
                pairs(&[("either-sum", "1.0.0"), ("fmt-lite", wanted)]),
                "{flags:?}"
            );
        }
    }

    #[test]
    fn a_set_that_has_no_solution_writes_no_file() {
        let dir = dx_lock_testing::dir_with(&[(
            "app.opam",
            "opam-version: \"2.0\"\ndepends: [\"fmt-lite\" {>= \"2.0\"}]\n",
        )]);
        let error = lock(dir.path(), &Site::default()).expect_err("no version fits");
        assert!(error.to_string().contains("fmt-lite"), "{error}");
        assert_eq!(fs::read_dir(dir.path()).expect("set").count(), 1);
    }

    #[test]
    fn a_pin_the_repository_cannot_give_is_an_error() {
        for (locked, problem) in [
            (
                "depends: [\"fmt-lite\" {= \"0.9.0\"}]\npin-depends: [[\"fmt-lite.0.9.0\" \"git+https://x.test/a.git#1\"]]\n",
                "app.opam.locked pins fmt-lite to git+https://x.test/a.git#1; the lock holds only packages of the opam repository",
            ),
            (
                "depends: [\"fmt-lite\" {= \"7\"}]\n",
                "the pinned opam repository has no fmt-lite 7",
            ),
        ] {
            let dir =
                dx_lock_testing::dir_with(&[("app.opam", MANIFEST), ("app.opam.locked", locked)]);
            assert_eq!(
                lock(dir.path(), &Site::default()),
                Err(Error::new(problem.to_owned()))
            );
        }
    }
}
