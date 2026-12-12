pub(crate) const BUILTIN_TOOLS: &str = "bazel_tools";

pub(crate) fn registered_repo(label: &str) -> Option<&str> {
    label
        .strip_prefix('@')
        .map(|rest| rest.trim_start_matches('@'))
        .and_then(|rest| rest.split_once("//"))
        .map(|(repo, _)| repo)
}

#[cfg(test)]
mod tests {
    use super::registered_repo;

    #[test]
    fn registered_repo_names_the_repo_of_a_label() {
        assert_eq!(registered_repo("@rules_go//go:all"), Some("rules_go"));
        assert_eq!(registered_repo("@@rules_go+//go:all"), Some("rules_go+"));
        assert_eq!(registered_repo("//toolchains:all"), None);
        assert_eq!(registered_repo("@local_config"), None);
    }
}
