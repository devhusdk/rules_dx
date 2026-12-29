#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn generated_deps_resolve_in_a_consumer() {
        prebuilt_guard_test::generated_deps_resolve("DX_GUARD_CONSUMER");
    }
}
