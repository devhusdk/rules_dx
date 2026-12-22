#[cfg(test)]
mod tests {
    #[test]
    fn min_os_beats_the_deployment_target_of_the_preset() {
        assert_eq!(env!("BUILD_SCRIPT_MACOS_MINIMUM"), "15.0");
    }
}
