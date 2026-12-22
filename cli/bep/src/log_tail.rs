#[must_use]
#[inline]
pub fn log_tail(bytes: &[u8], max_lines: usize, max_bytes: usize) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    let mut tail = lines.split_off(start).join("\n");
    if tail.len() > max_bytes {
        let mut from = tail.len().saturating_sub(max_bytes);
        while !tail.is_char_boundary(from) {
            from = from.saturating_add(1);
        }
        let Some((head, window)) = tail.split_at_checked(from) else {
            return (!tail.trim().is_empty()).then_some(tail);
        };
        let at_line_start = head.ends_with('\n');
        tail = match window.split_once('\n') {
            _ if at_line_start => window.to_owned(),
            Some((_, rest)) => rest.to_owned(),
            None => window.to_owned(),
        };
    }
    (!tail.trim().is_empty()).then_some(tail)
}

#[cfg(test)]
mod tests {
    use super::log_tail;

    #[test]
    fn keeps_the_requested_line_count() {
        let text: String = (1u32..=10u32).fold(String::new(), |mut acc, number| {
            acc.extend([number.to_string().as_str(), "\n"]);
            acc
        });
        assert_eq!(
            log_tail(text.as_bytes(), 3, 1024),
            Some("8\n9\n10".to_owned())
        );
    }

    #[test]
    fn the_byte_cap_keeps_whole_lines_and_whole_characters() {
        for (name, log, max_bytes, want) in [
            ("short", &b"a\nb\n"[..], 8, Some("a\nb")),
            ("cut inside a line", b"aaaa\nbbbb\ncccc\n", 8, Some("cccc")),
            (
                "cut at a line start",
                b"aaaa\nbbbb\ncccc\n",
                9,
                Some("bbbb\ncccc"),
            ),
            ("one long line", b"abcdef\n", 4, Some("cdef")),
            (
                "cut inside a character",
                "a\u{e9}\u{e9}\n".as_bytes(),
                3,
                Some("\u{e9}"),
            ),
            (
                "bytes that are not UTF-8",
                b"a\n\xff\n",
                8,
                Some("a\n\u{fffd}"),
            ),
            ("nothing", b"", 8, None),
            ("nothing but blanks", b" \n\t\n\n", 8, None),
        ] {
            assert_eq!(log_tail(log, 3, max_bytes).as_deref(), want, "{name}");
        }
    }
}
