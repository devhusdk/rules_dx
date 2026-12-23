#[cfg(test)]
mod tests {
    fn patched_version(patch: &str) -> Option<&str> {
        patch
            .lines()
            .find_map(|line| line.strip_prefix("+    version = \"")?.strip_suffix("\","))
    }

    #[test]
    fn default_sdk_version_is_the_pinned_go_version() {
        let patch_path = dx_testing::env_file("DX_DEFAULT_SDK_VERSION_PATCH");
        let patch = dx_testing::read(&patch_path);
        let want = std::env::var("DX_GO_SDK_VERSION").unwrap();
        assert_eq!(
            patched_version(&patch),
            Some(want.as_str()),
            "{} must set the version of go_default_sdk to GO_SDK_VERSION",
            patch_path.display()
        );
    }
}
