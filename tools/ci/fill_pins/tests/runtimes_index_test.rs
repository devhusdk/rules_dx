extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    #[test]
    fn the_index_pins_the_runtimes_archives_this_host_builds() {
        let built: BTreeMap<String, String> = dx_testing::env_text("DX_RUNTIMES_ARCHIVES")
            .split_whitespace()
            .map(|pair| {
                let (platform, path) = pair
                    .split_once('=')
                    .unwrap_or_else(|| panic!("{pair} is not <platform>=<path>"));
                let sha256 = dx_testing::must(
                    dx_testing::sha256_file(&dx_testing::resolve_runfiles(path)),
                    "hash the archive",
                );
                (platform.to_owned(), sha256)
            })
            .collect();
        assert_ne!(built.len(), 0usize, "this host builds no runtimes archive");
        let index = dx_testing::read(&dx_testing::env_file("DX_RUNTIMES_INDEX"));
        if let Err(error) = fill_pins::check_index(&index, fill_pins::RUNTIMES_KEY, &built) {
            panic!("{error}");
        }
    }
}
