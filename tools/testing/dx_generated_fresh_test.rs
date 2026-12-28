#[cfg(test)]
mod tests {
    #[test]
    fn committed_dx_files_match_dx_generate() {
        let root = dx_testing::rules_dx_source().unwrap();
        dx_test_git::pin_git();
        let planned = dx_generate::plan(&root, dx_shipped_configs::SHIPPED_CONFIGS, &mut || {
            dx_adopt::detected(&dx_adopt::SourceTree::changing(&root))
        })
        .unwrap_or_else(|error| panic!("dx generate: {error}"));
        let files = dx_testing::read_json(&dx_testing::env_file("DX_FILES_JSON")).unwrap();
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
