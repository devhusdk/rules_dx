#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    const GREETING: &str = "hello simulator\n";

    fn variable(name: &str) -> String {
        env::var(name).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn assert_writable(name: &str) {
        let path = PathBuf::from(variable(name)).join(format!("dx_simulator_test_{name}"));
        fs::write(&path, GREETING)
            .unwrap_or_else(|error| panic!("{name}: write {}: {error}", path.display()));
        let written = read(&path);
        fs::remove_file(&path)
            .unwrap_or_else(|error| panic!("{name}: remove {}: {error}", path.display()));
        assert_eq!(written, GREETING);
    }

    #[test]
    fn the_env_attribute_reaches_the_test() {
        assert_eq!(variable("DX_GREETING"), "hello env");
    }

    #[test]
    fn a_runfile_opens_through_the_runfiles_directory() {
        let path = PathBuf::from(variable("RUNFILES_DIR")).join(variable("DX_GREETING_KEY"));
        assert_eq!(read(&path), GREETING);
    }

    #[test]
    fn a_runfile_opens_from_the_working_directory() {
        let here = env::current_dir().unwrap_or_else(|error| panic!("working directory: {error}"));
        assert_eq!(read(&here.join(variable("DX_GREETING_PATH"))), GREETING);
    }

    #[test]
    fn home_is_the_private_directory_bazel_sets() {
        assert_eq!(variable("HOME"), variable("TEST_TMPDIR"));
        assert_writable("HOME");
    }

    #[test]
    fn tmpdir_is_writable() {
        assert_writable("TMPDIR");
    }

    #[test]
    fn path_is_the_one_bazel_sets() {
        let path = variable("PATH");
        assert_eq!(
            env::split_paths(&path).next(),
            Some(PathBuf::from(".")),
            "{path}"
        );
    }
}
