use std::ffi::OsStr;
use std::fs;
use std::fs::DirEntry;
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
pub fn is_package_dir(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .any(|entry| is_package_marker(&entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    #[test]
    fn a_build_file_makes_a_package() {
        let dir = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::write(dir.path().join("BUILD.bazel"), "").expect("write");
        assert!(is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::write(dir_2.path().join("BUILD"), "").expect("write");
        assert!(is_package_dir(dir_2.path()));
    }

    #[test]
    fn a_build_directory_is_not_a_package() {
        let dir = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::create_dir_all(dir.path().join("BUILD")).expect("mkdir");
        fs::write(dir.path().join("BUILD/out.js"), "").expect("write");
        assert!(!is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::create_dir_all(dir_2.path().join("BUILD.bazel")).expect("mkdir");
        assert!(!is_package_dir(dir_2.path()));
    }

    #[test]
    fn a_case_variant_file_is_not_a_package() {
        let dir = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::write(dir.path().join("build"), "").expect("write");
        fs::write(dir.path().join("Build.bazel"), "").expect("write");
        assert!(!is_package_dir(dir.path()));
    }

    #[test]
    fn a_missing_dir_is_not_a_package() {
        let dir = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        assert!(!is_package_dir(&dir.path().join("gone")));
        assert!(!is_package_dir(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_count_only_when_they_reach_a_file() {
        let dir = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::write(dir.path().join("real.bzl"), "").expect("write");
        symlink("real.bzl", dir.path().join("BUILD")).expect("symlink");
        assert!(is_package_dir(dir.path()));
        let dir_2 = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        symlink("missing", dir_2.path().join("BUILD")).expect("symlink");
        assert!(!is_package_dir(dir_2.path()));
        let dir_3 = dx_test_scratch::scratch("dx-path-bazel-package-").expect("tempdir");
        fs::create_dir_all(dir_3.path().join("out")).expect("mkdir");
        symlink("out", dir_3.path().join("BUILD.bazel")).expect("symlink");
        assert!(!is_package_dir(dir_3.path()));
    }
}
