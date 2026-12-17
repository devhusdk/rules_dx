#[cfg(test)]
mod tests {
    use dx_testing::{env_file, run};

    #[test]
    fn target_only_tool_fails_naming_the_host_to_use() {
        let swiftc = env_file("SWIFTC");
        let out = run(&swiftc, &["--version"], &[]).expect("the target-only swiftc starts");
        assert!(!out.status.success(), "{}", out.combined());
        assert!(
            out.stderr
                .contains("holds only its target runtime on a host of another cpu")
                && out.stderr.contains("run this action on a linux_arm64 host"),
            "{}",
            out.combined()
        );
    }
}
