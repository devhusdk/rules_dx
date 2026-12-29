#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn dx_commands_analyse_in_a_consumer_without_cc() {
        prebuilt_guard_test::commands_analyse_without_cc("DX_GUARD_CONSUMER");
    }
}
