#[cfg(test)]
mod tests {
    use dx_testing::env_files;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn interfaces(path: PathBuf, found: &mut Vec<PathBuf>) {
        if path.is_dir() {
            for entry in fs::read_dir(&path).unwrap() {
                interfaces(entry.unwrap().path(), found);
            }
        } else if path
            .extension()
            .is_some_and(|extension| extension == "hi" || extension == "dyn_hi")
        {
            found.push(path);
        }
    }

    fn dependent_files(ghc: &Path, interface: &Path) -> Vec<String> {
        let shown = Command::new(ghc)
            .arg("--show-iface")
            .arg(interface)
            .output()
            .unwrap();
        assert!(
            shown.status.success(),
            "{}: {}",
            interface.display(),
            String::from_utf8_lossy(&shown.stderr)
        );
        String::from_utf8(shown.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix("addDependentFile \""))
            .filter_map(|line| line.split_once('"'))
            .map(|(path, _)| path.to_owned())
            .collect()
    }

    #[test]
    fn interface_files_name_headers_relative_to_the_build_directory() {
        let ghc = env_files("GHC").remove(0);
        let mut found = Vec::new();
        for path in env_files("INTERFACES") {
            interfaces(path, &mut found);
        }
        for module in ["Probe.hi", "Setup.hi"] {
            let interface = found
                .iter()
                .find(|path| path.ends_with(module))
                .unwrap_or_else(|| panic!("no {module} in {found:?}"));
            assert!(
                !dependent_files(&ghc, interface).is_empty(),
                "{module} records no header, so it proves nothing"
            );
        }
        let absolute: Vec<(&PathBuf, String)> = found
            .iter()
            .flat_map(|interface| {
                dependent_files(&ghc, interface)
                    .into_iter()
                    .map(move |file| (interface, file))
            })
            .filter(|(_, file)| Path::new(file).is_absolute())
            .collect();
        assert!(
            absolute.is_empty(),
            "these name a directory of the machine that compiled them: {absolute:?}"
        );
    }
}
