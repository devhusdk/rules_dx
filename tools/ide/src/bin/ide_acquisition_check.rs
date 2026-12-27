use dx_testing::CommandExt as _;
use std::env;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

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
        .run_output()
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

fn check_from_env(suffix: &str) -> Result<(), String> {
    let var = |name: &str| {
        let key = format!("{name}{suffix}");
        env::var(&key).map_err(|err| format!("{key}: {err}"))
    };
    let bin = var("DX_IDE_BIN")?;
    let expected = var("DX_IDE_EXPECTED")?;
    let args = var("DX_IDE_ARGS").unwrap_or_default();
    check_one_env(&bin, &expected, &args, &[])
}

fn run() -> Result<(), String> {
    check_from_env("")?;
    if env::var_os("DX_IDE_BIN_TWO").is_some() {
        check_from_env("_TWO")?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            writeln!(io::stderr().lock(), "{message}").unwrap_or_default();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::check_one_env;
    use std::env;
    use std::io::{self, Write as _};

    const FAKE_ARGS: &str = "--exact tests::fake_tool --nocapture";

    #[test]
    fn fake_tool() -> Result<(), String> {
        match env::var("DX_IDE_FAKE_TOOL").as_deref() {
            Ok("fail") => {
                writeln!(io::stdout(), "v9").map_err(|err| err.to_string())?;
                Err("fake tool fails after printing its version".to_owned())
            }
            Ok(_) => writeln!(io::stdout(), "v9").map_err(|err| err.to_string()),
            Err(_) => Ok(()),
        }
    }

    fn check_fake(expected: &str, mode: &str) -> Result<(), String> {
        let exe = env::current_exe().unwrap();
        check_one_env(
            exe.to_str().unwrap(),
            expected,
            FAKE_ARGS,
            &[("DX_IDE_FAKE_TOOL", mode)],
        )
    }

    #[test]
    fn expected_word_is_accepted() {
        check_fake("v9", "pass").unwrap();
    }

    #[test]
    fn missing_word_is_rejected() {
        let err = check_fake("v10", "pass").unwrap_err();
        assert!(err.contains("missing v10"), "unexpected error: {err}");
    }

    #[test]
    fn nonzero_exit_is_rejected() {
        let err = check_fake("v9", "fail").unwrap_err();
        assert!(err.contains("code 101"), "unexpected error: {err}");
    }
}
