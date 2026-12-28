#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    fn sdk_packages() -> BTreeSet<String> {
        dx_testing::read(&dx_testing::env_file("DX_GO_SDK_PACKAGES"))
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn archives(dir: &Path, package: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for entry in dx_testing::must(std::fs::read_dir(dir), "read the archive directory") {
            let path = dx_testing::must(entry, "read a directory entry").path();
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                found.extend(archives(&path, &format!("{package}{name}/")));
            } else if path.extension().is_some_and(|extension| extension == "a") {
                found.extend([format!("{package}{stem}")]);
            }
        }
        found
    }

    #[test]
    fn standard_library_holds_only_packages_of_the_sdk_package_list() {
        let built: BTreeSet<_> = archives(&dx_testing::env_file("DX_GO_STDLIB"), "")
            .into_iter()
            .filter_map(|archive| Some(archive.split_once('/')?.1.to_owned()))
            .collect();
        assert!(built.contains("net/http"), "no net/http in {built:?}");
        let unlisted: Vec<_> = built.difference(&sdk_packages()).cloned().collect();
        assert_eq!(unlisted, Vec::<String>::new());
    }

    #[test]
    fn package_list_holds_only_packages_of_the_sdk_package_list() {
        let list = dx_testing::read(&dx_testing::env_file("DX_GO_PACKAGE_LIST"));
        let named: BTreeSet<_> = list
            .lines()
            .map(|line| {
                let package: serde_json::Value =
                    dx_testing::must(serde_json::from_str(line), "parse a package");
                package["PkgPath"].as_str().unwrap_or_default().to_owned()
            })
            .collect();
        assert!(named.contains("net/http"), "no net/http in {named:?}");
        let unlisted: Vec<_> = named.difference(&sdk_packages()).cloned().collect();
        assert_eq!(unlisted, Vec::<String>::new());
    }
}
