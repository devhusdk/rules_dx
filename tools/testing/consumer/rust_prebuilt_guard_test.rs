//! A consumer of the `RUST_GUARD_LANGS` fixtures that pins every registry tool compiles no rules_dx tool.

#[cfg(test)]
mod tests {
    use super::*;

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn rust_guard_consumer_compiles_no_rules_dx_tool() {
        prebuilt_guard_test::compiles_no_rules_dx_tool("DX_RUST_GUARD_LANGS");
    }
}
