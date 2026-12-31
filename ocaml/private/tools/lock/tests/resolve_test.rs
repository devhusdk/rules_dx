#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    use bzip2 as _;
    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_lock::{Args, Download, Error, Lock, Outcome, Spec};
    use dx_lock_testing::NoFetch;
    use dx_lockfiles::opam;
    use ocaml_lock::{Opam, UNPINNED, shared_state};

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

    const CONF_SUM: &str = r#"opam-version: "2.0"
depends: [
  "fmt-lite"
  ("conf-sum-i686" {os = "win32"} | "conf-sum-x86_64" {os = "win32" & os-distribution != "cygwin"})
]
flags: conf
"#;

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
    fn a_dependency_for_another_platform_is_not_missing() {
        let pins = [
            ("checker", "2.0.0"),
            ("conf-sum", "1"),
            ("fmt-lite", "0.9.0"),
        ]
        .map(|(name, version)| (name.to_owned(), version.to_owned()));
        let source = repository();
        let site = Site::default();
        let packages = opam(source.path(), &site)
            .packages(&BTreeMap::from(pins), None)
            .expect("packages");
        assert_eq!(packages[0].name, "checker");
        assert_eq!(packages[0].deps, ["fmt-lite"]);
        assert_eq!(packages[0].extra.get(UNPINNED), None);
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

    #[test]
    fn local_packages_that_need_each_other_at_one_version_solve() {
        for declared in ["", "version: \"3.1.0\"\n"] {
            let published = format!("opam-version: \"2.0\"\n{declared}depends: [\"fmt-lite\"]\n");
            let dir = dx_lock_testing::dir_with(&[
                ("either-sum.opam", published.as_str()),
                (
                    "either-sum-bench.opam",
                    "opam-version: \"2.0\"\ndepends: [\"either-sum\" {= version}]\n",
                ),
            ]);
            assert_eq!(
                lock(dir.path(), &Site::default()),
                Ok(Outcome::Written),
                "{declared}"
            );
            assert_eq!(
                versions(dir.path()),
                pairs(&[("fmt-lite", "0.9.0")]),
                "{declared}"
            );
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
    fn a_pin_that_an_edited_manifest_excludes_or_no_longer_needs_is_solved_again() {
        let both = OLD_FMT_LITE.replace(
            "depends: [",
            "depends: [\n  \"either-sum\" {= \"1.0.0\"}\n  \"checker\" {= \"2.0.0\"}\n  \"conf-sum\" {= \"1\"}",
        );
        for (depends, wanted) in [
            (
                "\"checker\" \"either-sum\" \"fmt-lite\" {>= \"0.8\" & < \"0.9\"}",
                [
                    ("checker", "2.0.0"),
                    ("either-sum", "1.0.0"),
                    ("fmt-lite", "0.8.0"),
                ]
                .as_slice(),
            ),
            (
                "\"checker\" \"either-sum\" \"fmt-lite\" {>= \"0.9\"}",
                &[
                    ("checker", "2.0.0"),
                    ("either-sum", "1.0.0"),
                    ("fmt-lite", "0.9.0"),
                ],
            ),
            (
                "\"checker\"",
                &[("checker", "2.0.0"), ("fmt-lite", "0.8.0")],
            ),
            ("\"fmt-lite\"", &[("fmt-lite", "0.8.0")]),
        ] {
            let manifest = format!("opam-version: \"2.0\"\ndepends: [{depends}]\n");
            let dir = dx_lock_testing::dir_with(&[
                ("app.opam", manifest.as_str()),
                ("app.opam.locked", both.as_str()),
            ]);
            assert_eq!(
                lock(dir.path(), &Site::default()),
                Ok(Outcome::Written),
                "{depends}"
            );
            assert_eq!(versions(dir.path()), pairs(wanted), "{depends}");
        }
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

    #[test]
    fn the_shared_state_is_in_the_cache_folder_of_the_user() {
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
            let found = shared_state(&|name| {
                variables
                    .iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|&(_, value)| value.into())
            });
            assert_eq!(
                found,
                wanted.map(|cache| Path::new(cache).join("dx/update/opam/state.cache")),
                "{variables:?}"
            );
        }
    }

    #[cfg(unix)]
    mod state {
        use super::*;
        use std::path::PathBuf;

        const EMPTY_REPOSITORY_WHEN_A_STATE_IS_THERE: &str = r#"#!/bin/sh
if [ "$1" = switch ]; then
  for state in "$OPAMROOT"/repo/state-*.cache; do
    if [ -e "$state" ]; then
      /bin/rm "$OPAMROOT/repo/default"
      /bin/mkdir "$OPAMROOT/repo/default"
      : > "${0%/*}/reused"
    fi
  done
fi
exec "{opam}" "$@"
"#;

        struct Host {
            dir: dx_lock_testing::TempDir,
            repository: dx_lock_testing::TempDir,
        }

        impl Host {
            fn new() -> Self {
                let host = Self {
                    dir: dx_lock_testing::dir_with(&[]),
                    repository: repository(),
                };
                host.install_opam("");
                host
            }

            fn install_opam(&self, extra: &str) {
                let opam = dx_testing::env_file("OPAM")
                    .canonicalize()
                    .expect("opam binary");
                let script = EMPTY_REPOSITORY_WHEN_A_STATE_IS_THERE
                    .replace("{opam}", opam.to_str().expect("utf-8"));
                dx_testing::executable_script(&self.program(), &format!("{script}{extra}"));
            }

            fn program(&self) -> PathBuf {
                self.dir.path().join("opam")
            }

            fn shared(&self) -> PathBuf {
                self.dir.path().join("cache/state.cache")
            }

            fn package(&self, name: &str, version: &str) -> PathBuf {
                self.repository
                    .path()
                    .join(format!("packages/{name}/{name}.{version}/opam"))
            }

            fn edit_shared(&self, edit: impl Fn(&mut Vec<u8>)) {
                let mut bytes = fs::read(self.shared()).expect("shared state");
                edit(&mut bytes);
                fs::write(self.shared(), bytes).expect("shared state");
            }

            fn lock(&self) -> (Vec<(String, String)>, bool) {
                let hub = dx_families::hub("opam").expect("opam is registered");
                let set = dx_lock_testing::dir_with(&[("app.opam", MANIFEST)]);
                let site = Site::default();
                let opam = Opam::new(
                    self.program(),
                    self.repository.path().join("repo"),
                    COMPILER.to_owned(),
                    &site,
                )
                .with_state(Some(self.shared()));
                assert_eq!(
                    dx_lock_testing::lock(&Spec::from(hub), set.path(), &opam, &NoFetch),
                    Ok(Outcome::Written)
                );
                let is_reused = fs::remove_file(self.dir.path().join("reused")).is_ok();
                (versions(set.path()), is_reused)
            }
        }

        #[test]
        fn only_an_undamaged_state_of_the_same_opam_and_repository_is_reused() {
            type Change = fn(&Host);
            let cases: [(&str, Change, bool, &str); 10] = [
                ("the same", |_| {}, true, "0.9.0"),
                (
                    "missing",
                    |host| fs::remove_file(host.shared()).expect("shared state"),
                    false,
                    "0.9.0",
                ),
                ("empty", |host| host.edit_shared(Vec::clear), false, "0.9.0"),
                (
                    "only a seal",
                    |host| host.edit_shared(|bytes| bytes.truncate(32)),
                    false,
                    "0.9.0",
                ),
                (
                    "cut off",
                    |host| host.edit_shared(|bytes| bytes.truncate(bytes.len() / 2)),
                    false,
                    "0.9.0",
                ),
                (
                    "damaged state",
                    |host| {
                        host.edit_shared(|bytes| *bytes.last_mut().expect("a byte") ^= 1);
                    },
                    false,
                    "0.9.0",
                ),
                (
                    "damaged seal",
                    |host| {
                        host.edit_shared(|bytes| *bytes.first_mut().expect("a byte") ^= 1);
                    },
                    false,
                    "0.9.0",
                ),
                (
                    "a new version in the repository",
                    |host| {
                        let text = fs::read(host.package("fmt-lite", "0.9.0")).expect("opam");
                        dx_testing::write(&host.package("fmt-lite", "0.10.0"), text);
                    },
                    false,
                    "0.10.0",
                ),
                (
                    "a changed package in the repository",
                    |host| {
                        let path = host.package("fmt-lite", "0.9.0");
                        let text = fs::read_to_string(&path).expect("opam");
                        dx_testing::write(&path, format!("{text}available: false\n"));
                    },
                    false,
                    "0.8.0",
                ),
                (
                    "another opam",
                    |host| host.install_opam("# newer\n"),
                    false,
                    "0.9.0",
                ),
            ];
            for (case, change, is_reused, fmt_lite) in cases {
                let host = Host::new();
                let expected = |version| pairs(&[("either-sum", "1.0.0"), ("fmt-lite", version)]);
                assert_eq!(host.lock(), (expected("0.9.0"), false), "{case}: first");
                change(&host);
                assert_eq!(host.lock(), (expected(fmt_lite), is_reused), "{case}");
                assert_eq!(host.lock(), (expected(fmt_lite), true), "{case}: next");
            }
        }

        #[test]
        fn a_cache_folder_that_cannot_be_used_does_not_stop_the_lock() {
            let blocks: [fn(&Host); 2] = [
                |host| dx_testing::write(&host.dir.path().join("cache"), "a file"),
                |host| fs::create_dir_all(host.shared().join("full")).expect("folder"),
            ];
            for block in blocks {
                let host = Host::new();
                block(&host);
                let expected = pairs(&[("either-sum", "1.0.0"), ("fmt-lite", "0.9.0")]);
                assert_eq!(host.lock(), (expected.clone(), false));
                assert_eq!(host.lock(), (expected, false));
            }
        }
    }
}
