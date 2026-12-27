pub(crate) fn string_end(text: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    text.char_indices()
        .find(|&(_, ch)| {
            let closes = !escaped && ch == quote;
            escaped = !escaped && ch == '\\';
            closes
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_end_at_the_first_unescaped_quote() {
        for (text, end) in [
            (r#"b"c"#, Some(1)),
            (r#"\""c"#, Some(2)),
            (r#"\\"c"#, Some(2)),
            (r#"\\\"b"c"#, Some(5)),
            (r#"é"ü"#, Some(2)),
            ("b", None),
        ] {
            assert_eq!(string_end(text, '"'), end, "{text}");
        }
    }
}
