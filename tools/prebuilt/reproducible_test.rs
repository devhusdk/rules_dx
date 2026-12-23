#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_file, env_text};
    use std::process::{Command, Output};

    fn run(toy: &str) -> Output {
        let dir = dx_test_scratch::tempdir("reproducible");
        Command::new(env_file(&format!("DX_{toy}_TEST")))
            .env(
                "DX_REBUILT_IDENTICAL_MANIFEST",
                env_text(&format!("DX_{toy}_MANIFEST")),
            )
            .current_dir(dir.path())
            .run_output()
            .expect("run the test")
    }

    #[test]
    fn a_recipe_that_writes_its_output_path_fails_at_the_first_differing_byte_of_that_file() {
        let output = run("PATH_DEPENDENT");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{stderr}");
        let line = stderr
            .lines()
            .find_map(|line| line.strip_prefix("rebuilt_identical_check: differs from byte "))
            .unwrap_or_else(|| panic!("no differing byte: {stderr}"));
        let (offset, rest) = line.split_once(": ").expect("offset: file");
        let offset: usize = offset.parse().expect("the offset is a number");
        let file = env_text("DX_PATH_DEPENDENT_OUTPUT");
        assert!(rest.starts_with(&format!("{file} (")), "{stderr}");
        assert!(offset > "bazel-out/".len(), "{stderr}");
    }

    #[test]
    fn a_recipe_with_fixed_bytes_passes() {
        let output = run("FIXED");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
