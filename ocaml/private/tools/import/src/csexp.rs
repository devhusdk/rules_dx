fn atom(text: &str) -> Option<(&str, &str)> {
    let (length, rest) = text.split_once(':')?;
    rest.split_at_checked(length.parse().ok()?)
}

pub(crate) fn pairs(text: &str) -> Option<Vec<(&str, &str)>> {
    let mut rest = text.strip_prefix('(')?;
    let mut found = Vec::new();
    while let Some(entry) = rest.strip_prefix('(') {
        let (name, after_name) = atom(entry)?;
        let (value, after_value) = atom(after_name)?;
        found.push((name, value));
        rest = after_value.strip_prefix(')')?;
    }
    (rest == ")").then_some(found)
}

#[cfg(test)]
mod tests {
    use super::pairs;

    #[test]
    fn pairs_are_read_and_a_broken_list_is_refused() {
        for (text, wanted) in [
            ("()", Some(vec![])),
            ("((1:a3:(b))(2:cd0:))", Some(vec![("a", "(b)"), ("cd", "")])),
            ("", None),
            ("(", None),
            ("())", None),
            ("((1:a))", None),
            ("((1:a9:b))", None),
            ("((x:a1:b))", None),
            ("((1:a1:b1:c))", None),
            ("((1:\u{e9}1:b))", None),
        ] {
            assert_eq!(pairs(text), wanted, "{text}");
        }
    }
}
