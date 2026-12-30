#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use dx_deploy_tools::Env;
    use dx_deploy_tools::signing::{CosignPin, check_pin};
    use dx_testing::CommandExt as _;
    use dx_testing::env_file;
    use dx_testing::exit_codes::stderr;
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::process::Output;

    const IDENTITY: &str = "https://github.com/dx-test/release.yml@refs/heads/main";
    const ISSUER: &str = "https://token.actions.githubusercontent.com";
    const UNREACHABLE_SIGNING_CONFIG: &str = r#"{
  "mediaType": "application/vnd.dev.sigstore.signingconfig.v0.2+json",
  "caUrls": [{"url": "http://127.0.0.1:1", "majorApiVersion": 1, "validFor": {"start": "2024-01-01T00:00:00Z"}, "operator": "test"}],
  "rekorTlogUrls": [{"url": "http://127.0.0.1:1", "majorApiVersion": 1, "validFor": {"start": "2024-01-01T00:00:00Z"}, "operator": "test"}],
  "rekorTlogConfig": {"selector": "ANY"},
  "tsaConfig": {}
}"#;
    const UNSIGNED_IDENTITY_TOKEN: &str = "eyJhbGciOiJub25lIn0.eyJzdWIiOiJ4IiwiaXNzIjoiaHR0cHM6Ly9pc3N1ZXIuZXhhbXBsZSIsImF1ZCI6InNpZ3N0b3JlIn0.sig";

    fn cosign() -> String {
        dx_testing::path_text(&env_file("DX_COSIGN_BIN"))
    }

    fn fixture(name: &str) -> PathBuf {
        let anchor = env_file("DX_COSIGN_FIXTURES");
        anchor.parent().expect("fixture dir").join(name)
    }

    fn run(argv: &[String]) -> Output {
        Command::new(&argv[0])
            .args(&argv[1..])
            .run_output()
            .expect("spawn cosign")
    }

    #[cfg(not(windows))]
    fn trusting_cosign(scratch: &Path) -> PathBuf {
        let wrapper = scratch.join("cosign-fixture-trust");
        let mut exports = String::new();
        for (key, value) in dx_testing::hermetic_vars(scratch) {
            writeln!(exports, "export {key}='{}'", value.display()).expect("write to string");
        }
        let script = format!(
            "#!/bin/sh\n{exports}exec '{}' \"$@\" --certificate-chain '{}' --insecure-ignore-tlog --insecure-ignore-sct\n",
            cosign(),
            fixture("ca.pem").display()
        );
        dx_testing::executable_script(&wrapper, &script);
        wrapper
    }

    #[cfg(windows)]
    fn trusting_cosign(scratch: &Path) -> PathBuf {
        let wrapper = scratch.join("cosign-fixture-trust.cmd");
        let mut exports = String::new();
        for (key, value) in dx_testing::hermetic_vars(scratch) {
            writeln!(exports, "set \"{key}={}\"", value.display()).expect("write to string");
        }
        let script = format!(
            "@echo off\n{exports}\"{}\" %* --certificate-chain \"{}\" --insecure-ignore-tlog --insecure-ignore-sct\n",
            cosign().replace('/', "\\"),
            fixture("ca.pem").display()
        );
        dx_testing::executable_script(&wrapper, &script);
        wrapper
    }

    fn verify(identity: &str, issuer: &str, subject: &Path) -> Result<String, String> {
        let scratch = dx_test_scratch::tempdir("cosign_verify");
        let scratch = scratch.path();
        let wrapper = trusting_cosign(scratch);
        let bundle = fixture("artifact.bundle");
        let argv: Vec<String> = [
            "dx_verify",
            "--binary",
            dx_testing::path_text(subject).as_str(),
            "--bundle",
            dx_testing::path_text(&bundle).as_str(),
            "--identity",
            identity,
            "--issuer",
            issuer,
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let parsed = dx_install_tools::parse_args(&argv).expect("parse dx_verify args");
        let env = Env::from([("DX_VERIFY_COSIGN", wrapper)]);
        dx_install_tools::verify(&parsed, &dx_install_tools::SystemVerifier::new(env))
            .map_err(|diagnostic| diagnostic.to_string())
    }

    #[test]
    fn pinned_cosign_passes_the_check_before_signing() {
        let version = env::var("DX_COSIGN_VERSION").expect("DX_COSIGN_VERSION");
        let sha256 = env::var("DX_COSIGN_SHA256").expect("DX_COSIGN_SHA256");
        check_pin(&CosignPin::new(&cosign(), &version, &sha256)).expect("pinned cosign");
    }

    #[test]
    fn valid_signature_verifies() {
        let stdout = verify(IDENTITY, ISSUER, &fixture("artifact.bin")).expect("verify");
        assert!(stdout.contains("cosign publisher-identity OK"), "{stdout}");
    }

    #[test]
    fn tampered_bytes_fail() {
        let scratch = dx_test_scratch::tempdir("cosign_tamper");
        let scratch = scratch.path();
        let tampered = scratch.join("artifact.bin");
        let mut bytes = fs::read(fixture("artifact.bin")).expect("read");
        bytes.extend_from_slice(b"tampered");
        fs::write(&tampered, bytes).expect("write");
        let error = verify(IDENTITY, ISSUER, &tampered).expect_err("tampered bytes");
        assert!(error.contains("cosign verification failed"), "{error}");
    }

    #[test]
    fn wrong_identity_fails() {
        let error = verify(
            "https://github.com/evil/x.yml@refs/heads/main",
            ISSUER,
            &fixture("artifact.bin"),
        )
        .expect_err("wrong identity");
        assert!(error.contains("cosign verification failed"), "{error}");
    }

    #[test]
    fn wrong_issuer_fails() {
        let error = verify(IDENTITY, "https://issuer.example", &fixture("artifact.bin"))
            .expect_err("wrong issuer");
        assert!(error.contains("cosign verification failed"), "{error}");
    }

    #[test]
    fn sign_blob_argv_parses_with_pinned_cosign() {
        let scratch = dx_test_scratch::tempdir("cosign_sign");
        let scratch = scratch.path();
        let bundle = scratch.join("out.bundle");
        let signing_config = scratch.join("signing_config.json");
        fs::write(&signing_config, UNREACHABLE_SIGNING_CONFIG).expect("write signing config");
        let token = scratch.join("identity_token");
        fs::write(&token, UNSIGNED_IDENTITY_TOKEN).expect("write identity token");
        let mut argv = dx_release_tools::signing_sign_argv(
            &cosign(),
            fixture("artifact.bin").to_str().expect("utf8"),
            bundle.to_str().expect("utf8"),
        );
        drop(argv.splice(
            2..2,
            [
                format!("--identity-token={}", token.display()),
                format!("--signing-config={}", signing_config.display()),
            ],
        ));
        let output = run(&argv);
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("http://127.0.0.1:1/api/v2/signingCert"),
            "{}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("unknown flag"),
            "{}",
            stderr(&output)
        );
        assert!(
            !stderr(&output).contains("unknown shorthand"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn unsupported_flags_are_rejected_by_pinned_cosign() {
        let mut sign = dx_release_tools::signing_sign_argv(&cosign(), "a", "b");
        sign.insert(2, "--certificate-identity=x".to_owned());
        let output = run(&sign);
        assert!(
            stderr(&output).contains("unknown flag: --certificate-identity"),
            "{}",
            stderr(&output)
        );

        let mut verify_argv = dx_install_tools::cosign_argv(
            &cosign(),
            &fixture("artifact.bundle"),
            IDENTITY,
            ISSUER,
            &fixture("artifact.bin"),
        );
        let position = verify_argv
            .iter()
            .position(|arg| arg == "--certificate-oidc-issuer")
            .expect("issuer flag");
        verify_argv[position] = "--certificate-issuer".to_owned();
        let verify_output = run(&verify_argv);
        assert!(
            stderr(&verify_output).contains("unknown flag: --certificate-issuer"),
            "{}",
            stderr(&verify_output)
        );
    }
}
