#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::env;
    use std::path::Path;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write};
    use dx_test_wait::before_test_ends;
    use dx_testing::resolve_runfiles;
    use ocaml_import::import;

    const TOP: &str = "\
(lang dune 3.10)
(name top)
; packages of the server
(pin (url \"git+https://example.invalid/x.git\") (package (name x)))
(package
 (name top)
 (allow_empty)
 (depends
  fmt
  x
  (top-client (= :version))
  (alcotest (and :with-test (>= 1.0)))))
(package (name top-client) (allow_empty) (depends (yojson (>= 2.0))))
";
    const SUB: &str = "\
(lang dune 3.0)
(generate_opam_files true)
(package (name sub) (allow_empty) (depends re))
(package (name kept) (allow_empty) (depends uutf))
";

    fn run(root: &Path, files: &[(&str, &str)]) -> Result<Imported, String> {
        let dune = resolve_runfiles(&env::var("DUNE").unwrap());
        for (path, text) in files {
            write(root, path, text).unwrap();
        }
        let request = Request {
            files: files
                .iter()
                .filter(|(path, _)| path.ends_with("dune-project"))
                .map(|(path, _)| (*path).to_owned())
                .collect(),
            root: root.to_path_buf(),
        };
        before_test_ends("the import", move || {
            import(&dune, &request).map_err(|error| error.to_string())
        })
    }

    fn depends(extra: &BTreeMap<String, String>) -> Vec<(&str, Vec<&str>)> {
        extra
            .iter()
            .map(|(path, text)| {
                let list = text
                    .split_once("depends: [\n")
                    .and_then(|(_, rest)| rest.split_once("\n]"))
                    .unwrap()
                    .0;
                (path.as_str(), list.lines().map(str::trim).collect())
            })
            .collect()
    }

    #[test]
    fn each_package_of_a_dune_project_gets_an_opam_file() {
        let dir = tempdir("ocaml-import-");
        let imported = run(
            dir.path(),
            &[
                ("_opam/lib/dune-project", "(broken"),
                ("dune-project", TOP),
                ("dune.lock/lock.dune", "(lang package 0.1)\n"),
                ("empty/dune-project", "(lang dune 1.0)\n"),
                ("sub/dune-project", SUB),
                ("sub/kept.opam", "opam-version: \"2.0\"\n"),
                ("top.opam.template", "available: os = \"linux\"\n"),
            ],
        )
        .unwrap();
        assert_eq!(imported.manifest, "");
        assert_eq!(
            depends(&imported.extra),
            [
                (
                    "sub/sub.opam",
                    vec!["\"dune\" {>= \"3.0\"}", "\"re\"", "\"odoc\" {with-doc}"]
                ),
                (
                    "top-client.opam",
                    vec![
                        "\"dune\" {>= \"3.10\"}",
                        "\"yojson\" {>= \"2.0\"}",
                        "\"odoc\" {with-doc}"
                    ]
                ),
                (
                    "top.opam",
                    vec![
                        "\"dune\" {>= \"3.10\"}",
                        "\"fmt\"",
                        "\"x\"",
                        "\"top-client\" {= version}",
                        "\"alcotest\" {with-test & >= \"1.0\"}",
                        "\"odoc\" {with-doc}",
                    ]
                ),
            ]
        );
        assert!(imported.extra["top.opam"].contains("available: os = \"linux\""));
        let unmoved: Vec<String> = imported.unmoved.iter().map(ToString::to_string).collect();
        assert_eq!(
            unmoved,
            [
                "dune-project: (pin (url \"git+https://example.invalid/x.git\") (package (name x))); the lock takes this package from the opam repository; ask for a released version in depends",
                "dune-project: the versions in dune.lock; dx picks new versions; put the ones you need in depends",
                "dune-project: the packages stay listed here too; add (generate_opam_files) so that dune keeps the .opam files up to date",
                "sub/dune-project: the lock for sub/sub.opam; declare it with opam.lock in MODULE.bazel; dx generate --apply writes only the first lock at the root",
            ]
        );
    }

    #[test]
    fn a_setting_that_turns_opam_files_off_does_not_stop_the_import() {
        let dir = tempdir("ocaml-import-off-");
        let text = SUB.replace("true", "false");
        let imported = run(dir.path(), &[("dune-project", &text)]).unwrap();
        let names: Vec<&String> = imported.extra.keys().collect();
        assert_eq!(names, ["kept.opam", "sub.opam"]);
    }

    #[test]
    fn a_project_that_dune_cannot_read_fails_the_import() {
        let dir = tempdir("ocaml-import-broken-");
        for (text, wanted) in [
            (
                "(lang dune 3.0)\n(package (name a)\n",
                "unclosed parenthesis",
            ),
            ("(lang dune 99.0)\n(package (name a))\n", "99.0"),
            ("(lang dune 3.0)\n(package (title a))\n", "title"),
        ] {
            let error = run(dir.path(), &[("dune-project", text)]).unwrap_err();
            assert!(
                error.starts_with("dune-project: ") && error.contains(wanted),
                "{error}"
            );
        }
    }
}
