pub(crate) const fn nested_word() -> &'static str {
    "worker"
}

#[cfg(test)]
mod tests {
    use super::nested_word;

    #[test]
    fn nested_helper_runs_inside_the_loading_root() {
        assert_eq!(nested_word(), "worker");
    }
}
