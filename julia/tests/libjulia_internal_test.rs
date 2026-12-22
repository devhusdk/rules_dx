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

    const PREFIX: &str = "libjulia-internal.so.";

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

    fn built() -> PathBuf {
        dx_testing::env_rootpaths("DX_LIBJULIA_INTERNAL")
            .into_iter()
            .find(|path| path.file_name().starts_with(PREFIX))
            .expect("built library in DX_LIBJULIA_INTERNAL")
            .resolve()
    }

    fn library() -> String {
        built()
            .file_name()
            .expect("library file name")
            .to_string_lossy()
            .into_owned()
    }

    fn major_minor_alias() -> String {
        let library = library();
        let (alias, _patch) = library.rsplit_once('.').expect("versioned library name");
        alias.to_owned()
    }

    fn shipped() -> PathBuf {
        julia_root().join("lib/julia").join(library())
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
    fn links_like_the_shipped_library() {
        let ours = dynamic(&built());
        let theirs = dynamic(&shipped());
        assert_eq!(ours.soname, theirs.soname);
        assert_eq!(ours.needed, theirs.needed);
        assert_eq!(ours.versions, theirs.versions);
        let missing: Vec<_> = theirs.exports.difference(&ours.exports).collect();
        let extra: Vec<_> = ours.exports.difference(&theirs.exports).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "exported symbols differ: missing {missing:?}, extra {extra:?}"
        );
    }

    #[test]
    fn julia_starts_on_the_built_library() {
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
        let library = library();
        copy(&built(), &private.join(&library));
        for alias in ["libjulia-internal.so".to_owned(), major_minor_alias()] {
            symlink(&library, private.join(alias)).expect("link library alias");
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
        let run = dx_testing::run(
            &tree.join("bin/julia"),
            &[
                "--startup-file=no",
                "-e",
                "using Libdl; println(1 + 1); foreach(println, filter(p -> occursin(\"libjulia-internal\", p), Libdl.dllist()))",
            ],
            &[],
        )
        .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let mut lines = run.stdout.lines();
        assert_eq!(lines.next(), Some("2"), "stdout: {}", run.stdout);
        let loaded: Vec<_> = lines.collect();
        let expected = fs::canonicalize(private.join(&library)).expect("resolve scratch library");
        assert!(
            loaded
                .iter()
                .any(|path| fs::canonicalize(path).ok().as_deref() == Some(expected.as_path())),
            "loaded {loaded:?}, expected {}",
            expected.display()
        );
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
        let run = dx_testing::run(
            &toolchain_julia(),
            &[
                "--startup-file=no",
                &driver.to_string_lossy(),
                &root.to_string_lossy(),
                package,
                heap_target_increment,
            ],
            &[("DX_TICKS", ticks)],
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

    #[test]
    fn the_registered_toolchain_runs_on_the_built_library() {
        let julia = toolchain_julia();
        let run = dx_testing::run(
            &julia,
            &[
                "--startup-file=no",
                "-e",
                "using Libdl; foreach(println, filter(p -> occursin(\"libjulia-internal\", p), Libdl.dllist()))",
            ],
            &[],
        )
        .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let loaded: Vec<_> = run.stdout.lines().collect();
        let (Some(path), 1) = (loaded.first(), loaded.len()) else {
            panic!("expected one libjulia-internal, loaded {loaded:?}");
        };
        let resolved =
            fs::canonicalize(path).unwrap_or_else(|error| panic!("resolve {path}: {error}"));
        let julia_exe = fs::canonicalize(&julia).expect("resolve toolchain julia");
        let root = julia_exe
            .parent()
            .and_then(Path::parent)
            .expect("julia lives in <root>/bin");
        assert_eq!(resolved, root.join("lib/julia").join(library()));
        let shipped = fs::read(shipped()).expect("read shipped library");
        let ours = fs::read(&resolved).expect("read loaded library");
        assert!(
            ours != shipped,
            "julia loaded the shipped library from {path}"
        );
        assert_eq!(dynamic(&resolved).exports, dynamic(&built()).exports);
    }
}
