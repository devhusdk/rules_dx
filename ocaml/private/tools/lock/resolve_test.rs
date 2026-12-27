#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    use dx_lock::{Error, Lock, Outcome, Spec};
    use dx_lock_testing::FixtureFetch;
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
    "sha256=1111111111111111111111111111111111111111111111111111111111111111"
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
  checksum: "sha512=807010d57af34b03e572933d5d157ed93dcd738070cfd996acda416e6083e0df59790ceb32ab3132f49ca7fdff863909ea0a6b06c41575cfde3a54fbf876f334"
}
"#;

    const COMPILER: &str = "5.5.2";

    const CONF_SUM: &str = "opam-version: \"2.0\"\ndepends: [\"fmt-lite\"]\nflags: conf\n";

    const CHECKER: &str = r#"opam-version: "2.0"
depends: ["ocaml" "conf-sum"]
url { src: "http://example.org/checker-2.0.0.tbz" checksum: "sha256=2222222222222222222222222222222222222222222222222222222222222222" }
"#;

    fn repository() -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[
            ("repo", "opam-version: \"2.0\"\n"),
            ("packages/checker/checker.2.0.0/opam", CHECKER),
            ("packages/conf-sum/conf-sum.1/opam", CONF_SUM),
            ("packages/either-sum/either-sum.1.0.0/opam", EITHER_SUM),
            ("packages/fmt-lite/fmt-lite.0.9.0/opam", FMT_LITE),
            ("packages/fmt-lite/fmt-lite.0.8.0/opam", FMT_LITE),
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

    fn opam(repository: &Path) -> Opam {
        Opam::new(
            dx_testing::env_file("OPAM"),
            repository.join("repo"),
            COMPILER.to_owned(),
        )
    }

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[("https://example.org/fmt-lite-0.9.0.tbz", "FMT_LITE")])
    }

    fn set() -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("app.opam", MANIFEST), ("app.opam.locked", LOCKED)])
    }

    fn lock(dir: &Path, archives: &FixtureFetch) -> Result<Outcome, Error> {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let source = repository();
        dx_lock_testing::lock(&Spec::from(hub), dir, &opam(source.path()), archives)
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
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.asked().len(), 1);
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join(hub.lock.as_deref().expect("lock")),
            "ocaml/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn a_fresh_lock_downloads_nothing() {
        let dir = set();
        assert_eq!(lock(dir.path(), &archives()), Ok(Outcome::Written));
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Fresh));
        assert_eq!(archives.asked(), Vec::<String>::new());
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
                lock(dir.path(), &archives()),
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
        let packages = opam(source.path()).packages(&pins).expect("packages");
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
        assert_eq!(
            lock(
                dir.path(),
                &FixtureFetch::new(&[("https://example.org/fmt-lite-0.9.0.tbz", "FMT_LITE")])
            ),
            Ok(Outcome::Written)
        );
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
    fn a_set_that_has_no_solution_writes_no_file() {
        let dir = dx_lock_testing::dir_with(&[(
            "app.opam",
            "opam-version: \"2.0\"\ndepends: [\"fmt-lite\" {>= \"2.0\"}]\n",
        )]);
        let error = lock(dir.path(), &archives()).expect_err("no version fits");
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
                lock(dir.path(), &archives()),
                Err(Error::new(problem.to_owned()))
            );
        }
    }
}
