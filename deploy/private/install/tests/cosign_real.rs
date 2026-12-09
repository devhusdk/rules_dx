//! The cosign real crate.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
#[cfg(test)]
mod tests {
    use dx_testing::env_file;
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
            .output()
            .expect("spawn cosign")
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn trusting_cosign(scratch: &Path) -> PathBuf {
        let wrapper = scratch.join("cosign-fixture-trust");
        let script = format!(
            "#!/bin/sh\nexec '{}' \"$@\" --certificate-chain '{}' --insecure-ignore-tlog --insecure-ignore-sct\n",
            cosign(),
            fixture("ca.pem").display()
        );
        dx_testing::executable_script(&wrapper, &script);
        wrapper
    }

    fn verify(identity: &str, issuer: &str, subject: &Path) -> Output {
        let scratch = dx_test_scratch::scratch("cosign_verify").unwrap();
        let scratch = scratch.path();
        let wrapper = trusting_cosign(scratch);
        let dx_verify = env_file("DX_VERIFY_BIN");
        Command::new(dx_verify)
            .env("DX_VERIFY_COSIGN", wrapper)
            .arg("--binary")
            .arg(subject)
            .arg("--bundle")
            .arg(fixture("artifact.bundle"))
            .args(["--identity", identity, "--issuer", issuer])
            .output()
            .expect("spawn dx_verify")
    }

    #[test]
    fn pinned_cosign_reports_the_pinned_git_version() {
        let want = env::var("DX_COSIGN_VERSION").expect("DX_COSIGN_VERSION");
        let output = run(&[cosign(), "version".to_owned()]);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            stderr(&output)
        );
        assert!(output.status.success(), "{text}");
        assert!(dx_release_tools::signing_version_ok(&text, &want), "{text}");
    }

    #[test]
    fn valid_signature_verifies() {
        let output = verify(IDENTITY, ISSUER, &fixture("artifact.bin"));
        assert!(output.status.success(), "{}", stderr(&output));
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("cosign publisher-identity OK"), "{stdout}");
    }

    #[test]
    fn tampered_bytes_fail() {
        let scratch = dx_test_scratch::scratch("cosign_tamper").unwrap();
        let scratch = scratch.path();
        let tampered = scratch.join("artifact.bin");
        let mut bytes = fs::read(fixture("artifact.bin")).expect("read");
        bytes.extend_from_slice(b"tampered");
        fs::write(&tampered, bytes).expect("write");
        let output = verify(IDENTITY, ISSUER, &tampered);
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("cosign verification failed"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn wrong_identity_fails() {
        let output = verify(
            "https://github.com/evil/x.yml@refs/heads/main",
            ISSUER,
            &fixture("artifact.bin"),
        );
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("cosign verification failed"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn wrong_issuer_fails() {
        let output = verify(IDENTITY, "https://issuer.example", &fixture("artifact.bin"));
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("cosign verification failed"),
            "{}",
            stderr(&output)
        );
    }

    #[test]
    fn sign_blob_argv_parses_with_pinned_cosign() {
        let scratch = dx_test_scratch::scratch("cosign_sign").unwrap();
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
