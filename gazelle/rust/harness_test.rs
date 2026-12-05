//! Tests the Rust gazelle harness.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn workspace(prefix: &str) -> dx_test_scratch::TempDir {
        dx_test_scratch::scratch(prefix).unwrap()
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parents");
        }
        fs::write(&path, text.as_bytes()).expect("write");
    }

    fn run_gazelle(root: &Path, extra_env: &[(&str, &str)]) -> dx_testing::Run {
        let bin = dx_testing::env_file("DX_GAZELLE_BIN");
        let repo = format!("-repo_root={}", root.display());
        Command::new(&bin)
            .args([repo.as_str()])
            .envs(extra_env.iter().copied())
            .current_dir(root)
            .output()
            .map(|output| dx_testing::Run {
                status: output.status,
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
            .expect("gazelle must execute")
    }

    fn generated_builds(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let entries = fs::read_dir(&dir).expect("read workspace dir");
            for entry in entries {
                let child = entry.expect("workspace entry");
                let path = child.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.file_name().and_then(|name| name.to_str()) == Some("BUILD.bazel") {
                    let rel = path.strip_prefix(root).expect("rel").to_path_buf();
                    let bytes = fs::read(&path).expect("read build file");
                    out.push((rel, bytes));
                }
            }
        }
        out.sort();
        out
    }

    fn assert_unchanged(path: &Path, before: Option<&[u8]>, what: &str) {
        match before {
            None => assert!(
                !path.exists(),
                "{what}: failed generation wrote {}",
                path.display()
            ),
            Some(bytes) => assert_eq!(
                fs::read(path).expect("read build file").as_slice(),
                bytes,
                "{what}: failed generation rewrote {}",
                path.display()
            ),
        }
    }

    #[test]
    fn failure_case() {
        let scratch = workspace("gazelle-failure-");
        let root = scratch.path();
        write(root, "WORKSPACE", "");
        write(root, "crate/src/lib.rs", "use missing_crate::Thing;\n");

        let first = run_gazelle(root, &[]);
        assert!(!first.status.success(), "unresolved import must fail");
        assert!(
            first
                .combined()
                .contains("unresolved import \"missing_crate\""),
            "missing actionable unresolved-import diagnostic\n{}",
            first.combined()
        );
        assert!(
            !first.combined().contains("panic") && !first.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            first.combined()
        );
        assert!(
            !root.join("crate/BUILD.bazel").exists() && !root.join("crate/BUILD").exists(),
            "failed generation wrote a BUILD file"
        );

        write(
            root,
            "BUILD.bazel",
            "# gazelle:dx_ignore_import rust missing_crate\n",
        );
        let allowed = run_gazelle(root, &[]);
        assert!(
            allowed.status.success(),
            "exact inherited ignore must permit generation\n{}",
            allowed.combined()
        );
        assert!(
            root.join("crate/BUILD.bazel").is_file(),
            "exact inherited ignore did not permit generation"
        );

        write(root, "crate/src/lib.rs", "pub fn current() {}\n");
        fs::remove_file(root.join("crate/BUILD.bazel")).expect("remove build");
        let stale = run_gazelle(root, &[]);
        assert!(
            !stale.status.success()
                && stale
                    .combined()
                    .contains("stale # gazelle:dx_ignore_import"),
            "stale ignore did not fail\n{}",
            stale.combined()
        );
        assert!(
            !stale.combined().contains("panic") && !stale.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            stale.combined()
        );
        assert_unchanged(&root.join("crate/BUILD.bazel"), None, "stale ignore");

        fs::remove_file(root.join("BUILD.bazel")).expect("remove root build");
        let intended = root.join("intended.json");
        let bad_mode = run_gazelle(
            root,
            &[
                ("DX_GENERATE_MODE", "print"),
                ("DX_GENERATE_INTENDED", intended.to_string_lossy().as_ref()),
            ],
        );
        assert!(!bad_mode.status.success(), "bad DX_GENERATE_MODE must fail");
        assert!(
            bad_mode
                .combined()
                .contains("must be \"check\" or \"default\""),
            "missing actionable mode diagnostic\n{}",
            bad_mode.combined()
        );
        assert!(
            !bad_mode.combined().contains("panic") && !bad_mode.combined().contains("goroutine"),
            "failure printed Go panic text\n{}",
            bad_mode.combined()
        );
        assert!(!intended.exists(), "bad mode wrote intended output");
        assert_unchanged(&root.join("crate/BUILD.bazel"), None, "bad mode");

        let good_mode = run_gazelle(root, &[]);
        assert!(
            good_mode.status.success(),
            "default mode must pass\n{}",
            good_mode.combined()
        );
        assert!(
            root.join("crate/BUILD.bazel").is_file(),
            "default mode did not write crate/BUILD.bazel"
        );
    }

    #[test]
    fn idempotent_case() {
        let scratch = workspace("gazelle-idempotent-");
        let root = scratch.path();
        write(root, "WORKSPACE", "");
        write(
            root,
            "crate/src/lib.rs",
            "pub fn current() {}\n\n#[test]\nfn works() {}\n",
        );
        write(root, "crate/src/main.rs", "fn main() {}\n");
        write(root, "crate/tests/smoke.rs", "#[test]\nfn smoke() {}\n");

        let first = run_gazelle(root, &[]);
        assert!(
            first.status.success(),
            "first generation must pass\n{}",
            first.combined()
        );
        let first_builds = generated_builds(root);
        let second = run_gazelle(root, &[]);
        assert!(
            second.status.success(),
            "second generation must pass\n{}",
            second.combined()
        );
        assert_eq!(
            first_builds,
            generated_builds(root),
            "repository generation is not idempotent"
        );
    }
}
