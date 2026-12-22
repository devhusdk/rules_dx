#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, copy_executable, env_file, stub_tool};
    use std::env::consts::EXE_SUFFIX;
    use std::process::Command;

    #[test]
    fn a_driver_name_runs_the_program_from_its_variable() {
        let dir = dx_test_scratch::tempdir("ocaml_driver");
        let program = stub_tool(dir.path(), "echo-args");
        for (name, variable, received) in [
            ("conda-ocaml-cc", "CONDA_OCAML_CC", "forwarded\n"),
            (
                "dx-ocaml-compile",
                "DX_OCAML_COMPILER",
                "-set-runtime-default\nstandard_library_default=/dx/root/lib/ocaml\nforwarded\n",
            ),
        ] {
            let driver = dir.path().join(format!("{name}{EXE_SUFFIX}"));
            copy_executable(&env_file("DX_OCAML_DUNE"), &driver);
            let output = Command::new(&driver)
                .arg("forwarded")
                .env_remove("DX_OCAML_LIB")
                .env(variable, &program)
                .run_output()
                .expect("run the driver");
            assert_exit_code(&output, 0);
            assert_eq!(output.stdout, received.as_bytes(), "{name}");
        }
    }
}
