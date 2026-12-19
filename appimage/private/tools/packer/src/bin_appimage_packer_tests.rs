#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, copy_executable, env_file};
    use std::process::Command;

    #[test]
    fn the_file_command_is_refused() {
        let dir = dx_test_scratch::tempdir("appimage_file");
        let file = dir.path().join(appimage_packer::FILE_COMMAND);
        copy_executable(&env_file("DX_APPIMAGE_PACKER"), &file);
        let output = Command::new(&file)
            .arg("app")
            .run_output()
            .expect("run file");
        assert_exit_code(&output, 2);
        assert_eq!(output.stdout, b"");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("set ARCH"), "{stderr}");
    }
}
