#[cfg(test)]
mod tests {
    use dx_testing::{env_text, rlocation, rlocation_key};

    #[test]
    fn every_listed_file_is_in_runfiles() {
        for page in env_text("DX_RUNFILES_PRESENT").split_whitespace() {
            assert!(
                rlocation(&rlocation_key(page)).is_ok(),
                "missing from runfiles: {page}"
            );
        }
    }
}
