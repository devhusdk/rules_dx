#[cfg(test)]
mod tests {
    #[test]
    fn build_script_is_compiled_with_the_package_version() {
        assert_eq!(env!("BUILD_SCRIPT_COMPILED_VERSION"), "1.2.3");
    }
}
