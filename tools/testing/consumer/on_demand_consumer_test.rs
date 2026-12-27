#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn builds_in_a_consumer_fetch_no_on_demand_repo() {
        prebuilt_guard_test::builds_fetch_no_on_demand_repo("DX_GUARD_CONSUMER");
    }
}
