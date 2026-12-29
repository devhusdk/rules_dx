use std::collections::HashMap;
use std::path::Path;

use super::ResolveError;
use super::types::QueryFailure;
use dx_atomic_fs::path_io::PathIoError;
use dx_module_bazel::IgnoredDirs;
use dx_path::bazel_package;

#[derive(Default)]
pub(crate) struct PackageCache {
    ignored: Option<IgnoredDirs>,
    is_package: HashMap<String, bool>,
}

impl PackageCache {
    fn ignored(&mut self, workspace: &Path) -> Result<IgnoredDirs, PathIoError> {
        if let Some(ignored) = &self.ignored {
            return Ok(ignored.clone());
        }
        let ignored = IgnoredDirs::read(workspace)?;
        self.ignored = Some(ignored.clone());
        Ok(ignored)
    }

    fn enclosing(
        &mut self,
        workspace: &Path,
        rel: &str,
        ignored: &IgnoredDirs,
    ) -> Option<(String, String)> {
        let mut dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        loop {
            if !ignored.ignores(dir) && self.is_package(workspace, dir) {
                let in_package = if dir.is_empty() {
                    rel.to_owned()
                } else {
                    rel.get(dir.len().saturating_add(1)..)
                        .unwrap_or_default()
                        .to_owned()
                };
                return Some((dir.to_owned(), in_package));
            }
            if dir.is_empty() {
                return None;
            }
            dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }

    pub(crate) fn file_label(
        &mut self,
        workspace: &Path,
        rel: &str,
        scope: &str,
    ) -> Result<String, ResolveError> {
        let ignored = self.ignored(workspace).map_err(|error| {
            ResolveError::query(
                scope,
                QueryFailure::Prepare {
                    detail: error.to_string(),
                },
            )
        })?;
        match self.enclosing(workspace, rel, &ignored) {
            Some((package, in_package)) => {
                if package.is_empty() {
                    Ok(format!("//:{in_package}"))
                } else {
                    Ok(format!("//{package}:{in_package}"))
                }
            }
            None => Err(ResolveError::NotAPackage {
                scope: scope.to_owned(),
            }),
        }
    }
    fn is_package(&mut self, workspace: &Path, dir: &str) -> bool {
        if let Some(hit) = self.is_package.get(dir) {
            return *hit;
        }
        let base = if dir.is_empty() {
            workspace.to_path_buf()
        } else {
            workspace.join(dir)
        };
        let found = bazel_package::is_package_dir(&base);
        self.is_package.extend([(dir.to_owned(), found)]);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::write;

    #[test]
    fn file_label_uses_nearest_enclosing_package() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-packages-nearest-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "pkg/BUILD.bazel", "").unwrap();
        write(&workspace, "pkg/sub/BUILD.bazel", "").unwrap();
        let mut cache = PackageCache::default();
        assert_eq!(
            cache
                .file_label(&workspace, "pkg/sub/a.py", "pkg/sub/a.py")
                .expect("label"),
            "//pkg/sub:a.py",
        );
        assert_eq!(
            cache
                .file_label(&workspace, "pkg/a.py", "pkg/a.py")
                .expect("label"),
            "//pkg:a.py",
        );
    }

    #[test]
    fn a_directory_that_repo_bazel_ignores_is_no_package() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-packages-ignored-");
        let workspace = scratch.path();
        let repo = "ignore_directories([\"**/repo\"])\n";
        write(workspace, "REPO.bazel", repo).unwrap();
        write(workspace, "pkg/BUILD.bazel", "").unwrap();
        write(workspace, "pkg/repo/BUILD.bazel", "").unwrap();
        write(workspace, "pkg/repo/sub/BUILD.bazel", "").unwrap();
        for (file, label) in [
            ("pkg/repo/a.py", "//pkg:repo/a.py"),
            ("pkg/repo/sub/a.py", "//pkg:repo/sub/a.py"),
        ] {
            let got = PackageCache::default().file_label(workspace, file, file);
            assert_eq!(got, Ok(label.to_owned()));
        }
        write(workspace, "REPO.bazel", "ignore_directories(").unwrap();
        let broken = PackageCache::default().file_label(workspace, "pkg/a.py", "pkg/a.py");
        assert!(matches!(broken, Err(ResolveError::QueryFailed { .. })));
    }

    #[test]
    fn file_label_maps_root_and_reports_missing_package() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-packages-root-missing-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "top.py", "x = 1\n").unwrap();
        let mut cache = PackageCache::default();
        assert_eq!(
            cache
                .file_label(&workspace, "top.py", "top.py")
                .expect("label"),
            "//:top.py",
        );
        let scratch_second = dx_test_scratch::tempdir("dx-resolve-packages-missing-");
        let workspace_second = scratch_second.path().to_path_buf();
        write(&workspace_second, "pkg/a.py", "x = 1\n").unwrap();
        let mut cache_second = PackageCache::default();
        assert!(matches!(
            cache_second.file_label(&workspace_second, "pkg/a.py", "pkg/a.py"),
            Err(ResolveError::NotAPackage { scope: ref _scope })
        ));
    }

    #[test]
    fn file_label_skips_build_directories() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-packages-build-dir-");
        let workspace = scratch.path().to_path_buf();
        write(&workspace, "BUILD.bazel", "").unwrap();
        write(&workspace, "web/src/app.ts", "").unwrap();
        write(&workspace, "web/BUILD/bundle.js", "").unwrap();
        let mut cache = PackageCache::default();
        assert_eq!(
            cache
                .file_label(&workspace, "web/src/app.ts", "web/src/app.ts")
                .expect("label"),
            "//:web/src/app.ts",
        );
        let scratch_second = dx_test_scratch::tempdir("dx-resolve-packages-build-dir-only-");
        let workspace_second = scratch_second.path().to_path_buf();
        write(&workspace_second, "pkg/BUILD/out.js", "").unwrap();
        write(&workspace_second, "pkg/a.py", "x = 1\n").unwrap();
        let mut cache_second = PackageCache::default();
        assert!(matches!(
            cache_second.file_label(&workspace_second, "pkg/a.py", "pkg/a.py"),
            Err(ResolveError::NotAPackage { scope: ref _scope })
        ));
    }

    #[test]
    fn file_label_ignores_build_contents() {
        let scratch = dx_test_scratch::tempdir("dx-resolve-packages-contents-");
        let workspace = scratch.path().to_path_buf();
        write(
            &workspace,
            "pkg/BUILD.bazel",
            "this is not valid starlark ((((",
        )
        .unwrap();
        write(&workspace, "pkg/a.py", "x = 1\n").unwrap();
        let mut cache = PackageCache::default();
        assert_eq!(
            cache
                .file_label(&workspace, "pkg/a.py", "pkg/a.py")
                .expect("label"),
            "//pkg:a.py",
        );
    }
}
