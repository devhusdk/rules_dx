//! Resolves fpm dependencies against fixture archives.

use toml as _;

#[cfg(test)]
mod tests {

    use dx_archive::gzip;
    use dx_archive_testing::RawTar;
    use dx_families::hub;
    use dx_lock::{Args, Download, Error, Outcome, run};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use dx_testing::{env_file, snapshot_diff};
    use fpm_lock::{Fpm, read_archive};
    use std::fs;
    use std::path::Path;
    use tempfile::{TempDir, tempdir};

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

    fn set(manifest: &str) -> TempDir {
        let family = hub("fpm").expect("fpm is registered");
        let dir = tempdir().expect("set directory");
        fs::write(dir.path().join(&family.manifest), manifest).expect("manifest");
        dir
    }

    fn lock(dir: &Path, archives: &Archives) -> Result<Outcome, Error> {
        let family = hub("fpm").expect("fpm is registered");
        let spec = Fpm::spec(family);
        run(
            &spec,
            &Args {
                dir: dir.to_owned(),
                check: false,
                upgrade: Vec::new(),
            },
            &Fpm::new(&spec, archives),
            &NoFetch,
        )
    }

    #[test]
    fn pinned_archives_write_the_golden_lock() {
        let dir = set(MANIFEST);
        let archives = Archives::new();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.0.asked(), [FSPARSE, STDLIB]);
        let family = hub("fpm").expect("fpm is registered");
        let actual = dir.path().join(family.lock.as_deref().expect("lock"));
        snapshot_diff(
            &env_file("GOLDEN"),
            &actual,
            Some("fortran/private/tools/lock/testdata/golden.lock.json"),
        )
        .expect("the lock matches the golden");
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

    fn tar_gz(name: &str, data: &[u8]) -> Vec<u8> {
        let mut writer = RawTar::new();
        writer.add_file(name, data).expect("append");
        gzip(&writer.finish().expect("tar")).expect("tar.gz")
    }

    #[test]
    fn unsafe_or_oversized_archive_members_are_refused() {
        let error = read_archive(&tar_gz("../fpm.toml", b"name = \"x\"\n"), "fpm.toml")
            .expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
        let oversized = read_archive(&tar_gz("top/fpm.toml", &vec![b'#'; 9 << 20]), "fpm.toml")
            .expect_err("oversized");
        assert!(oversized.to_string().contains("size cap"), "{oversized}");
    }
}
