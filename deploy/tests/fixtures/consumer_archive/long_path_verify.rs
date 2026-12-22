#[cfg(test)]
mod tests {
    const MEMBER: &str = "resources/textures/textures/textures/textures/textures/textures/textures/textures/textures/textures/icon.png";

    #[test]
    fn long_resource_path_round_trips() {
        let tarball = dx_testing::env_file("DX_LONG_TARBALL");
        let member =
            dx_deploy_tools::archive_read_member(&tarball, MEMBER).expect("read the long member");
        assert!(String::from_utf8_lossy(&member).contains("dx-consumer-shared-marker"));
    }
}
