#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn a_fetch_of_an_earlier_consumer_is_still_foreign() {
        prebuilt_guard_test::a_fetch_of_an_earlier_consumer_is_still_foreign("DX_GUARD_CONSUMERS");
    }
}
