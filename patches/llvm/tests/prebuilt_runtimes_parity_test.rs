#[cfg(test)]
mod tests {

    extern crate alloc;

    use alloc::collections::BTreeMap;
    use std::env;
    use std::fs;
    use std::path::Path;

    fn files(root: &Path, dir: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in dx_testing::must(fs::read_dir(dir), "read the directory") {
            let path = dx_testing::must(entry, "read an entry").path();
            if path.is_dir() {
                files(root, &path, found);
            } else {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let bytes = dx_testing::must(fs::read(&path), "read a runtime file");
                let name = dx_testing::RootPath::new(&dx_testing::path_text(relative));
                let _previous = found.insert(name.to_string(), bytes);
            }
        }
    }

    fn tree(var: &str) -> BTreeMap<String, Vec<u8>> {
        let root = dx_testing::env_file(var);
        let mut found = BTreeMap::new();
        files(&root, &root, &mut found);
        found
    }

    #[test]
    fn archive_equals_source() {
        let archive = tree("DX_RUNTIMES_ARCHIVE");
        let source = tree("DX_RUNTIMES_SOURCE");
        let names = |tree: &BTreeMap<String, Vec<u8>>| tree.keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            names(&archive),
            names(&source),
            "the archive and the source differ in files"
        );
        let builtins = dx_testing::must(
            env::var("DX_RUNTIMES_BUILTINS"),
            "read DX_RUNTIMES_BUILTINS",
        );
        assert!(
            archive.contains_key(&builtins),
            "the archive has no {builtins}: {:?}",
            names(&archive)
        );
        let differing: Vec<_> = archive
            .iter()
            .filter(|&(name, bytes)| source.get(name) != Some(bytes))
            .map(|(name, _)| name.as_str())
            .collect();
        assert!(
            differing.is_empty(),
            "differ from the source build: {differing:?}"
        );
    }
}
