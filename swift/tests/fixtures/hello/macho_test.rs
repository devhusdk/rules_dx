//! Checks that the hello binary is arm64 and links no library from external/.

#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_rlocation};
    use std::process::Command;

    fn tool(name: &str, flag: &str) -> String {
        let run = Command::new(name)
            .arg(flag)
            .arg(env_rlocation("HELLO"))
            .run_output()
            .unwrap_or_else(|error| panic!("run {name}: {error}"));
        assert!(run.status.success(), "{name} failed: {}", run.status);
        String::from_utf8_lossy(&run.stdout).into_owned()
    }

    #[test]
    fn is_arm64_and_links_no_external_library() {
        let archs = tool("lipo", "-archs");
        assert_eq!(archs.trim_end_matches('\n'), "arm64", "binary is not arm64");
        let libs = tool("otool", "-L");
        assert!(
            !libs.contains("external/"),
            "binary links a library from external/: {libs}"
        );
    }
}
