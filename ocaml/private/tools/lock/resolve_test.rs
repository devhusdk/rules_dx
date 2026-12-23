#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::path::Path;

    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::FixtureFetch;
    use ocaml_lock::{Opam, UNPINNED, parse_depend_names, parse_locked, parse_url};

    const REPOSITORY: &str = "https://opam.test/packages";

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
  checksum: "sha512=00ff"
}
"#;

    struct Files(RefCell<Vec<String>>);

    impl Download for Files {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.borrow_mut().push(url.to_owned());
            match url.strip_prefix(REPOSITORY) {
                Some("/either-sum/either-sum.1.0.0/opam") => Ok(EITHER_SUM.as_bytes().to_vec()),
                Some("/fmt-lite/fmt-lite.0.9.0/opam") => Ok(FMT_LITE.as_bytes().to_vec()),
                _ => Err(Error::new(format!("unexpected download of {url}"))),
            }
        }
    }

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[("https://example.org/fmt-lite-0.9.0.tbz", "FMT_LITE")])
    }

    fn set() -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("app.opam", MANIFEST), ("app.opam.locked", LOCKED)])
    }

    fn lock(dir: &Path, files: &Files, archives: &FixtureFetch) -> Result<Outcome, Error> {
        let hub = dx_families::hub("opam").expect("opam is registered");
        dx_lock_testing::lock(
            &Spec::from(hub),
            dir,
            &Opam::new(REPOSITORY, files),
            archives,
        )
    }

    #[test]
    fn the_locked_file_writes_the_golden_lock() {
        let hub = dx_families::hub("opam").expect("opam is registered");
        let dir = set();
        let files = Files(RefCell::default());
        let archives = archives();
        assert_eq!(lock(dir.path(), &files, &archives), Ok(Outcome::Written));
        assert_eq!(files.0.borrow().len(), 2);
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
        assert_eq!(
            lock(dir.path(), &Files(RefCell::default()), &archives()),
            Ok(Outcome::Written)
        );
        let files = Files(RefCell::default());
        let archives = archives();
        assert_eq!(lock(dir.path(), &files, &archives), Ok(Outcome::Fresh));
        assert!(files.0.borrow().is_empty());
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
                "pins fmt-lite at both 0.9.0 and 0.10.0",
            ),
        ] {
            let locked = LOCKED.replace(ours, &pins);
            let dir = dx_lock_testing::dir_with(&[
                ("app.opam", MANIFEST),
                ("app.opam.locked", locked.as_str()),
            ]);
            let files = Files(RefCell::default());
            assert_eq!(
                lock(dir.path(), &files, &archives()),
                Err(Error::new(format!("app.opam.locked {problem}"))),
                "{pins}"
            );
            assert!(files.0.borrow().is_empty(), "{pins}");
            assert!(
                !dir.path().join(hub.lock.as_deref().expect("lock")).exists(),
                "{pins}"
            );
        }
    }

    #[test]
    fn an_underlined_title_in_a_description_is_no_conflict() {
        let pins = parse_locked(
            "description: \"\"\"\nTitle\n=======\nText.\"\"\"\ndepends: [\"fmt-lite\" {= \"0.9.0\"}]\n",
        )
        .expect("pins");
        assert_eq!(pins.get("fmt-lite").map(String::as_str), Some("0.9.0"));
    }

    #[test]
    fn a_dependency_the_lock_leaves_out_is_listed() {
        let pins = parse_locked("depends: [\"either-sum\" {= \"1.0.0\"}]\n").expect("pins");
        let packages = Opam::new(REPOSITORY, &Files(RefCell::default()))
            .packages(&pins)
            .expect("packages");
        assert_eq!(packages[0].deps, Vec::<String>::new());
        assert_eq!(packages[0].extra[UNPINNED], serde_json::json!(["fmt-lite"]));
    }

    #[test]
    fn opam_fields_are_read() {
        let pins = parse_locked(LOCKED).expect("pins");
        assert_eq!(pins.get("either-sum").map(String::as_str), Some("1.0.0"));
        assert_eq!(pins.get("ocaml").map(String::as_str), Some("5.5.2"));
        assert!(!pins.contains_key("odoc"));
        assert_eq!(
            parse_depend_names(EITHER_SUM).expect("names"),
            vec!["ocaml", "dune", "fmt-lite"]
        );
        let url = parse_url(FMT_LITE).expect("url");
        assert_eq!(url.src, "https://example.org/fmt-lite-0.9.0.tbz");
        assert_eq!(url.sha256, "");
        let _error = parse_url("url { src: \"http://x/a.tbz\" }\n").unwrap_err();
        assert!(
            parse_locked("depends: [\"a\" {>= \"1\"} \"b\" {= \"1\" | = \"2\"}]")
                .expect("pins")
                .is_empty()
        );
    }
}
