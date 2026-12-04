//! A consumer of the `JAVA_GUARD_LANGS` fixtures that pins every registry tool compiles no rules_dx tool.

#[cfg(test)]
mod tests {
    use super::*;

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn java_guard_consumer_compiles_no_rules_dx_tool() {
        prebuilt_guard_test::compiles_no_rules_dx_tool("DX_JAVA_GUARD_LANGS");
    }
}
