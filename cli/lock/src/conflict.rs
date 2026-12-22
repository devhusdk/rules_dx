#[must_use]
#[inline]
pub fn is_conflict_marker(line: &str) -> bool {
    ["<<<<<<<", "|||||||", "=======", ">>>>>>>"]
        .into_iter()
        .filter_map(|marker| line.strip_prefix(marker))
        .any(|rest| rest.is_empty() || rest.starts_with(' '))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_marker_counts() {
        for line in [
            "<<<<<<< HEAD",
            "<<<<<<<",
            "||||||| 1a2b3c4",
            "=======",
            ">>>>>>> branch",
        ] {
            assert!(is_conflict_marker(line), "{line}");
        }
        for line in [
            "",
            "======",
            "========",
            "<<<<<<<<",
            " =======",
            "= =======",
            "a >>>>>>> b",
        ] {
            assert!(!is_conflict_marker(line), "{line}");
        }
    }
}
