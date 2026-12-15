#[cfg(test)]
mod tests {
    use dx_testing::{contains_bytes, env_files, env_rlocation, read_bytes};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
                .path();
            if path.is_dir() {
                files_under(&path, found);
            } else {
                found.push(path);
            }
        }
    }

    #[test]
    fn installed_gems_do_not_name_the_toolchain_directory() {
        let ruby = fs::canonicalize(env_rlocation("RUBY")).expect("resolve the toolchain ruby");
        let prefix = ruby
            .parent()
            .and_then(Path::parent)
            .expect("ruby is <prefix>/bin/ruby");
        let needle = prefix.to_str().expect("UTF-8 toolchain prefix").as_bytes();
        let mut files = Vec::new();
        for root in env_files("GEMS") {
            files_under(&root, &mut files);
        }
        assert!(
            files
                .iter()
                .any(|file| file.extension().is_some_and(|ext| ext == "so")),
            "the installed gems have no native extension to check"
        );
        let naming: Vec<_> = files
            .iter()
            .filter(|file| contains_bytes(&read_bytes(file), needle))
            .collect();
        assert!(
            naming.is_empty(),
            "installed gem files name the toolchain directory {}: {naming:?}",
            prefix.display()
        );
    }
}
