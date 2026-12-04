//! Checks the test shard environment is set.

#[cfg(test)]
mod tests {
    use std::env;

    fn in_shard() {
        assert_eq!(
            env::var("TEST_TOTAL_SHARDS").as_deref(),
            Ok("3"),
            "three shards"
        );
        let index: usize = env::var("TEST_SHARD_INDEX").unwrap().parse().unwrap();
        assert!(index < 3, "shard index {index} out of range");
    }

    #[test]
    fn first() {
        in_shard();
    }

    #[test]
    fn second() {
        in_shard();
    }

    #[test]
    fn third() {
        in_shard();
    }

    #[test]
    fn fourth() {
        in_shard();
    }
}
