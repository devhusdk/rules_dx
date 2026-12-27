#[cfg(test)]
mod tests {
    use dx_testing::env_files;
    use dx_testing_artifacts::elf;
    use std::path::{Path, PathBuf};
    use std::{env, fs};

    const GLIBC: &[&str] = &[
        "libc.so.6",
        "libdl.so.2",
        "libm.so.6",
        "libpthread.so.0",
        "librt.so.1",
        "libutil.so.1",
    ];

    fn resolve(library: &Path, runpath: &[String], needed: &str) -> Option<PathBuf> {
        let origin = library.parent()?.to_str()?;
        runpath
            .iter()
            .filter_map(|entry| fs::canonicalize(entry.replace("$ORIGIN", origin)).ok())
            .find(|directory| directory.join(needed).exists())
    }

    fn assert_finds_the_libraries_of_ghc(variable: &str) {
        let path = env_files(variable)
            .into_iter()
            .find(|path| path.extension().is_some_and(|extension| extension == "so"))
            .unwrap_or_else(|| panic!("{variable} has no shared library"));
        let found =
            elf::dynamic(&path).unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
        assert_eq!(found.rpath, Vec::<String>::new());
        let absolute: Vec<&String> = found
            .runpath
            .iter()
            .filter(|entry| !entry.starts_with("$ORIGIN"))
            .collect();
        assert_eq!(
            absolute,
            Vec::<&String>::new(),
            "{} names a directory of the machine that linked it",
            path.display()
        );
        let bundled: Vec<&String> = found
            .needed
            .iter()
            .filter(|name| !GLIBC.contains(&name.as_str()))
            .collect();
        for library in ["libHSbase-", "libgmp.so."] {
            assert!(
                bundled.iter().any(|name| name.starts_with(library)),
                "{} does not need {library}: {bundled:?}",
                path.display()
            );
        }
        let runfiles = fs::canonicalize(env::var_os("TEST_SRCDIR").unwrap()).unwrap();
        let missing: Vec<&&String> = bundled
            .iter()
            .filter(|name| {
                resolve(&path, &found.runpath, name)
                    .is_none_or(|directory| !directory.starts_with(&runfiles))
            })
            .collect();
        assert_eq!(
            missing,
            Vec::<&&String>::new(),
            "{} does not find these in its runfiles through {:?}",
            path.display(),
            found.runpath
        );
    }

    #[test]
    fn haskell_library_finds_the_libraries_of_ghc_in_its_runfiles() {
        assert_finds_the_libraries_of_ghc("LIBRARY");
    }

    #[test]
    fn cabal_library_finds_the_libraries_of_ghc_in_its_runfiles() {
        assert_finds_the_libraries_of_ghc("CABAL_LIBRARY");
    }
}
