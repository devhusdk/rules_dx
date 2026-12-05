//! Conformance test that a deleted field is rejected by flatc.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::process::Command;

    #[test]
    fn deleted_field_fails_conformance() {
        let flatc = env::var("FLATC").expect("flatc path");
        let baseline = env::var("BASELINE").expect("baseline schema");
        let library = env::var("LIBRARY").expect("library schema");
        let scratch = dx_test_scratch::scratch("conform_deleted").unwrap();
        let out = scratch.path();
        let output = Command::new(flatc)
            .args(["--binary", "--schema", "-I", ".", "--conform", &baseline])
            .args(["--conform-includes", ".", "-o"])
            .arg(out)
            .arg(&library)
            .output()
            .expect("run flatc");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!output.status.success(), "{text}");
        assert!(text.contains("field deleted: dx.api.Shape.name"), "{text}");
    }
}
