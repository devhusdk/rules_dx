#[cfg(test)]
mod tests {
    use dx_testing::assert_success;
    use dx_testing_image::machine;
    use std::fs;
    use std::path;
    use std::path::PathBuf;

    fn release_file(suffix: &str) -> PathBuf {
        dx_testing::env_file_ending("DX_RELEASE_FILES", suffix)
    }

    #[test]
    fn the_aarch64_deployment_archives_the_aarch64_app_and_runs_on_the_host() {
        let program = release_file(&format!(
            "/cross_release/deploy_tool{}",
            std::env::consts::EXE_SUFFIX
        ));
        let header = fs::read(&program).expect("read deployment program");
        assert_eq!(
            machine(&header).as_deref(),
            Some(std::env::consts::ARCH),
            "the deployment program must be built for the execution platform"
        );

        let scratch = dx_test_scratch::tempdir("dx-cross-release");
        let out = scratch.path().to_path_buf();
        let config = path::absolute(release_file("/cross_release_config.deploy.json"))
            .expect("absolute config path");
        let run = dx_testing::run(
            &program,
            &[out.to_string_lossy().as_ref()],
            &[("DX_DEPLOY_CONFIG", config.to_string_lossy().as_ref())],
        )
        .expect("the deployment program runs on the execution platform");
        assert_success(&run);

        let tarball = out.join("cross_release.tar.gz");
        let app = dx_deploy_tools::archive_read_member(&tarball, "cross_app")
            .expect("read the archived app");
        assert_eq!(machine(&app).as_deref(), Some("aarch64"));
        assert_eq!(
            fs::read(&tarball).expect("released tarball"),
            fs::read(release_file("/cross_release.tar.gz")).expect("built tarball"),
        );
        fs::remove_dir_all(&out).expect("cleanup");
    }

    #[test]
    fn a_consumer_archive_builds_its_app_for_its_platforms() {
        let archive = dx_testing::env_file("DX_CONSUMER_ARCHIVE");
        let app = dx_deploy_tools::archive_read_member(&archive, "cross_app")
            .expect("read the archived app");
        assert_eq!(machine(&app).as_deref(), Some("aarch64"));

        let identity = dx_deploy_tools::archive_read_member(&archive, "IDENTITY.txt")
            .expect("read the archive identity");
        let identity = String::from_utf8(identity).expect("the identity is UTF-8");
        assert!(
            identity.lines().any(|line| line == "arch: aarch64"),
            "{identity}"
        );
    }
}
