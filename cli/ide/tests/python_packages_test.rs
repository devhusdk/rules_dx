#[cfg(test)]
mod tests {
    use dx_error::DxError;
    use dx_ide::{Failed, Runner};
    use dx_testing::{assert_success, path_text, resolve_runfiles, run};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    const IMPORTS: &str = "import sys; sys.path.insert(0, sys.argv[1]); import click, coverage, pytest, pytest_benchmark; print(click.__file__)";

    struct Built;

    fn runfiles_of(variable: &str) -> Vec<PathBuf> {
        std::env::var(variable)
            .expect("the test sets it")
            .split_whitespace()
            .map(resolve_runfiles)
            .collect()
    }

    impl Runner for Built {
        fn aquery(&self, expr: &str) -> Result<String, DxError> {
            Err(DxError::failure(expr))
        }

        fn build(&self, _labels: &[String]) -> Result<Vec<PathBuf>, DxError> {
            Ok(runfiles_of("DX_PYTHON"))
        }

        fn build_label(&self, _label: &str) -> Result<Vec<PathBuf>, DxError> {
            Ok(runfiles_of("DX_INSTALL_DIRS"))
        }

        fn execution_root(&self) -> Result<PathBuf, DxError> {
            Err(DxError::failure("unused"))
        }

        fn query(&self, _expr: &str) -> Result<Vec<String>, DxError> {
            Ok(vec!["//:all_groups".to_owned()])
        }
    }

    #[test]
    fn the_built_packages_import_from_the_linked_directory() {
        let scratch = dx_test_scratch::tempdir("dx-ide-py-");
        let root = scratch.path();
        dx_test_scratch::write_file(
            root,
            "uv.lock",
            "version = 1\n[[package]]\nname = \"click\"\nversion = \"8\"\nsource = { registry = \"x\" }\n",
        );
        let extensions = BTreeSet::from([".py".to_owned()]);
        let report = dx_ide::refresh(
            root,
            &extensions,
            &BTreeSet::new(),
            &Built,
            Failed::Keep,
            &|_plugins| {},
        )
        .expect("refresh");
        assert_eq!(report.failed, []);
        assert_eq!(dx_ide::missing_outputs(root), Vec::<String>::new());
        let site = root.join(dx_ide::IDE_DIR).join("python/site-packages");
        let python = runfiles_of("DX_PYTHON").remove(0);
        let site_text = path_text(&site);
        let args = ["-I", "-B", "-c", IMPORTS, &site_text];
        let output = run(&python, &args, &[]).expect("python runs");
        assert_success(&output);
        assert!(output.stdout.contains("site-packages"), "{}", output.stdout);
        scratch.close().expect("cleanup");
    }
}
