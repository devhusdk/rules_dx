#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn archives(dir: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in dx_testing::must(std::fs::read_dir(dir), "read the archive directory") {
            let path = dx_testing::must(entry, "read a directory entry").path();
            if path.is_dir() {
                found.extend(archives(&path));
            } else if path.extension().is_some_and(|extension| extension == "a") {
                found.push(path);
            }
        }
        found
    }

    #[test]
    fn standard_library_archives_name_no_output_directory() {
        let archives = archives(&dx_testing::env_file("DX_GO_STDLIB"));
        assert_eq!(
            archives.iter().any(|path| path.ends_with("runtime/cgo.a")),
            !cfg!(windows),
            "the standard library is built with cgo except on Windows: {} archives",
            archives.len()
        );
        let naming: Vec<_> = archives
            .iter()
            .filter(|path| {
                let content = dx_testing::must(std::fs::read(path), "read an archive");
                dx_testing::contains_bytes(&content, b"bazel-out")
            })
            .collect();
        assert!(
            naming.is_empty(),
            "archives differ between configurations because they name an output directory: {naming:#?}"
        );
    }
}
