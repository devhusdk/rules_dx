#[cfg(test)]
mod tests {
    #[test]
    fn build_script_gets_min_os() {
        assert_eq!(env!("BUILD_SCRIPT_MACOS_MINIMUM"), "15.0");
    }

    #[test]
    fn rustc_gets_min_os() {
        assert_eq!(env!("MACOSX_DEPLOYMENT_TARGET"), "15.0");
    }
}
