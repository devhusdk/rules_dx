#[cfg(test)]
mod tests {

    use core::fmt::Write as _;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn walk(dir: &Path, into: &mut Vec<PathBuf>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
                .path();
            let kind = fs::symlink_metadata(&path)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
                .file_type();
            if kind.is_dir() {
                walk(&path, into);
            }
            into.push(path);
        }
    }

    fn is_symlink(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    }

    fn listing(paths: &[&PathBuf]) -> String {
        let mut text = String::new();
        for path in paths {
            writeln!(text, "{}", path.display()).expect("write to a string");
        }
        text
    }

    #[test]
    fn the_sdk_holds_regular_files_and_flat_frameworks() {
        let declared = dx_testing::env_file("DX_MACOS_SYSROOT");
        let sysroot = fs::canonicalize(&declared)
            .unwrap_or_else(|error| panic!("{}: {error}", declared.display()));
        let frameworks = sysroot.join("System/Library/Frameworks");
        for file in [
            sysroot.join("usr/include/pthread.h"),
            frameworks
                .join("CoreServices.framework/Frameworks/CarbonCore.framework/Headers/Threads.h"),
            frameworks.join("Foundation.framework/Headers/Foundation.h"),
            frameworks.join("Foundation.framework/Foundation.tbd"),
        ] {
            assert!(
                file.is_file() && !is_symlink(&file),
                "{} is not a regular file",
                file.display()
            );
        }

        let mut all = Vec::new();
        walk(&sysroot, &mut all);
        let links: Vec<&PathBuf> = all.iter().filter(|path| is_symlink(path)).collect();
        assert!(
            links.is_empty(),
            "{}symlinks remain in {}",
            listing(&links),
            sysroot.display()
        );

        let versions: Vec<&PathBuf> = all
            .iter()
            .filter(|path| path.starts_with(&frameworks))
            .filter(|path| {
                let text = path.to_string_lossy().replace('\\', "/");
                text.contains(".framework/Versions/")
                    && !path.is_dir()
                    && path.extension().is_none_or(|extension| extension != "tbd")
            })
            .collect();
        assert!(
            versions.is_empty(),
            "{}Versions entries other than .tbd stubs remain in {}",
            listing(&versions),
            frameworks.display()
        );
    }

    #[test]
    fn a_link_in_the_sdk_package_is_a_copy_of_its_target() {
        let sysroot = dx_testing::env_file("DX_MACOS_SYSROOT");
        let include = sysroot.join("usr/include");
        let frameworks = sysroot.join("System/Library/Frameworks");
        for (copy, target) in [
            (include.join("pthread.h"), include.join("pthread/pthread.h")),
            (
                include.join("libxml2/libxml/tree.h"),
                include.join("libxml/tree.h"),
            ),
            (
                frameworks.join("Kernel.framework/Headers/AssertMacros.h"),
                include.join("AssertMacros.h"),
            ),
            (
                frameworks.join("Foundation.framework/Versions/C/Foundation.tbd"),
                frameworks.join("Foundation.framework/Foundation.tbd"),
            ),
        ] {
            let content =
                fs::read(&target).unwrap_or_else(|error| panic!("{}: {error}", target.display()));
            assert!(!content.is_empty(), "{} is empty", target.display());
            assert!(
                fs::read(&copy).unwrap_or_else(|error| panic!("{}: {error}", copy.display()))
                    == content,
                "{} differs from {}",
                copy.display(),
                target.display()
            );
        }
    }
}
