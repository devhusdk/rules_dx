//! The clippy debt ledger well-formedness test crate.
#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    const BUILD: &str = "rust_library(name = \"kept\")\n";

    const CANONICAL: &str =
        "{\n  \"linux_x86_64\": {\n    \"kept\": {\n      \"clippy::panic\": 1\n    }\n  }\n}\n";

    fn checker() -> PathBuf {
        let key = env::var("DX_CLIPPY_FINDINGS").expect("DX_CLIPPY_FINDINGS must be set");
        dx_testing::rlocation(&key).expect("the checker must resolve from runfiles")
    }

    fn check(root: &Path) -> dx_testing::Run {
        let arg = dx_testing::path_text(root);
        dx_testing::run(&checker(), &["--ledgers", arg.as_str()], &[])
            .expect("the checker must start")
    }

    fn package(root: &Path, build: &str, ledger: &str) {
        dx_testing::write(&root.join("pkg/BUILD.bazel"), build);
        dx_testing::write(&root.join("pkg/clippy_debt.json"), ledger);
    }

    #[test]
    fn every_checked_in_ledger_is_in_its_generated_form_and_names_a_declared_target() {
        let source = dx_testing::rules_dx_source().expect("the checkout must resolve");
        let run = check(&source);
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
    }

    #[test]
    fn a_ledger_in_its_generated_form_that_names_a_declared_target_passes() {
        let root = dx_testing::scratch_dir("ledgers_pass");
        package(&root, BUILD, CANONICAL);
        let run = check(&root);
        assert_eq!(run.status.code(), Some(0i32), "stderr:\n{}", run.stderr);
    }

    #[test]
    fn a_ledger_that_is_not_in_its_generated_form_fails() {
        let root = dx_testing::scratch_dir("ledgers_format");
        package(
            &root,
            BUILD,
            "{\"linux_x86_64\": {\"kept\": {\"clippy::panic\": 1}}}",
        );
        let run = check(&root);
        assert_eq!(run.status.code(), Some(1i32), "stderr:\n{}", run.stderr);
        assert!(
            run.stderr.contains("is not in the form"),
            "stderr:\n{}",
            run.stderr
        );
    }

    #[test]
    fn a_ledger_in_a_package_that_declares_none_of_its_targets_fails() {
        let root = dx_testing::scratch_dir("ledgers_stale");
        package(&root, "load(\"//x:y.bzl\", \"z\")\n", CANONICAL);
        let run = check(&root);
        assert_eq!(run.status.code(), Some(1i32), "stderr:\n{}", run.stderr);
        assert!(
            run.stderr
                .contains("names no target its BUILD.bazel declares"),
            "stderr:\n{}",
            run.stderr
        );
    }

    #[test]
    fn a_ledger_without_a_build_file_fails() {
        let root = dx_testing::scratch_dir("ledgers_no_build");
        package(&root, BUILD, CANONICAL);
        fs::remove_file(root.join("pkg/BUILD.bazel")).expect("the build file must be removable");
        let run = check(&root);
        assert_eq!(run.status.code(), Some(1i32), "stderr:\n{}", run.stderr);
        assert!(
            run.stderr.contains("has no BUILD.bazel"),
            "stderr:\n{}",
            run.stderr
        );
    }
}
