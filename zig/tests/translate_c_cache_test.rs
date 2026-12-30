#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::path::Path;

    const HEADER: usize = 41;

    fn names(dir: &Path) -> Vec<OsString> {
        let mut names: Vec<OsString> = fs::read_dir(dir)
            .expect("read cache directory")
            .map(|entry| entry.expect("cache entry").file_name())
            .collect();
        names.sort();
        names
    }

    fn entry_stats(manifest: &[u8]) -> Vec<&[u8]> {
        let mut stats = Vec::new();
        let mut at = 0;
        while at + HEADER < manifest.len() {
            stats.push(&manifest[at + 8..at + 24]);
            let path = &manifest[at + HEADER..];
            at += HEADER + path.iter().position(|&byte| byte == 0).expect("path ends") + 1;
        }
        assert_eq!(at + 1, manifest.len(), "unknown manifest format");
        stats
    }

    #[test]
    fn cache_holds_nothing_that_differs_between_machines() {
        let cache = dx_testing::env_rlocation("TRANSLATE_C_CACHE");
        assert_eq!(names(&cache), ["b", "h", "o"]);
        for name in names(&cache.join("h")) {
            let manifest = fs::read(cache.join("h").join(name)).expect("read manifest");
            let stats = entry_stats(&manifest);
            assert!(!stats.is_empty(), "a manifest with no entry");
            for stat in stats {
                assert_eq!(stat, [0; 16], "an inode or a modification time");
            }
        }
    }
}
