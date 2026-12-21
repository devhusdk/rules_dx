#[cfg(test)]
mod tests {
    use dx_testing::{env_rootpaths, rlocation, rlocation_key};

    #[test]
    fn every_listed_file_is_in_runfiles() {
        for page in env_rootpaths("DX_RUNFILES_PRESENT") {
            assert!(
                rlocation(&rlocation_key(page.as_str())).is_ok(),
                "missing from runfiles: {page}"
            );
        }
    }
}
