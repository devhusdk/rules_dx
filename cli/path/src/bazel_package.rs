use std::ffi::OsStr;
use std::fs;
use std::fs::DirEntry;
use std::io::{self, ErrorKind};
use std::path::Path;

pub const PACKAGE_FILES: [&str; 2] = ["BUILD.bazel", "BUILD"];

#[must_use]
#[inline]
pub fn is_package_marker(entry: &DirEntry) -> bool {
    let name = entry.file_name();
    PACKAGE_FILES
        .iter()
        .any(|marker| name == OsStr::new(marker))
        && fs::metadata(entry.path()).is_ok_and(|meta| meta.is_file())
}

#[inline]
pub fn package_file(dir: &Path) -> io::Result<Option<&'static str>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut found = [false; PACKAGE_FILES.len()];
    for entry in entries {
        let entry = entry?;
        for (name, seen) in PACKAGE_FILES.iter().zip(&mut found) {
            *seen |= entry.file_name() == OsStr::new(name) && is_package_marker(&entry);
        }
    }
    Ok(PACKAGE_FILES
        .into_iter()
        .zip(found)
        .find_map(|(name, seen)| seen.then_some(name)))
}

#[must_use]
#[inline]
pub fn is_package_dir(dir: &Path) -> bool {
    matches!(package_file(dir), Ok(Some(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn a_build_file_makes_a_package() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::write(dir.path().join("BUILD.bazel"), "").expect("write");
        assert!(is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::write(dir_2.path().join("BUILD"), "").expect("write");
        assert!(is_package_dir(dir_2.path()));
    }

    #[test]
    fn a_build_directory_is_not_a_package() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::create_dir_all(dir.path().join("BUILD")).expect("mkdir");
        fs::write(dir.path().join("BUILD/out.js"), "").expect("write");
        assert!(!is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::create_dir_all(dir_2.path().join("BUILD.bazel")).expect("mkdir");
        assert!(!is_package_dir(dir_2.path()));
    }

    #[test]
    fn the_package_file_is_the_one_bazel_reads() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::create_dir_all(dir.path().join("build")).expect("mkdir");
        assert_eq!(package_file(dir.path()).expect("read"), None);
        let dir_2 = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::write(dir_2.path().join("BUILD"), "").expect("write");
        assert_eq!(package_file(dir_2.path()).expect("read"), Some("BUILD"));
        fs::write(dir_2.path().join("BUILD.bazel"), "").expect("write");
        assert_eq!(
            package_file(dir_2.path()).expect("read"),
            Some("BUILD.bazel")
        );
    }

    #[test]
    fn a_case_variant_file_is_not_a_package() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::write(dir.path().join("build"), "").expect("write");
        fs::write(dir.path().join("Build.bazel"), "").expect("write");
        assert!(!is_package_dir(dir.path()));
    }

    #[test]
    fn a_missing_dir_is_not_a_package() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        assert!(!is_package_dir(&dir.path().join("gone")));
        assert!(!is_package_dir(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_count_only_when_they_reach_a_file() {
        let dir = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::write(dir.path().join("real.bzl"), "").expect("write");
        symlink("real.bzl", dir.path().join("BUILD")).expect("symlink");
        assert!(is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::tempdir("dx-path-bazel-package-");
        symlink("missing", dir_2.path().join("BUILD")).expect("symlink");
        assert!(!is_package_dir(dir_2.path()));
        let dir_3 = dx_test_scratch::tempdir("dx-path-bazel-package-");
        fs::create_dir_all(dir_3.path().join("out")).expect("mkdir");
        symlink("out", dir_3.path().join("BUILD.bazel")).expect("symlink");
        assert!(!is_package_dir(dir_3.path()));
    }
}
