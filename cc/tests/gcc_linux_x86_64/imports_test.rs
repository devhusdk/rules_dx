//! Checks the archiver import check for libstdc++.

#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use dx_test_scratch::scratch;
    use dx_testing::env_file;
    use std::path::Path;
    use std::process::Output;

    use std::process::Command;

    fn archiver(scratch: &Path, args: &[&str]) -> Output {
        let tool = env_file("ARCHIVER");
        Command::new(tool)
            .args(["archiver", "--imports"])
            .arg(scratch.join("ok"))
            .args(args)
            .output()
            .expect("run archiver")
    }

    #[test]
    fn missing_libstdcxx_member_fails_the_import_check() {
        let app = env_file("APP");
        let guard = scratch("gcc-imports").unwrap();
        let scratch = guard.path();
        let member = format!("hello_cxx_gcc={}", app.display());
        let out = archiver(scratch, &["--check", "hello_cxx_gcc", &member]);
        assert!(!out.status.success(), "unexpected success: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("libstdc++.so.6"), "stderr: {stderr}");
        assert!(
            stderr.contains("not shipped and not a system import"),
            "stderr: {stderr}"
        );
    }

    #[test]
    fn provided_libstdcxx_passes_the_import_check() {
        let app = env_file("APP");
        let guard = scratch("gcc-imports-ok").unwrap();
        let scratch = guard.path();
        let member = format!("hello_cxx_gcc={}", app.display());
        let out = archiver(scratch, &["--provides", "libstdc++.so.6", &member]);
        assert!(out.status.success(), "failed: {out:?}");
    }
}
