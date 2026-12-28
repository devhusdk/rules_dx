#[cfg(test)]
mod tests {
    #[test]
    fn committed_dx_files_match_dx_generate() {
        let json = |name| dx_testing::read_json(&dx_testing::env_file(name)).unwrap();
        let files = json("DX_FILES_JSON");
        let sources = json("DX_SOURCES_JSON");
        let checkout = dx_test_scratch::tempdir("dx-generated-fresh-");
        let root = checkout.path();
        for path in json("DX_ALL_PATHS_JSON").as_array().unwrap() {
            let path = path.as_str().unwrap();
            let text = files.get(path).or_else(|| sources.get(path));
            let text = text.map_or("", |text| text.as_str().unwrap());
            dx_test_scratch::write(root, path, text).unwrap();
        }
        let planned = dx_generate::plan(root, dx_shipped_configs::SHIPPED_CONFIGS, &mut || {
            dx_adopt::detected(&dx_adopt::SourceTree::changing(root))
        })
        .unwrap_or_else(|error| panic!("dx generate: {error}"));
        for path in dx_path::state::RENDERED {
            let have = files[path]
                .as_str()
                .unwrap_or_else(|| panic!("the snapshot has no {path}"));
            assert!(
                planned.get(path).map(Vec::as_slice) == Some(have.as_bytes()),
                "{path} differs from the dx generate output; run `dx check --apply`"
            );
        }
    }
}
