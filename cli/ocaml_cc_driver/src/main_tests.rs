#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, copy_executable, env_file};
    use std::env::consts::EXE_SUFFIX;
    use std::process::Command;

    #[test]
    fn a_driver_name_runs_the_tool_from_its_variable() {
        let dir = dx_test_scratch::tempdir("ocaml_driver");
        let driver = dir.path().join(format!("conda-ocaml-cc{EXE_SUFFIX}"));
        let dune = env_file("DX_OCAML_DUNE");
        copy_executable(&dune, &driver);
        let output = Command::new(&driver)
            .arg("other")
            .env_remove("DX_OCAML_LIB")
            .env("CONDA_OCAML_CC", &dune)
            .run_output()
            .expect("run the driver");
        assert_exit_code(&output, 2);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("ocaml_dune:"), "{stderr}");
    }
}
