//! A root-package `rust_test` the e2e consumer builds and runs.

#[cfg(test)]
mod tests {
    #[test]
    fn hello() {
        assert_eq!("hello".len(), 5);
    }

    #[test]
    fn reads_file_from_manifest_dir() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/package.json");
        let read = std::fs::read_to_string(path);
        assert!(read.is_ok(), "{path}: {read:?}");
    }
}
