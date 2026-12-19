#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_deploy_tools::Env;
use std::env;
use std::io::{self, Write as _};
use std::process;

fn run(argv: &[String], env: Env) -> i32 {
    let parsed = match dx_install_tools::parse_args(argv) {
        Ok(parsed) => parsed,
        Err(error) => {
            if error.0.starts_with("usage:") {
                drop(writeln!(io::stdout().lock(), "{error}"));
                return 0;
            }
            drop(writeln!(io::stderr().lock(), "{error}"));
            return 1;
        }
    };
    match dx_install_tools::verify(&parsed, &dx_install_tools::SystemVerifier::new(env)) {
        Ok(text) => {
            drop(write!(io::stdout().lock(), "{text}"));
            0
        }
        Err(diagnostic) => {
            drop(writeln!(io::stderr().lock(), "{diagnostic}"));
            1
        }
    }
}

fn main() {
    process::exit(run(&env::args().collect::<Vec<_>>(), Env::process()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn help_exits_zero_and_a_bad_flag_exits_one() {
        assert_eq!(run(&argv(&["dx_verify", "--help"]), Env::default()), 0);
        assert_eq!(run(&argv(&["dx_verify", "--bogus"]), Env::default()), 1);
    }

    #[test]
    fn the_exit_code_follows_the_cosign_verdict() {
        let scratch = dx_test_scratch::tempdir("dx-verify-main");
        let binary = scratch.path().join("dx");
        fs::write(&binary, b"dx").unwrap();
        let bundle = scratch.path().join("dx.bundle");
        fs::write(&bundle, b"{}").unwrap();
        let accepts = dx_testing::sidecar_tool(&scratch.path().join("accepts"), "", "", 0);
        let rejects = dx_testing::sidecar_tool(&scratch.path().join("rejects"), "", "", 1);
        let args = argv(&[
            "dx_verify",
            "--binary",
            binary.to_str().unwrap(),
            "--bundle",
            bundle.to_str().unwrap(),
            "--identity",
            "ID",
            "--issuer",
            "ISS",
        ]);
        for (cosign, code) in [(accepts, 0), (rejects, 1)] {
            let env = Env::from([("DX_VERIFY_COSIGN", cosign.to_str().unwrap())]);
            assert_eq!(run(&args, env), code, "{}", cosign.display());
        }
    }
}
