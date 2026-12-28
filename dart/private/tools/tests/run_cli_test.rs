#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::assert_exit_code;
    use dx_testing::env_file;
    use serde_json as _;
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    fn copy_files(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap_or_else(|error| panic!("mkdir: {error}"));
        for entry in fs::read_dir(from).unwrap_or_else(|error| panic!("read_dir: {error}")) {
            let path = entry
                .unwrap_or_else(|error| panic!("entry: {error}"))
                .path();
            if path.is_file() {
                let name = path.file_name().expect("file name");
                let _bytes = fs::copy(&path, to.join(name))
                    .unwrap_or_else(|error| panic!("copy {}: {error}", path.display()));
            }
        }
    }

    #[test]
    fn dart_runs_a_program_with_only_its_declared_files() {
        let scratch = dx_test_scratch::tempdir("dart-run");
        let dart = env_file("DART");
        let bin = scratch.path().join("sdk/bin");
        copy_files(dart.parent().expect("bin"), &bin);
        let program = scratch.path().join("hello.dart");
        fs::write(&program, "void main() => print('hello');\n")
            .unwrap_or_else(|error| panic!("write: {error}"));
        let home = scratch.path().join("home");
        fs::create_dir_all(&home).unwrap_or_else(|error| panic!("mkdir: {error}"));
        let mut command = Command::new(bin.join(dart.file_name().expect("file name")));
        let _cleared = command.env_clear();
        let out = dx_testing::hermetic_env(&mut command, &home)
            .env("DART_SUPPRESS_ANALYTICS", "true")
            .arg(&program)
            .run_output()
            .unwrap_or_else(|error| panic!("spawn: {error}"));
        assert_exit_code(&out, 0);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "hello");
    }
}
