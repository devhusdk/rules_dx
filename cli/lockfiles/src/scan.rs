use core::iter;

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

#[inline]
pub fn code_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut next = 0_usize;
    iter::from_fn(move || {
        loop {
            let at = next;
            let ch = text.get(at..)?.chars().next()?;
            next = at.saturating_add(ch.len_utf8());
            if ch != '"' {
                return Some((at, ch));
            }
            let end = string_end(text.get(next..)?, '"')?;
            next = next.saturating_add(end).saturating_add(1);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_end_at_the_first_unescaped_quote() {
        for (text, code) in [
            ("a(b)", "a(b)"),
            (r#"a"b"c"#, "ac"),
            (r#"a"\""c"#, "ac"),
            (r#"a"\\"c"#, "ac"),
            (r#"a"\\\"b"c"#, "ac"),
            (r#"é"é"ü"#, "éü"),
            (r#"a"b"#, "a"),
        ] {
            let found: String = code_chars(text).map(|(_, ch)| ch).collect();
            assert_eq!(found, code, "{text}");
            for (at, ch) in code_chars(text) {
                assert!(text[at..].starts_with(ch), "{text} at {at}");
            }
        }
    }
}
