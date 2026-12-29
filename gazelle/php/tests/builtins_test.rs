#[cfg(test)]
mod tests {
    use std::path;
    #[test]
    fn builtins_list_matches_hermetic_php() {
        let dump = dx_testing::env_file("DX_PHP_BUILTINS_DUMP");
        let list = dx_testing::env_file("DX_PHP_BUILTINS_LIST");
        let list = path::absolute(&list).expect("builtins.txt path must resolve");
        let list = list.to_str().expect("builtins.txt path must be UTF-8");
        let run =
            dx_testing::run(&dump, &["--check", list], &[]).expect("builtins_dump must execute");
        assert!(
            run.status.success(),
            "builtins.txt lacks builtins of the hermetic PHP:\n{}",
            run.combined()
        );
    }
}
