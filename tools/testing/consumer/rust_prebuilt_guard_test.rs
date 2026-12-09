#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn rust_guard_consumer_compiles_no_rules_dx_tool() {
        prebuilt_guard_test::compiles_no_rules_dx_tool("DX_RUST_GUARD_LANGS");
    }
}
