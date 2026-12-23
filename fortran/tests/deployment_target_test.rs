#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::process::Command;

    #[test]
    fn the_deployment_flags_set_the_macos_version_flang_compiles_for() {
        let flags = env::var("DX_DEPLOYMENT_FLAGS").expect("DX_DEPLOYMENT_FLAGS");
        let scratch = dx_test_scratch::tempdir("deployment");
        let file = scratch.path().join("empty.f90");
        fs::write(&file, "end\n").expect("write the source");
        // Why: -### prints the resolved target without a backend for it, so every host can run this.
        let output = Command::new(dx_testing::env_rlocation("DX_FLANG"))
            .args(["--target=arm64-apple-macosx", "-###", "-c"])
            .args(flags.split(' '))
            .arg(&file)
            .run_output()
            .expect("run flang");
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
        assert!(
            text.contains("\"-triple\" \"arm64-apple-macosx14.0.0\""),
            "{text}"
        );
    }
}
