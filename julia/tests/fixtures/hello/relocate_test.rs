//! The crate.
#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn place(from: &Path, to: &Path) {
        fs::create_dir_all(to.parent().expect("target has a parent")).expect("dir is created");
        let source = fs::canonicalize(from).expect("source resolves");
        if fs::hard_link(&source, to).is_err() {
            let _unused1 = fs::copy(&source, to).expect("file is copied");
        }
    }

    fn copy_tree(from: &Path, to: &Path) {
        for entry in fs::read_dir(from).expect("directory is read") {
            let entry = entry.expect("entry is read");
            let target = to.join(entry.file_name());
            if fs::metadata(entry.path()).expect("entry resolves").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                place(&entry.path(), &target);
            }
        }
    }

    fn unescape(raw: &str) -> String {
        raw.replace("\\s", " ")
            .replace("\\n", "\n")
            .replace("\\b", "\\")
    }

    fn manifest_entry(line: &str) -> Option<(String, String)> {
        match line.strip_prefix(' ') {
            Some(escaped) => {
                let (key, path) = escaped.split_once(' ')?;
                Some((unescape(key), unescape(path)))
            }
            None => line
                .split_once(' ')
                .map(|(key, path)| (key.to_owned(), path.to_owned())),
        }
    }

    fn copy_manifest(manifest: &Path, to: &Path) {
        for line in dx_testing::read(manifest).lines() {
            if let Some((key, path)) = manifest_entry(line).filter(|(_, path)| !path.is_empty()) {
                place(Path::new(&path), &to.join(key));
            }
        }
    }

    fn relocate(to: &Path) {
        if let Some(manifest) =
            env::var_os("RUNFILES_MANIFEST_FILE").filter(|value| !value.is_empty())
        {
            copy_manifest(Path::new(&manifest), to);
            return;
        }
        let tree = ["RUNFILES_DIR", "TEST_SRCDIR"]
            .into_iter()
            .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()))
            .expect("the test has a runfiles tree");
        copy_tree(Path::new(&tree), to);
    }

    #[test]
    fn manifest_entries_unescape_spaced_and_backslashed_paths() {
        assert_eq!(
            manifest_entry("_main/a /r/a b"),
            Some(("_main/a".to_owned(), "/r/a b".to_owned()))
        );
        assert_eq!(
            manifest_entry(" _main/a\\sb\\bc C:\\br\\ba b"),
            Some(("_main/a b\\c".to_owned(), "C:\\r\\a b".to_owned()))
        );
    }

    #[test]
    fn standalone_binary_runs_after_runfiles_are_copied() {
        let rel = env::var("DX_HELLO_BIN").expect("DX_HELLO_BIN is set");
        let root_guard = dx_test_scratch::scratch("relocate").unwrap();
        let root = root_guard.path();
        let runfiles = root.join("runfiles");
        relocate(&runfiles);
        let binary: PathBuf = runfiles.join(dx_testing::rlocation_key(&rel));
        assert!(binary.exists(), "{} is in the copy", binary.display());

        let mut command = dx_testing::command_for(&binary, &[]).expect("command is built");
        let _unused2 = command
            .env("RUNFILES_DIR", &runfiles)
            .env_remove("RUNFILES_MANIFEST_FILE")
            .env_remove("JULIA_DEPOT_PATH")
            .env_remove("JULIA_LOAD_PATH");
        let output = command.run_output().expect("binary runs");
        let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(stdout.trim_end(), "Hello, julia!");
    }
}
