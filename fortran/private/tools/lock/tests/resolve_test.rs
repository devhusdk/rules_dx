use toml as _;

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::BTreeMap;
    use core::cell::RefCell;
    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_families::hub;
    use dx_lock::{Download, Error, Lock, Outcome, Package, Spec};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use fortran_lock::{Fpm, read_archive};
    use serde_json::json;
    use std::fs;
    use std::path::Path;

    const STDLIB: &str = "https://github.com/fortran-lang/stdlib/archive/v0.7.0.tar.gz";
    const FSPARSE: &str = "https://github.com/jalvesz/FSPARSE/archive/v1.2.0.tar.gz";

    const MANIFEST: &str = "name = \"app\"
version = \"0.1.0\"

[dependencies]
fsparse = { git = \"https://github.com/jalvesz/FSPARSE.git\", tag = \"v1.2.0\" }
local = { path = \"../local\" }
";

    struct Archives(FixtureFetch);

    impl Archives {
        fn new() -> Self {
            Self(FixtureFetch::new(&[
                (STDLIB, "STDLIB"),
                (
                    "https://github.com/fortran-lang/stdlib/archive/v0.6.0.tar.gz",
                    "STDLIB",
                ),
                (FSPARSE, "FSPARSE"),
            ]))
        }
    }

    impl Download for Archives {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.bytes(url)
        }
    }

    fn set(manifest: &str) -> dx_lock_testing::TempDir {
        let family = hub("fpm").expect("fpm is registered");
        dx_lock_testing::dir_with(&[(&family.manifest, manifest)])
    }

    fn lock(dir: &Path, archives: &Archives) -> Result<Outcome, Error> {
        let family = hub("fpm").expect("fpm is registered");
        let spec = Spec::from(family);
        dx_lock_testing::lock(&spec, dir, &Fpm::new(&spec, archives), &NoFetch)
    }

    #[test]
    fn pinned_archives_write_the_golden_lock() {
        let dir = set(MANIFEST);
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked(), [FSPARSE, STDLIB]);
        let family = hub("fpm").expect("fpm is registered");
        let actual = dir.path().join(family.lock.as_deref().expect("lock"));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &actual,
            "fortran/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn unchanged_packages_are_kept_without_a_download() {
        let dir = set(MANIFEST);
        assert_eq!(lock(dir.path(), &Archives::new()), Ok(Outcome::Written));
        let family = hub("fpm").expect("fpm is registered");
        fs::write(dir.path().join(&family.manifest), format!("{MANIFEST}\n")).expect("manifest");
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked().len(), 0);
    }

    #[test]
    fn conflicting_references_fail() {
        let manifest = format!(
            "{MANIFEST}stdlib = {{ git = \"https://github.com/fortran-lang/stdlib\", tag = \"v0.6.0\" }}\n"
        );
        let dir = set(&manifest);
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("stdlib is wanted at v0.6.0 by fpm.toml and at v0.7.0 by fsparse"),
            "{error}"
        );
    }

    #[test]
    fn dependencies_of_tests_examples_and_programs_are_locked() {
        let stdlib =
            "stdlib = { git = \"https://github.com/fortran-lang/stdlib\", tag = \"v0.7.0\" }\n";
        for kind in ["executable", "example", "test"] {
            let target = format!("[[{kind}]]\nname = \"a\"\n[{kind}.dependencies]\n{stdlib}");
            let dir = set(&format!(
                "name = \"app\"\n{target}{}",
                target.replace("\"a\"", "\"b\"")
            ));
            let archives = Archives::new();
            assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written), "{kind}");
            assert_eq!(archives.0.asked(), [STDLIB], "{kind}");
        }
    }

    #[test]
    fn two_targets_that_want_different_references_fail() {
        let dir = set("[[test]]
[test.dependencies]
stdlib = { git = \"https://github.com/fortran-lang/stdlib\", tag = \"v0.7.0\" }
[[example]]
[example.dependencies]
stdlib = { git = \"https://github.com/fortran-lang/stdlib\", tag = \"v0.6.0\" }
");
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("stdlib is wanted at v0.6.0 by fpm.toml and at v0.7.0 by fpm.toml"),
            "{error}"
        );
    }

    #[test]
    fn a_registry_dependency_fails() {
        let dir = set(&MANIFEST.replace(
            "fsparse = { git = \"https://github.com/jalvesz/FSPARSE.git\", tag = \"v1.2.0\" }",
            "fsparse = \"1.2.0\"",
        ));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("fsparse has no git URL, and dx does not lock packages of the fpm registry; give it the git URL and tag of its repository"),
            "{error}"
        );
    }

    #[test]
    fn a_non_github_source_fails() {
        let dir =
            set(&MANIFEST.replace("https://github.com/jalvesz", "https://gitlab.com/jalvesz"));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("only https://github.com/<owner>/<repo> git URLs are"),
            "{error}"
        );
    }

    #[test]
    fn a_dependency_key_that_would_be_ignored_fails() {
        for (keys, message) in [
            (
                "tag = 1.0",
                "fsparse: tag is not a string; write it in quotes",
            ),
            ("rev = 7", "fsparse: rev is not a string"),
            ("branch = false", "fsparse: branch is not a string"),
            ("tags = \"v1.2.0\"", "fsparse has an unknown key tags"),
        ] {
            let dir = set(&MANIFEST.replace("tag = \"v1.2.0\"", keys));
            let error = lock(dir.path(), &Archives::new()).expect_err("refused");
            assert!(error.to_string().contains(message), "{keys}: {error}");
        }
    }

    fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = RawTar::new();
        for (name, data) in files {
            writer.add_file(name, data).expect("append");
        }
        gzip(&writer.finish().expect("tar")).expect("tar.gz")
    }

    struct OneArchive(Vec<u8>);

    impl Download for OneArchive {
        fn bytes(&self, _: &str) -> Result<Vec<u8>, Error> {
            Ok(self.0.clone())
        }
    }

    const ONE_MANIFEST: &str =
        "[dependencies]\ndemo = { git = \"https://github.com/example/demo\", tag = \"v1\" }\n";

    fn lock_one(dir: &Path, files: &[(&str, &[u8])]) -> Result<Package, Error> {
        let family = hub("fpm").expect("fpm is registered");
        let spec = Spec::from(family);
        let archive = OneArchive(tar_gz(files));
        let _outcome: Outcome =
            dx_lock_testing::lock(&spec, dir, &Fpm::new(&spec, &archive), &NoFetch)?;
        let path = dir.join(family.lock.as_deref().expect("lock"));
        let text = fs::read_to_string(path).expect("lock");
        Ok(Lock::from_json(&text)?.packages.remove(0))
    }

    #[test]
    fn only_library_sources_provide_modules() {
        for (manifest, source_dir, want) in [
            ("name = \"demo\"\n", "src", vec!["in_src", "nested"]),
            (
                "name = \"demo\"\n[library]\nsource-dir = \"./lib/core/\"\n",
                "lib/core",
                vec!["in_lib"],
            ),
        ] {
            let package = lock_one(
                set(ONE_MANIFEST).path(),
                &[
                    ("demo-1/app/main.f90", b"module in_app\nend module\n"),
                    ("demo-1/example/e.f90", b"module in_example\nend module\n"),
                    ("demo-1/fpm.toml", manifest.as_bytes()),
                    ("demo-1/lib/core/a.f90", b"module in_lib\nend module\n"),
                    ("demo-1/src/a.f90", b"module in_src\nend module\n"),
                    ("demo-1/src/deep/b.F90", b"module Nested\nend module\n"),
                    ("demo-1/src/notes.txt", b"module in_text\n"),
                    ("demo-1/src2/a.f90", b"module in_src2\nend module\n"),
                    ("demo-1/test/t.f90", b"module in_test\nend module\n"),
                ],
            )
            .expect("locked");
            assert_eq!(package.provides, want, "{manifest}");
            assert_eq!(package.extra["fpm_source_dir"], source_dir);
        }
    }

    #[test]
    fn a_source_directory_outside_the_package_fails() {
        for (source_dir, want) in [
            ("\"..\"", "\"..\" of [library] is not a directory below"),
            ("\"/src\"", "\"/src\" of [library] is not a directory below"),
            ("\".\"", "\".\" of [library] is not a directory below"),
            ("1", "source-dir of [library] is not a string"),
        ] {
            let manifest = format!("[library]\nsource-dir = {source_dir}\n");
            let error = lock_one(
                set(ONE_MANIFEST).path(),
                &[("demo-1/fpm.toml", manifest.as_bytes())],
            )
            .expect_err("refused");
            assert!(error.to_string().contains(want), "{error}");
        }
    }

    #[test]
    fn module_statements_are_read_in_free_and_fixed_form() {
        for (name, source, want) in [
            (
                "a.f90",
                "MODULE Upper ! note\nend module Upper\n",
                vec!["upper"],
            ),
            ("a.f90", "\u{feff}module bom\nend module\n", vec!["bom"]),
            (
                "a.f90",
                "module &\n  ! note\n  & joined\nend module\n",
                vec!["joined"],
            ),
            (
                "a.f90",
                "module a; end module; module b\nend module\n",
                vec!["a", "b"],
            ),
            (
                "a.f90",
                "! module comment\nprint *, 'x; module quoted'\n",
                Vec::<&str>::new(),
            ),
            ("a.f90", "s = 'x &\nmodule quoted\n& y'\n", Vec::new()),
            (
                "a.f90",
                "submodule (a) b\nmodule procedure p\nend submodule\n",
                Vec::new(),
            ),
            (
                "a.F90",
                "#define X \\\nmodule macro\nmodule real\nend module\n",
                vec!["real"],
            ),
            (
                "a.f",
                "      module fixed\n      end module\n",
                vec!["fixed"],
            ),
            (
                "a.f",
                "C     module comment\n*     module star\n",
                Vec::new(),
            ),
            (
                "a.f",
                "      module\n     & joined\n      end\n",
                vec!["joined"],
            ),
            ("a.f", "\tmodule tabbed\n\tend module\n", vec!["tabbed"]),
            (
                "a.for",
                "C     module comment\n      module legacy\n      end module\n",
                vec!["legacy"],
            ),
        ] {
            let package = lock_one(
                set(ONE_MANIFEST).path(),
                &[
                    ("demo-1/fpm.toml", b"name = \"demo\"\n"),
                    (&format!("demo-1/src/{name}"), source.as_bytes()),
                ],
            )
            .expect("locked");
            assert_eq!(package.provides, want, "{source}");
        }
    }

    #[test]
    fn a_lock_from_before_the_source_directories_is_written_again() {
        let dir = set(MANIFEST);
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        let family = hub("fpm").expect("fpm is registered");
        let path = dir.path().join(family.lock.as_deref().expect("lock"));
        let current = fs::read_to_string(&path).expect("lock");
        let mut old = Lock::from_json(&current).expect("lock");
        for package in &mut old.packages {
            package.provides = vec![package.name.clone()];
            package.extra.clear();
        }
        fs::write(&path, old.to_bytes()).expect("lock");
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(fs::read_to_string(&path).expect("lock"), current);
    }

    struct Site(RefCell<BTreeMap<String, Vec<u8>>>);

    impl Site {
        fn new(pages: &[(&str, Vec<u8>)]) -> Self {
            Self(RefCell::new(
                pages
                    .iter()
                    .map(|(path, bytes)| (format!("https://github.com/{path}"), bytes.clone()))
                    .collect(),
            ))
        }

        fn serve(&self, path: &str, bytes: Vec<u8>) {
            let _previous: Option<Vec<u8>> = self
                .0
                .borrow_mut()
                .insert(format!("https://github.com/{path}"), bytes);
        }
    }

    impl Download for Site {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0
                .borrow()
                .get(url)
                .cloned()
                .ok_or_else(|| Error::new(format!("{url} is not served")))
        }
    }

    fn references(lines: &[(&str, &str)]) -> Vec<u8> {
        let mut out = b"001e# service=git-upload-pack\n0000".to_vec();
        for (index, (sha, name)) in lines.iter().enumerate() {
            let capabilities = if index == 0 { "\0multi_ack" } else { "" };
            let line = format!("{sha} {name}{capabilities}\n");
            out.extend(format!("{:04x}{line}", line.len() + 4).bytes());
        }
        out.extend(b"0000");
        out
    }

    fn demo_archive() -> Vec<u8> {
        tar_gz(&[("demo-1/fpm.toml", b"name = \"demo\"\n")])
    }

    fn lock_site(dir: &Path, site: &Site) -> Result<Vec<Package>, Error> {
        let family = hub("fpm").expect("fpm is registered");
        let spec = Spec::from(family);
        let _outcome: Outcome =
            dx_lock_testing::lock(&spec, dir, &Fpm::new(&spec, site), &NoFetch)?;
        let path = dir.join(family.lock.as_deref().expect("lock"));
        let text = fs::read_to_string(path).expect("lock");
        Ok(Lock::from_json(&text)?.packages)
    }

    #[test]
    fn a_branch_is_locked_to_its_commit_until_it_is_upgraded() {
        let (first, second) = ("a".repeat(40), "b".repeat(40));
        for (source, reference, branch) in [
            ("branch = \"main\"", "refs/heads/main", "main"),
            ("", "HEAD", "HEAD"),
        ] {
            let site = Site::new(&[
                (
                    "example/demo/info/refs?service=git-upload-pack",
                    references(&[(&second, "refs/heads/other"), (&first, reference)]),
                ),
                (
                    &format!("example/demo/archive/{first}.tar.gz"),
                    demo_archive(),
                ),
                (
                    &format!("example/demo/archive/{second}.tar.gz"),
                    demo_archive(),
                ),
            ]);
            let separator = if source.is_empty() { "" } else { ", " };
            let manifest = format!(
                "[dependencies]\ndemo = {{ git = \"https://github.com/example/demo\"{separator}{source} }}\n"
            );
            let dir = set(&manifest);
            let locked = lock_site(dir.path(), &site).expect("locked");
            assert_eq!(locked[0].version, first, "{source}");
            assert_eq!(locked[0].extra["fpm_branch"], branch, "{source}");

            site.serve(
                "example/demo/info/refs?service=git-upload-pack",
                references(&[(&second, reference)]),
            );
            let family = hub("fpm").expect("fpm is registered");
            fs::write(dir.path().join(&family.manifest), format!("{manifest}\n"))
                .expect("manifest");
            let kept = lock_site(dir.path(), &site).expect("kept");
            assert_eq!(kept[0].version, first, "{source}");

            let spec = Spec::from(family);
            let mut upgrade = dx_lock_testing::args(dir.path(), false);
            upgrade.upgrade = vec!["demo".to_owned()];
            let _outcome: Outcome =
                dx_lock::run(&spec, &upgrade, &Fpm::new(&spec, &site), &NoFetch).expect("upgraded");
            let moved = lock_site(dir.path(), &site).expect("moved");
            assert_eq!(moved[0].version, second, "{source}");
        }
    }

    #[test]
    fn a_branch_that_cannot_be_read_fails() {
        let sha = "a".repeat(40);
        for (answer, want) in [
            (
                references(&[(&sha, "HEAD"), (&sha, "refs/heads/main-2")]),
                "https://github.com/example/demo has no branch main",
            ),
            (
                b"<html>".to_vec(),
                "dependency demo: the answer is not a list of git references",
            ),
            (
                references(&[("abc", "refs/heads/main")]),
                "the answer is not a list of git references",
            ),
        ] {
            let site = Site::new(&[("example/demo/info/refs?service=git-upload-pack", answer)]);
            let dir = set(
                "[dependencies]\ndemo = { git = \"https://github.com/example/demo\", branch = \"main\" }\n",
            );
            let error = lock_site(dir.path(), &site).expect_err("refused");
            assert!(error.to_string().contains(want), "{error}");
        }
    }

    #[test]
    fn fpm_names_for_known_packages_are_locked() {
        let sha = "c".repeat(40);
        let site = Site::new(&[
            (
                "fortran-lang/stdlib/info/refs?service=git-upload-pack",
                references(&[(&sha, "refs/heads/stdlib-fpm")]),
            ),
            (
                &format!("fortran-lang/stdlib/archive/{sha}.tar.gz"),
                demo_archive(),
            ),
            (
                "fortran-lang/minpack/archive/v2.0.0-rc.1.tar.gz",
                demo_archive(),
            ),
        ]);
        let dir = set("[dependencies]\nminpack = \"*\"\nstdlib = \"*\"\n");
        let locked = lock_site(dir.path(), &site).expect("locked");
        let versions: Vec<(&str, &str)> = locked
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect();
        assert_eq!(
            versions,
            [("minpack", "v2.0.0-rc.1"), ("stdlib", sha.as_str())]
        );
    }

    #[test]
    fn libraries_of_the_project_itself_are_not_locked() {
        let dir = set(&format!("{ONE_MANIFEST}blas = \"*\"\nopenmp = \"*\"\n"));
        let package = lock_one(dir.path(), &[("demo-1/fpm.toml", b"name = \"demo\"\n")]);
        assert_eq!(package.expect("locked").extra.get("fpm_libs"), None);
    }

    #[test]
    fn build_settings_of_a_package_are_locked() {
        for (manifest, want) in [
            ("[library]\ninclude-dir = \"include\"\n", json!({})),
            (
                "[library]\ninclude-dir = [\"include\", \"./more/\"]\n",
                json!({"fpm_include_dirs": ["include", "more"]}),
            ),
            (
                "version = \"1.2\"\n[preprocess.cpp]\nmacros = [\"MAXRANK=7\", \"V={version}\"]\nsuffixes = [\".F90\"]\n",
                json!({"fpm_defines": ["MAXRANK=7", "V=1.2"]}),
            ),
            (
                "[preprocess.cpp]\nsuffixes = [\"F90\", \"f90\"]\n",
                json!({"fpm_preprocess": true}),
            ),
            ("[build]\nlink = \"z\"\n", json!({"fpm_libs": ["z"]})),
            (
                "[build]\nlink = [\"lapack\", \"blas\"]\n[dependencies]\nblas = \"*\"\nhdf5 = \"*\"\n",
                json!({"fpm_libs": ["blas", "hdf5", "lapack"]}),
            ),
        ] {
            let package = lock_one(
                set(ONE_MANIFEST).path(),
                &[("demo-1/fpm.toml", manifest.as_bytes())],
            )
            .expect("locked");
            let mut extra = package.extra;
            assert_eq!(extra.remove("fpm_source_dir"), Some(json!("src")));
            assert_eq!(json!(extra), want, "{manifest}");
        }
    }

    #[test]
    fn build_settings_that_cannot_be_read_fail() {
        for (manifest, want) in [
            (
                "[build]\nlink = [1]\n",
                "link of [build] is not a string or a list of strings",
            ),
            (
                "[library]\ninclude-dir = [\"../include\"]\n",
                "include-dir \"../include\" of [library] is not a directory below the package",
            ),
            (
                "[preprocess.cpp]\nmacros = \"A\"\n",
                "macros of [preprocess.cpp] is not a list of strings",
            ),
            (
                "[preprocess.cpp]\nmacros = [\"V={version}\"]\n",
                "macro \"V={version}\" of [preprocess.cpp] needs a version number in fpm.toml",
            ),
        ] {
            let error = lock_one(
                set(ONE_MANIFEST).path(),
                &[("demo-1/fpm.toml", manifest.as_bytes())],
            )
            .expect_err("refused");
            assert!(error.to_string().contains(want), "{error}");
        }
    }

    #[test]
    fn unsafe_or_oversized_archive_members_are_refused() {
        let error = read_archive(&tar_gz(&[("../fpm.toml", b"name = \"x\"\n")]), "fpm.toml")
            .expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
        let oversized = read_archive(
            &tar_gz(&[("top/fpm.toml", &vec![b'#'; 9 << 20])]),
            "fpm.toml",
        )
        .expect_err("oversized");
        assert!(oversized.to_string().contains("size cap"), "{oversized}");
    }
}
