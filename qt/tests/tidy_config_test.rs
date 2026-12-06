//! Checks the generated Qt clang-tidy config is one valid YAML mapping.

#[cfg(test)]
mod tests {
    use std::fs;

    fn config() -> String {
        fs::read_to_string(dx_testing::env_file("DX_QT_TIDY_CONFIG")).expect("tidy config")
    }

    #[test]
    fn check_options_is_a_single_mapping() {
        let text = config();
        let keys: Vec<&str> = text
            .lines()
            .filter(|line| !line.starts_with([' ', '#', '-']))
            .filter_map(|line| line.split_once(':').map(|(key, _)| key))
            .collect();
        let count = keys.iter().filter(|&&key| key == "CheckOptions").count();
        assert_eq!(count, 1, "top-level keys: {keys:?}");
        for (index, key) in keys.iter().enumerate() {
            assert!(!keys[..index].contains(key), "duplicated mapping key {key}");
        }
    }

    #[test]
    fn options_are_unique_and_keep_both_include_cleaner_patterns() {
        let text = config();
        let options: Vec<(&str, &str)> = text
            .lines()
            .skip_while(|line| *line != "CheckOptions:")
            .skip(1)
            .take_while(|line| line.starts_with("  "))
            .filter_map(|line| line.trim().split_once(": "))
            .collect();
        let names: Vec<&str> = options.iter().map(|option| option.0).collect();
        for (index, name) in names.iter().enumerate() {
            assert!(!names[..index].contains(name), "duplicated option {name}");
        }
        let ignore = options
            .iter()
            .find(|option| option.0 == "misc-include-cleaner.IgnoreHeaders")
            .expect("IgnoreHeaders option")
            .1;
        assert!(ignore.contains("_[A-Za-z0-9_]+"), "base pattern lost: {ignore}");
        assert!(ignore.contains("Qt[A-Za-z0-9_]+"), "qt pattern lost: {ignore}");
        assert!(ignore.starts_with('\'') && ignore.ends_with('\''), "quoting: {ignore}");
    }
}
