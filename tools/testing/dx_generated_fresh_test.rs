#[cfg(test)]
mod tests {

    use std::fs;

    #[test]
    fn committed_dx_files_match_dx_generate() {
        let root = dx_testing::rules_dx_source().unwrap();
        let planned = dx_generate::plan(&root, dx_shipped_configs::SHIPPED_CONFIGS, &mut || {
            dx_adopt::detected_families(&dx_adopt::SourceTree::changing(&root))
        })
        .unwrap_or_else(|error| panic!("dx generate: {error}"));
        for path in [".dx/BUILD.bazel", ".dx/bazelrc"] {
            let have = fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
            assert!(
                planned.get(path) == Some(&have),
                "{path} differs from the dx generate output; run `dx check --apply`"
            );
        }
    }
}
