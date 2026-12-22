#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn files(dir: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in dx_testing::must(std::fs::read_dir(dir), "read the archive directory") {
            let path = dx_testing::must(entry, "read a directory entry").path();
            if path.is_dir() {
                found.extend(files(&path));
            } else {
                found.push(path);
            }
        }
        found
    }

    fn has_extension(path: &Path, wanted: &str) -> bool {
        path.extension()
            .is_some_and(|extension| extension == wanted)
    }

    #[test]
    fn standard_library_directory_holds_only_archives_and_headers() {
        let others: Vec<_> = files(&dx_testing::env_file("DX_GO_STDLIB"))
            .into_iter()
            .filter(|path| !has_extension(path, "a") && !has_extension(path, "h"))
            .collect();
        assert_eq!(others, Vec::<PathBuf>::new());
    }

    #[test]
    fn standard_library_archives_name_no_output_directory() {
        let archives: Vec<_> = files(&dx_testing::env_file("DX_GO_STDLIB"))
            .into_iter()
            .filter(|path| has_extension(path, "a"))
            .collect();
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
