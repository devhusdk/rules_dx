#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn a_query_of_the_first_half_of_the_guard_consumer_fetches_nothing_of_its_checks() {
        prebuilt_guard_test::a_query_of_the_checks_fetches_nothing_of_theirs(
            "DX_GUARD_CONSUMER",
            0,
        );
    }

    #[test]
    fn a_query_of_the_second_half_of_the_guard_consumer_fetches_nothing_of_its_checks() {
        prebuilt_guard_test::a_query_of_the_checks_fetches_nothing_of_theirs(
            "DX_GUARD_CONSUMER",
            1,
        );
    }

    #[test]
    fn guard_consumer_checks_fetch_no_foreign_linter_in_the_first_turn_group() {
        prebuilt_guard_test::checks_fetch_no_foreign_linter("DX_GUARD_CONSUMER", 0);
    }

    #[test]
    fn guard_consumer_checks_fetch_no_foreign_linter_in_the_second_turn_group() {
        prebuilt_guard_test::checks_fetch_no_foreign_linter("DX_GUARD_CONSUMER", 1);
    }

    #[test]
    fn guard_consumer_checks_fetch_no_foreign_linter_in_the_third_turn_group() {
        prebuilt_guard_test::checks_fetch_no_foreign_linter("DX_GUARD_CONSUMER", 2);
    }

    #[test]
    fn guard_consumer_checks_fetch_no_foreign_linter_in_the_fourth_turn_group() {
        prebuilt_guard_test::checks_fetch_no_foreign_linter("DX_GUARD_CONSUMER", 3);
    }

    #[test]
    fn guard_consumer_checks_fetch_only_what_they_need() {
        prebuilt_guard_test::checks_fetch_only_what_they_need("DX_GUARD_CONSUMER");
    }

    #[test]
    fn guard_consumer_compiles_no_rules_dx_tool() {
        prebuilt_guard_test::compiles_no_rules_dx_tool("DX_GUARD_CONSUMER");
    }

    #[test]
    fn guard_consumer_plain_commands_fetch_no_linter() {
        prebuilt_guard_test::plain_commands_fetch_no_linter("DX_GUARD_CONSUMER");
    }
}
