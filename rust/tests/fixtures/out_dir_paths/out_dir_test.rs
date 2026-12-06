//! Tests that a build script's `out_dir` does not depend on where the script ran.

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::BTreeMap;
    use core::error::Error;
    use std::fs;
    use std::path::Path;

    use dx_testing::env_file;

    fn files(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, Box<dyn Error>> {
        let mut found = BTreeMap::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            drop(found.insert(name, fs::read(&path)?));
        }
        Ok(found)
    }

    #[test]
    fn out_dirs_of_two_scripts_are_identical() {
        let first = files(&env_file("OUT_DIR_FIRST")).expect("first out_dir");
        let second = files(&env_file("OUT_DIR_SECOND")).expect("second out_dir");
        assert!(first.contains_key("libnative.a"), "the archive is kept");
        assert!(first == second, "the out_dirs differ");
    }
}
