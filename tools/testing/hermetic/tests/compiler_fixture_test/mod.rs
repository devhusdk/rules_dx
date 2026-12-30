#[cfg(test)]
mod tests {
    use std::{env, fs};

    fn required(name: &str) -> String {
        env::var(name).unwrap_or_else(|_| panic!("{name} is set"))
    }

    #[test]
    fn executables_name_the_selected_compiler() {
        let want = required("DX_PRODUCER");
        let mut executables = 0usize;
        for rel in dx_testing::env_rootpaths("DX_ARTIFACTS") {
            let path = rel.resolve();
            let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {path:?}: {error}"));
            let found = dx_binfmt::producers(&bytes);
            let stem = rel.as_str().strip_suffix(".exe").unwrap_or(rel.as_str());
            if stem.ends_with("_bin") || stem.ends_with("_test") {
                executables = executables.saturating_add(1);
                assert!(
                    cfg!(windows) || !found.is_empty(),
                    "{rel} names no producer"
                );
            }
            assert!(
                found.is_empty() || found.contains(&want),
                "{rel} was not built by {want:?}; its producers are {found:?}"
            );
        }
        assert_eq!(
            executables, 2usize,
            "the starter binary and the starter test are listed"
        );
    }
}
