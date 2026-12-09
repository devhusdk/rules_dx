#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn go_guard_consumer_compiles_no_rules_dx_tool() {
        prebuilt_guard_test::compiles_no_rules_dx_tool("DX_GO_GUARD_LANGS");
    }
}
