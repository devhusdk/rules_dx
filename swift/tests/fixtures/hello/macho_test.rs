#[cfg(test)]
mod tests {
    use dx_testing_artifacts::package::macho_facts;

    #[test]
    fn is_arm64_and_links_no_external_library() {
        let hello = macho_facts(&dx_testing::read_bytes(&dx_testing::env_rlocation("HELLO")));
        assert_eq!(hello.machine, "aarch64", "binary is not arm64");
        assert!(
            !hello.needed.iter().any(|name| name.contains("external/")),
            "binary links a library from external/: {:?}",
            hello.needed
        );
    }
}
