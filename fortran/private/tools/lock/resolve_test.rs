use toml as _;

#[cfg(test)]
mod tests {

    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_families::hub;
    use dx_lock::{Download, Error, Lock, Outcome, Package, Spec};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use fortran_lock::{Fpm, read_archive};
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
    fn a_branch_dependency_fails() {
        let dir = set(&MANIFEST.replace("tag = \"v1.2.0\"", "branch = \"main\""));
        let error = lock(dir.path(), &Archives::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("fsparse must pin its git source with tag or rev"),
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
                .contains("fsparse is not supported; only git dependencies are"),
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
