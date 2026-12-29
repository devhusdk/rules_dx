#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn python(args: &[&str]) -> dx_testing::Run {
        dx_testing::must(
            dx_testing::run(&dx_testing::env_file("DX_PYTHON"), args, &[]),
            "run Python",
        )
    }

    fn install(test: &str, patch: &str) -> (dx_testing::Run, PathBuf) {
        let root = dx_testing::scratch_dir(test);
        for (path, content) in [
            ("src/pkg/__init__.py", ""),
            ("src/pkg/empty.py", ""),
            ("src/pkg/dated.py", "VALUE = 1\n"),
            ("src/pkg/moved.py", "# one\n# two\nVALUE = 1\n"),
            (
                "src/pkg-1.0.dist-info/METADATA",
                "Metadata-Version: 2.1\nName: pkg\nVersion: 1.0\n",
            ),
            (
                "src/pkg-1.0.dist-info/WHEEL",
                "Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
            ),
            ("src/pkg-1.0.dist-info/RECORD", ""),
        ] {
            drop(dx_testing::write_at(&root, path, content));
        }
        let arg = |path: &Path| dx_testing::path_text(path);
        let wheel = arg(&root.join("pkg-1.0-py3-none-any.whl"));
        dx_testing::assert_success(&python(&[
            "-m",
            "zipfile",
            "-c",
            &wheel,
            &arg(&root.join("src/pkg")),
            &arg(&root.join("src/pkg-1.0.dist-info")),
        ]));
        let into = root.join("out");
        let run = python(&[
            &arg(&dx_testing::env_file("DX_TOOL")),
            "--into",
            &arg(&into),
            "--wheel",
            &wheel,
            "--python-version",
            "3.0",
            "--patch-strip",
            "1",
            "--patch",
            &arg(&dx_testing::write_at(&root, "fix.patch", patch)),
        ]);
        (run, into.join("lib/python3.0/site-packages/pkg"))
    }

    fn files(package: &Path) -> Vec<String> {
        let mut names: Vec<_> = dx_testing::must(std::fs::read_dir(package), "list the package")
            .map(|entry| {
                dx_testing::must(entry, "read the entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name != "__pycache__")
            .collect();
        names.sort();
        names
    }

    #[test]
    fn empty_files_are_added_and_deleted() {
        let (run, package) = install(
            "empty",
            "diff --git a/pkg/added.py b/pkg/added.py
new file mode 100644
index 0000000..e69de29
diff --git a/pkg/empty.py b/pkg/empty.py
deleted file mode 100644
index e69de29..0000000
",
        );
        dx_testing::assert_success(&run);
        assert_eq!(
            files(&package),
            ["__init__.py", "added.py", "dated.py", "moved.py"]
        );
    }

    #[test]
    fn file_dated_to_the_epoch_is_deleted() {
        let (run, package) = install(
            "dated",
            "--- a/pkg/dated.py\t2026-01-01 00:00:00.000000000 +0000
+++ b/pkg/dated.py\t1970-01-01 00:00:00.000000000 +0000
@@ -1 +0,0 @@
-VALUE = 1
",
        );
        dx_testing::assert_success(&run);
        assert_eq!(files(&package), ["__init__.py", "empty.py", "moved.py"]);
    }

    #[test]
    fn patch_with_windows_line_ends_applies_to_a_moved_hunk() {
        let (run, package) = install(
            "windows",
            "--- a/pkg/moved.py\r\n+++ b/pkg/moved.py\r\n@@ -1 +1 @@\r\n-VALUE = 1\r\n+VALUE = 2\r\n",
        );
        dx_testing::assert_success(&run);
        assert_eq!(
            dx_testing::read(&package.join("moved.py")),
            "# one\n# two\nVALUE = 2\n"
        );
    }

    #[test]
    fn quoted_path_is_an_error() {
        let (run, _) = install(
            "quoted",
            "--- /dev/null\n+++ \"b/pkg/\\303\\246.py\"\n@@ -0,0 +1 @@\n+VALUE = 1\n",
        );
        dx_testing::assert_exit_code(&run, 1);
        assert!(run.stderr.contains("patch quotes a path"), "{}", run.stderr);
    }
}
