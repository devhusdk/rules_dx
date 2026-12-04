//! Long path archive checks.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    const MEMBER: &str = "resources/textures/textures/textures/textures/textures/textures/textures/textures/textures/textures/icon.png";

    fn tar(args: &[&str]) -> dx_testing::Run {
        let out = dx_testing::run(&PathBuf::from("tar"), args, &[]).expect("tar must execute");
        assert!(
            out.status.success(),
            "tar {args:?} failed\n{}",
            out.combined()
        );
        out
    }

    #[test]
    fn long_resource_path_round_trips_through_standard_tar() {
        let tarball = dx_testing::env_file("DX_LONG_TARBALL");
        let tarball_text = tarball.to_string_lossy();
        let listed = tar(&["-tzf", tarball_text.as_ref()]);
        assert!(
            listed.stdout.lines().any(|line| line == MEMBER),
            "long member missing\n{}",
            listed.stdout
        );
        let scratch_dir = dx_test_scratch::scratch("long-path").unwrap();
        let scratch = scratch_dir.path();
        let extraction = tar(&[
            "-xzf",
            tarball_text.as_ref(),
            "-C",
            scratch.to_string_lossy().as_ref(),
        ]);
        assert!(extraction.status.success());
        let extracted = fs::read(scratch.join(MEMBER)).expect("read extracted member");
        assert!(String::from_utf8_lossy(&extracted).contains("dx-consumer-shared-marker"));
    }
}
