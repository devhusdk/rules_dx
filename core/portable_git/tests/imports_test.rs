#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    #[test]
    fn every_dll_git_loads_is_beside_its_importer_or_part_of_windows() {
        let files = dx_testing::env_text("DX_GIT_FILES");
        let mut images: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for file in files.split_whitespace() {
            let (dir, name) = file.rsplit_once('/').expect("a file of a repository");
            if Path::new(name)
                .extension()
                .is_some_and(|extension| extension == "dll" || extension == "exe")
            {
                images.entry(dir).or_default().push(name.to_owned());
            }
        }
        assert!(!images.is_empty(), "no image in {files}");
        let mut missing = Vec::new();
        for (dir, names) in &images {
            for name in names {
                let file = format!("{dir}/{name}");
                let path = dx_testing::rlocation(&file).expect("runfile");
                let bytes = fs::read(&path).expect("image reads");
                let parsed =
                    dx_binfmt::inspect(&bytes).unwrap_or_else(|error| panic!("{file}: {error}"));
                for needed in parsed.into_iter().flat_map(|image| image.needed) {
                    if !dx_deploy_tools::import_allowed("windows", &needed, names) {
                        missing.push(format!("{file} imports {needed}"));
                    }
                }
            }
        }
        assert_eq!(missing, Vec::<String>::new());
    }
}
