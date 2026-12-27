#[cfg(test)]
mod tests {

    use documentation_ir::validate_shard;
    use shard_test_support::{ids, shard};

    #[test]
    fn modules_without_a_module_tag_are_named_by_their_require_path() {
        let shard = shard("DX_FIXTURE_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(
            ids(&shard),
            [
                "lua:untagged:geometry.bare",
                "lua:untagged:geometry.words",
                "lua:untagged:geometry.words.length",
            ]
        );
    }
}
