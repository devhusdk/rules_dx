#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, env_file, env_text};
    use std::process::Command;

    #[test]
    fn the_binary_exits_with_the_code_and_names_the_output() {
        let dir = dx_test_scratch::tempdir("binary_exit");
        let args = env_text("DX_BINARY_ARGS");
        let code: i32 = env_text("DX_BINARY_EXIT_CODE")
            .parse()
            .expect("the exit code is a number");
        let wanted = env_text("DX_BINARY_OUTPUT");
        let output = Command::new(env_file("DX_BINARY"))
            .args(args.lines())
            .current_dir(dir.path())
            .run_output()
            .expect("run the binary");
        assert_exit_code(&output, code);
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(printed.contains(&wanted), "{printed}");
    }
}
