#[cfg(test)]
mod tests {
    use dx_testing::env_files;
    use dx_testing_artifacts::elf;
    use std::path::{Path, PathBuf};
    use std::{env, fs};

    const LIBC: &[&str] = &[
        "libc.musl-aarch64.so.1",
        "libc.musl-x86_64.so.1",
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
        let libraries: Vec<PathBuf> = env_files(variable)
            .into_iter()
            .filter(|path| path.extension().is_some_and(|extension| extension == "so"))
            .collect();
        assert!(!libraries.is_empty(), "{variable} has no shared library");
        for path in libraries {
            assert_finds_the_libraries(&path);
        }
    }

    fn assert_finds_the_libraries(path: &Path) {
        let found =
            elf::dynamic(path).unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
        assert_names_no_machine_directory(path, &found);
        let bundled: Vec<&String> = found
            .needed
            .iter()
            .filter(|name| !LIBC.contains(&name.as_str()))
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
                resolve(path, &found.runpath, name)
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

    fn assert_names_no_machine_directory(path: &Path, found: &elf::Dynamic) {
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
    }

    fn solib_path(directory: &Path) -> PathBuf {
        directory
            .components()
            .skip_while(|part| !part.as_os_str().to_string_lossy().starts_with("_solib_"))
            .collect()
    }

    #[test]
    fn cabal_executable_ships_every_library_it_loads_in_its_runfiles() {
        let path = env_files("CABAL_EXECUTABLE").remove(0);
        // Why: the loader takes $ORIGIN of an executable from the path its links resolve to.
        let path = fs::canonicalize(path).unwrap();
        let found =
            elf::dynamic(&path).unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
        let bundled: Vec<&String> = found
            .needed
            .iter()
            .filter(|name| !LIBC.contains(&name.as_str()))
            .collect();
        assert!(
            bundled.iter().any(|name| name.starts_with("libgmp.so.")),
            "{} does not need GMP: {bundled:?}",
            path.display()
        );
        let runfiles = PathBuf::from(env::var_os("TEST_SRCDIR").unwrap()).join("_main");
        for name in bundled {
            let directory = resolve(&path, &found.runpath, name)
                .unwrap_or_else(|| panic!("{name} is not in {:?}", found.runpath));
            let shipped = runfiles.join(solib_path(&directory)).join(name);
            assert!(shipped.is_file(), "{} is not there", shipped.display());
        }
    }

    #[test]
    fn haskell_library_finds_the_libraries_of_ghc_in_its_runfiles() {
        assert_finds_the_libraries_of_ghc("LIBRARY");
    }

    fn assert_names_only_its_runfiles(variable: &str) {
        let libraries: Vec<PathBuf> = env_files(variable)
            .into_iter()
            .filter(|path| path.extension().is_some_and(|extension| extension == "so"))
            .collect();
        assert!(!libraries.is_empty(), "{variable} has no shared library");
        for path in libraries {
            let found = elf::dynamic(&path)
                .unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
            assert_names_no_machine_directory(&path, &found);
            let directory = resolve(&path, &found.runpath, "libgmp.so.10")
                .unwrap_or_else(|| panic!("libgmp.so.10 is not in {:?}", found.runpath));
            let runfiles = fs::canonicalize(env::var_os("TEST_SRCDIR").unwrap()).unwrap();
            assert!(
                directory.starts_with(runfiles),
                "{} is outside",
                directory.display()
            );
        }
    }

    #[test]
    fn haskell_library_names_no_directory_of_the_linking_machine() {
        assert_names_only_its_runfiles("LIBRARY");
    }

    #[test]
    fn cabal_library_names_no_directory_of_the_linking_machine() {
        assert_names_only_its_runfiles("CABAL_LIBRARY");
    }

    #[test]
    fn cabal_library_finds_the_libraries_of_ghc_in_its_runfiles() {
        assert_finds_the_libraries_of_ghc("CABAL_LIBRARY");
    }
}
