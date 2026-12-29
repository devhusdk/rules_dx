#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn a_java_check_fetches_exactly_the_recorded_repos() {
        prebuilt_guard_test::checks_fetch_the_recorded_repos(
            "DX_GUARD_CONSUMER",
            "DX_COLD_START_LIST",
        );
    }
}
