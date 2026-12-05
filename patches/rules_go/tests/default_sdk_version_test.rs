//! `default_sdk_version.patch` spells out the version of `rules_go`'s `go_default_sdk`, which upstream
//! reads from the `toolchain` line of `rules_go`'s `go.mod`. The two must name the same Go release, so
//! the patched `rules_go` downloads the same default SDK as upstream.

#[cfg(test)]
mod tests {
    fn go_mod_version(go_mod: &str) -> Option<&str> {
        let directive = |name: &str| {
            go_mod.lines().find_map(|line| {
                let mut fields = line.split_whitespace();
                (fields.next() == Some(name))
                    .then(|| fields.next())
                    .flatten()
            })
        };
        directive("toolchain")
            .and_then(|toolchain| toolchain.strip_prefix("go"))
            .or_else(|| directive("go"))
    }

    fn patched_version(patch: &str) -> Option<&str> {
        patch
            .lines()
            .find_map(|line| line.strip_prefix("+    version = \"")?.strip_suffix("\","))
    }

    #[test]
    fn default_sdk_version_is_the_go_mod_toolchain() {
        let go_mod_path = dx_testing::env_file("DX_RULES_GO_GO_MOD");
        let patch_path = dx_testing::env_file("DX_DEFAULT_SDK_VERSION_PATCH");
        let go_mod = dx_testing::read_text(&go_mod_path);
        let patch = dx_testing::read_text(&patch_path);
        let want = go_mod_version(&go_mod);
        assert!(
            want.is_some(),
            "{} names no Go version",
            go_mod_path.display()
        );
        assert_eq!(
            patched_version(&patch),
            want,
            "{} must set the version of go_default_sdk to the toolchain of {}",
            patch_path.display(),
            go_mod_path.display()
        );
    }

    #[test]
    fn go_mod_version_prefers_the_toolchain_line() {
        assert_eq!(
            go_mod_version("module m\n\ngo 1.26.0\n\ntoolchain go1.26.7\n"),
            Some("1.26.7")
        );
        assert_eq!(go_mod_version("module m\n\ngo 1.26.0\n"), Some("1.26.0"));
        assert_eq!(go_mod_version("module m\n"), None);
    }
}
