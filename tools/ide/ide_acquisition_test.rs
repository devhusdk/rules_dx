//! Crate root.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::io::{self, Write as _};
    use std::process::Command;

    fn check_one_env(
        bin_rel: &str,
        expected: &str,
        args: &str,
        envs: &[(&str, &str)],
    ) -> Result<(), String> {
        let binary = dx_testing::resolve_runfiles(bin_rel);
        let arg_list: Vec<&str> = args.split_whitespace().collect();
        let output = Command::new(&binary)
            .args(&arg_list)
            .envs(envs.iter().copied())
            .output()
            .map_err(|err| format!("ide binary {} must execute: {err}", binary.display()))?;
        let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
        combined.push_str(&String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            return Err(format!(
                "ide binary {} exited with {}\n{combined}",
                binary.display(),
                output
                    .status
                    .code()
                    .map_or_else(|| "a signal".to_owned(), |code| format!("code {code}")),
            ));
        }
        if !combined.contains(expected) {
            return Err(format!(
                "ide acquisition missing {expected} from {}\n{combined}",
                binary.display(),
            ));
        }
        Ok(())
    }

    fn check_one(bin_rel: &str, expected: &str, args: &str) -> Result<(), String> {
        check_one_env(bin_rel, expected, args, &[])
    }

    #[test]
    fn ide_acquisition_answers_version() {
        let bin = env::var("DX_IDE_BIN").expect("DX_IDE_BIN must name the ide binary");
        let expected =
            env::var("DX_IDE_EXPECTED").expect("DX_IDE_EXPECTED must hold the version prefix");
        let args = env::var("DX_IDE_ARGS").unwrap_or_default();
        check_one(&bin, &expected, &args).unwrap();
        if let Ok(bin_two) = env::var("DX_IDE_BIN_TWO") {
            let expected_two = env::var("DX_IDE_EXPECTED_TWO")
                .expect("DX_IDE_EXPECTED_TWO must be set with BIN_TWO");
            let args_two = env::var("DX_IDE_ARGS_TWO").unwrap_or_default();
            check_one(&bin_two, &expected_two, &args_two).unwrap();
        }
    }

    #[test]
    fn fake_tool() -> Result<(), String> {
        if env::var_os("DX_IDE_FAKE_TOOL").is_some() {
            writeln!(io::stdout(), "v9").map_err(|err| err.to_string())?;
            return Err("fake tool fails after printing its version".to_owned());
        }
        Ok(())
    }

    #[test]
    fn nonzero_exit_is_rejected() {
        let exe = env::current_exe().unwrap();
        let err = check_one_env(
            exe.to_str().unwrap(),
            "v9",
            "--exact tests::fake_tool --nocapture",
            &[("DX_IDE_FAKE_TOOL", "1")],
        )
        .unwrap_err();
        assert!(err.contains("code 101"), "unexpected error: {err}");
    }
}
