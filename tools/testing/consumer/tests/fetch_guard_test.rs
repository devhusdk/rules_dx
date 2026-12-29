#[cfg(test)]
mod tests {

    use consumer_network::prebuilt_guard_test;

    #[test]
    fn a_language_fetches_no_repo_of_another_language() {
        prebuilt_guard_test::consumers_fetch_no_foreign_repo("DX_GUARD_CONSUMERS");
    }
}
