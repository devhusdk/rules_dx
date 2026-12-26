extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use object::elf;
    use object::read::elf::{Dyn as _, ElfFile64, FileHeader as _};
    use object::{Object as _, ObjectSymbol as _};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::{env, fs};

    const LIBRARIES: [(&str, &str); 2] = [
        ("libjulia-codegen", "DX_LIBJULIA_CODEGEN"),
        ("libjulia-internal", "DX_LIBJULIA_INTERNAL"),
    ];

    struct Dynamic {
        exports: BTreeSet<String>,
        needed: BTreeSet<String>,
        soname: Option<String>,
        versions: BTreeSet<String>,
    }

    fn julia() -> PathBuf {
        let rel = env::var("DX_JULIA").expect("DX_JULIA must be set");
        dx_testing::resolve_runfiles(&rel)
    }

    fn julia_root() -> PathBuf {
        let exe = fs::canonicalize(julia()).expect("resolve julia");
        exe.parent()
            .and_then(Path::parent)
            .expect("julia lives in <root>/bin")
            .to_path_buf()
    }

    struct Library {
        stem: &'static str,
        built: PathBuf,
        name: String,
    }

    impl Library {
        fn all() -> Vec<Self> {
            LIBRARIES
                .into_iter()
                .map(|(stem, variable)| {
                    let prefix = format!("{stem}.so.");
                    let built = dx_testing::env_rootpaths(variable)
                        .into_iter()
                        .find(|path| path.file_name().starts_with(&prefix))
                        .unwrap_or_else(|| panic!("no built library in {variable}"))
                        .resolve();
                    let name = built
                        .file_name()
                        .expect("library file name")
                        .to_string_lossy()
                        .into_owned();
                    Self { stem, built, name }
                })
                .collect()
        }

        fn shipped(&self) -> PathBuf {
            julia_root().join("lib/julia").join(&self.name)
        }

        fn aliases(&self) -> [String; 2] {
            let (major_minor, _patch) = self.name.rsplit_once('.').expect("versioned library name");
            [format!("{}.so", self.stem), major_minor.to_owned()]
        }
    }

    fn loaded(julia: &Path, library: &Library) -> PathBuf {
        let program = format!(
            "using Libdl; println(1 + 1); foreach(println, filter(p -> occursin(\"{}\", p), Libdl.dllist()))",
            library.stem
        );
        let run = dx_testing::run(julia, &["--startup-file=no", "-e", &program], &[])
            .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let lines: Vec<_> = run.stdout.lines().collect();
        let &[sum, path] = lines.as_slice() else {
            panic!("expected a sum and one {}, got {lines:?}", library.stem);
        };
        assert_eq!(sum, "2");
        fs::canonicalize(path).unwrap_or_else(|error| panic!("resolve {path}: {error}"))
    }

    fn dynamic(path: &Path) -> Dynamic {
        let data =
            fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        let file = ElfFile64::<object::Endianness>::parse(&*data).expect("parse ELF");
        let endian = file.endian();
        let sections = file
            .elf_header()
            .sections(endian, &*data)
            .expect("section table");
        let mut soname = None;
        let mut needed = BTreeSet::new();
        if let Some((entries, link)) = sections.dynamic(endian, &*data).expect("dynamic section") {
            let strings = sections
                .strings(endian, &*data, link)
                .expect("dynamic strings");
            for entry in entries {
                let tag = entry.tag32(endian);
                if tag != Some(elf::DT_NEEDED) && tag != Some(elf::DT_SONAME) {
                    continue;
                }
                let raw = entry.string(endian, strings).expect("dynamic string");
                let name = String::from_utf8_lossy(raw).into_owned();
                if tag == Some(elf::DT_SONAME) {
                    soname = Some(name);
                } else {
                    needed.extend([name]);
                }
            }
        }
        let mut versions = BTreeSet::new();
        let verdef = sections.gnu_verdef(endian, &*data).expect("verdef section");
        if let Some((mut verdefs, link)) = verdef {
            let strings = sections
                .strings(endian, &*data, link)
                .expect("verdef strings");
            while let Some((_, mut auxs)) = verdefs.next().expect("verdef entry") {
                if let Some(aux) = auxs.next().expect("verdaux entry") {
                    let name = aux.name(endian, strings).expect("version name");
                    versions.extend([String::from_utf8_lossy(name).into_owned()]);
                }
            }
        }
        let exports = file
            .dynamic_symbols()
            .filter(|symbol| !symbol.is_undefined() && symbol.is_global())
            .map(|symbol| symbol.name().expect("symbol name").to_owned())
            .collect();
        Dynamic {
            exports,
            needed,
            soname,
            versions,
        }
    }

    #[test]
    fn libraries_link_like_the_shipped_ones() {
        for library in Library::all() {
            let ours = dynamic(&library.built);
            let theirs = dynamic(&library.shipped());
            assert_eq!(ours.soname, theirs.soname);
            assert_eq!(ours.needed, theirs.needed);
            assert_eq!(ours.versions, theirs.versions);
            let missing: Vec<_> = theirs.exports.difference(&ours.exports).collect();
            let extra: Vec<_> = ours.exports.difference(&theirs.exports).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{}: exported symbols differ: missing {missing:?}, extra {extra:?}",
                library.name
            );
        }
    }

    #[test]
    fn julia_starts_on_the_built_libraries() {
        let root = julia_root();
        let scratch = dx_test_scratch::tempdir("libjulia_internal");
        let tree = scratch.path().join("julia");
        let copy = |from: &Path, to: &Path| {
            fs::create_dir_all(to.parent().expect("parent")).expect("mkdir");
            fs::copy(from, to).map_or_else(
                |error| panic!("copy {}: {error}", from.display()),
                |_bytes| (),
            );
        };
        for listed in fs::read_dir(root.join("bin")).expect("read bin") {
            let entry = listed.expect("bin entry");
            copy(&entry.path(), &tree.join("bin").join(entry.file_name()));
        }
        for listed in fs::read_dir(root.join("lib")).expect("read lib") {
            let entry = listed.expect("lib entry");
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("libjulia.so") {
                copy(&entry.path(), &tree.join("lib").join(&name));
            }
        }
        let private = tree.join("lib/julia");
        fs::create_dir_all(&private).expect("mkdir lib/julia");
        let libraries = Library::all();
        for library in &libraries {
            copy(&library.built, &private.join(&library.name));
            for alias in library.aliases() {
                symlink(&library.name, private.join(alias)).expect("link library alias");
            }
        }
        for listed in fs::read_dir(root.join("lib/julia")).expect("read lib/julia") {
            let entry = listed.expect("lib/julia entry");
            let target = private.join(entry.file_name());
            if !target.exists() {
                symlink(entry.path(), target).expect("link lib/julia entry");
            }
        }
        for listed in fs::read_dir(&root).expect("read root") {
            let entry = listed.expect("root entry");
            let target = tree.join(entry.file_name());
            if !target.exists() {
                symlink(entry.path(), target).expect("link root entry");
            }
        }
        for library in &libraries {
            let expected =
                fs::canonicalize(private.join(&library.name)).expect("resolve scratch library");
            assert_eq!(loaded(&tree.join("bin/julia"), library), expected);
        }
    }

    fn toolchain_julia() -> PathBuf {
        let rel = env::var("DX_TOOLCHAIN_JULIA").expect("DX_TOOLCHAIN_JULIA must be set");
        dx_testing::rlocation(&rel).unwrap_or_else(|error| panic!("runfile {rel}: {error}"))
    }

    fn package_image(
        root: &Path,
        package: &str,
        heap_target_increment: &str,
        ticks: &str,
    ) -> (u64, Vec<Vec<u8>>) {
        let rel = env::var("DX_PACKAGE_IMAGE").expect("DX_PACKAGE_IMAGE must be set");
        let driver = dx_testing::resolve_runfiles(&rel);
        let cpu_target = env::var("DX_JULIA_CPU_TARGET").expect("DX_JULIA_CPU_TARGET must be set");
        let run = dx_testing::run(
            &toolchain_julia(),
            &[
                "--startup-file=no",
                &driver.to_string_lossy(),
                &root.to_string_lossy(),
                package,
                heap_target_increment,
            ],
            &[("DX_TICKS", ticks), ("JULIA_CPU_TARGET", &cpu_target)],
        )
        .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let mut lines = run.stdout.lines();
        let measured = lines
            .next()
            .and_then(|line| line.parse().ok())
            .unwrap_or_else(|| panic!("package's number first, stdout: {}", run.stdout));
        let images = lines
            .map(|path| fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}")))
            .collect();
        (measured, images)
    }

    #[test]
    fn package_images_do_not_depend_on_when_the_collector_runs() {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (few, rare) = package_image(scratch.path(), "Churn", "4M", "0");
        let (many, frequent) = package_image(scratch.path(), "Churn", "1M", "0");
        assert!(few < many, "collections: {few} at 4M, {many} at 1M");
        assert!(!rare.is_empty(), "no package image written");
        assert!(rare == frequent, "package images differ");
    }

    #[test]
    fn package_images_do_not_depend_on_times_or_old_memory() {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (short_box, short) = package_image(scratch.path(), "Leftover", "4M", "0200");
        let (long_box, long) = package_image(scratch.path(), "Leftover", "4M", "4095");
        assert_eq!(short_box, long_box, "bytes allocated to box a UInt64");
        assert!(!short.is_empty(), "no package image written");
        assert!(short == long, "package images differ");
    }

    fn assert_independent_of_addresses(package: &str, one: &str, other: &str) {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (one_order, one_image) = package_image(scratch.path(), package, "4M", one);
        let (other_order, other_image) = package_image(scratch.path(), package, "4M", other);
        let moved = (one_order ^ other_order).count_ones();
        assert!(
            moved >= 16,
            "only {moved} of 63 neighbours swap their order"
        );
        assert!(!one_image.is_empty(), "no package image written");
        assert!(one_image == other_image, "package images differ");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_constants() {
        assert_independent_of_addresses("Placed", "1", "-64");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_code_instances() {
        assert_independent_of_addresses("Listed", "1", "2");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_cloned_functions() {
        assert_independent_of_addresses("Cloned", "-90000", "1");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_basic_blocks() {
        assert_independent_of_addresses("Ended", "-90000", "1");
    }

    #[test]
    fn the_registered_toolchain_runs_on_the_built_libraries() {
        let julia = toolchain_julia();
        let julia_exe = fs::canonicalize(&julia).expect("resolve toolchain julia");
        let root = julia_exe
            .parent()
            .and_then(Path::parent)
            .expect("julia lives in <root>/bin");
        for library in Library::all() {
            let resolved = loaded(&julia, &library);
            assert_eq!(resolved, root.join("lib/julia").join(&library.name));
            let shipped = fs::read(library.shipped()).expect("read shipped library");
            let ours = fs::read(&resolved).expect("read loaded library");
            assert!(ours != shipped, "julia loaded the shipped {}", library.name);
            assert_eq!(dynamic(&resolved).exports, dynamic(&library.built).exports);
        }
    }
}
