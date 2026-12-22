#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, copy_executable, env_file, write};
    use std::env::consts::EXE_SUFFIX;
    use std::fs;
    use std::path::{self, Path, PathBuf};
    use std::process::{Command, Output};

    fn wrapper(root: &Path) -> PathBuf {
        let dir = root.join("musl_tools");
        fs::create_dir_all(&dir).expect("wrapper directory");
        let tool = dir.join(format!("ghc{EXE_SUFFIX}"));
        copy_executable(&env_file("DX_GHC_MUSL"), &tool);
        tool
    }

    fn write_config(root: &Path) {
        let tool = format!("ghc{EXE_SUFFIX}");
        write(
            &root.join("dx_ghc_musl.json"),
            serde_json::json!({
                "library_path": ["lib"],
                "loader": "lib/ld-musl",
                "tools": {(tool): ["-B{root}/lib"]},
            })
            .to_string(),
        );
    }

    fn run(tool: &Path) -> Output {
        Command::new(tool)
            .arg("--numeric-version")
            .run_output()
            .expect("run the wrapper")
    }

    #[cfg(unix)]
    #[test]
    fn a_wrapper_becomes_its_loader_and_passes_the_bindist_binary() {
        use dx_testing::{path_text, read, sidecar_named};

        let scratch = dx_test_scratch::tempdir("ghc-musl");
        let root = scratch.path();
        let loader = sidecar_named(&root.join("lib"), "ld-musl", "9.10.3\n", "warned\n", 7);
        write_config(root);
        let output = run(&wrapper(root));
        assert_exit_code(&output, 7);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "9.10.3\n");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "warned\n");
        let library_path = path_text(&root.join("lib"));
        assert_eq!(
            read(&loader.with_extension("args")),
            format!(
                "--library-path\n{library_path}\n{}\n-B{library_path}\n--numeric-version\n",
                path_text(&root.join("bin").join("ghc"))
            )
        );
    }

    #[cfg(not(unix))]
    #[test]
    fn a_wrapper_runs_its_loader_only_on_linux() {
        let scratch = dx_test_scratch::tempdir("ghc-musl");
        let root = scratch.path();
        write_config(root);
        let output = run(&wrapper(root));
        assert_exit_code(&output, 1);
        let loader = path::absolute(root).expect("root path").join("lib/ld-musl");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!(
                "ghc_musl: {} runs only on Linux exec hosts\n",
                loader.display()
            )
        );
    }

    #[test]
    fn a_wrapper_without_a_config_names_the_missing_file() {
        let scratch = dx_test_scratch::tempdir("ghc-musl");
        let output = run(&wrapper(scratch.path()));
        assert_exit_code(&output, 1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let config = path::absolute(scratch.path().join("dx_ghc_musl.json")).expect("config path");
        assert!(
            stderr.starts_with(&format!("ghc_musl: cannot read {}: ", config.display())),
            "{stderr}"
        );
    }
}
