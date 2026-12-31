#[cfg(test)]
mod tests {
    use dx_testing::{
        CommandExt as _, assert_exit_code, copy_executable, env_file, path_text, read,
        sidecar_named, write,
    };
    use std::env;
    use std::env::consts::EXE_SUFFIX;
    use std::process::Command;

    #[test]
    fn the_launcher_passes_the_command_line_and_the_exit_code_of_nvcc() {
        let scratch = dx_test_scratch::tempdir("nvcc-msvc");
        let nvcc = sidecar_named(&scratch.path().join("bin"), "nvcc", "", "refused\n", 7);
        let output = Command::new(env_file("DX_NVCC_MSVC"))
            .arg("--")
            .arg(&nvcc)
            .args(["-c", "a.cu"])
            .run_output()
            .expect("run the launcher");
        assert_exit_code(&output, 7);
        assert_eq!(String::from_utf8_lossy(&output.stderr), "refused\n");
        assert_eq!(read(&nvcc.with_extension("args")), "-c\na.cu\n");
    }

    #[test]
    fn a_front_end_reads_marked_input() {
        let system = env::join_paths(["sys", "both"]).expect("directories");
        for (name, variable) in [("cicc", "DX_NVCC_CICC"), ("cudafe++", "DX_NVCC_CUDAFE")] {
            let scratch = dx_test_scratch::tempdir("nvcc-msvc");
            let root = scratch.path();
            let real = sidecar_named(&root.join("real"), name, "", "", 3);
            let tool = root.join(format!("{name}{EXE_SUFFIX}"));
            copy_executable(&env_file("DX_NVCC_MSVC"), &tool);
            let input = root.join("a.cpp4.ii");
            write(
                &input,
                "#line 1 \"a.cu\"\n#line 1 \"sys\\\\vector\"\n#line 1 \"both\\\\b.h\"\nint a;\n",
            );
            let output = Command::new(&tool)
                .args(["--m64", &path_text(&input)])
                .env(variable, &real)
                .env("DX_NVCC_SYSTEM_INCLUDES", &system)
                .env("DX_NVCC_USER_INCLUDES", "both")
                .run_output()
                .expect("run the front end");
            assert_exit_code(&output, 3);
            assert_eq!(
                read(&input),
                "#line 1 \"a.cu\"\n# 1 \"sys\\\\vector\" 3\n#line 1 \"both\\\\b.h\"\nint a;\n",
                "{name}"
            );
            assert_eq!(
                read(&real.with_extension("args")),
                format!("--m64\n{}\n", path_text(&input)),
                "{name}"
            );
        }
    }
}
