/// Digest of a Rust source with its comments removed, or `None` when the text cannot be lexed
/// with certainty. The Rust gazelle language never reads comments, so two sources with the same
/// digest propose the same BUILD files.
pub(super) fn comment_free_digest(source: &[u8]) -> Option<String> {
    let text = str::from_utf8(source).ok()?;
    Some(dx_digest::sha256_hex(strip_comments(text)?.as_bytes()))
}

const fn is_ident(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric() || byte >= 0x80
}

/// The end of the string literal whose opening quote is at `start`, escapes honoured.
fn string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start.checked_add(1)?;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'\\' => at = at.checked_add(2)?,
            b'"' => return at.checked_add(1),
            _ => at = at.checked_add(1)?,
        }
    }
    None
}

/// The end of a raw string such as `r##"..."##` that starts at `start`, or `None` when the bytes
/// there are not a raw string opener.
fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    if bytes
        .get(at)
        .is_some_and(|&byte| byte == b'b' || byte == b'c')
    {
        at = at.checked_add(1)?;
    }
    if bytes.get(at) != Some(&b'r') {
        return None;
    }
    at = at.checked_add(1)?;
    let hashes = bytes
        .get(at..)?
        .iter()
        .take_while(|&&byte| byte == b'#')
        .count();
    at = at.checked_add(hashes)?;
    if bytes.get(at) != Some(&b'"') {
        return None;
    }
    let body = at.checked_add(1)?;
    let mut closer = vec![b'"'];
    closer.resize(hashes.checked_add(1)?, b'#');
    let rest = bytes.get(body..)?;
    let found = rest
        .windows(closer.len())
        .position(|window| window == closer)?;
    body.checked_add(found)?.checked_add(closer.len())
}

/// The end of the character literal whose quote is at `start`, or `None` for a lifetime or label.
fn char_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let first = start.checked_add(1)?;
    if bytes.get(first) == Some(&b'\\') {
        let mut at = first.checked_add(2)?;
        while let Some(&byte) = bytes.get(at) {
            if byte == b'\'' {
                return at.checked_add(1);
            }
            at = at.checked_add(1)?;
        }
        return None;
    }
    let width = text.get(first..)?.chars().next()?.len_utf8();
    let close = first.checked_add(width)?;
    (bytes.get(close) == Some(&b'\'')).then(|| close.saturating_add(1))
}

/// The end of the block comment that starts at `start`; block comments nest.
fn block_comment_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut at = start.checked_add(2)?;
    while depth > 0 {
        let pair = bytes.get(at..at.checked_add(2)?)?;
        if pair == b"/*" {
            depth = depth.checked_add(1)?;
            at = at.checked_add(2)?;
        } else if pair == b"*/" {
            depth = depth.checked_sub(1)?;
            at = at.checked_add(2)?;
        } else {
            at = at.checked_add(1)?;
        }
    }
    Some(at)
}

/// The source with every comment and every run of whitespace outside a literal collapsed to one
/// space; `None` on an unterminated literal or comment. Rust tokenises the same either way.
fn strip_comments(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    let mut copied = 0usize;
    let space = |buffer: &mut String| {
        if !buffer.is_empty() && !buffer.ends_with(' ') {
            buffer.push(' ');
        }
    };
    while let Some(&byte) = bytes.get(at) {
        let after_ident = at > 0
            && bytes
                .get(at.wrapping_sub(1))
                .is_some_and(|&prev| is_ident(prev));
        let next = bytes.get(at.saturating_add(1)).copied();
        let literal_end = match byte {
            b'/' if next == Some(b'/') => {
                out.push_str(text.get(copied..at)?);
                space(&mut out);
                at = bytes
                    .get(at..)?
                    .iter()
                    .position(|&other| other == b'\n')
                    .map_or(bytes.len(), |offset| at.saturating_add(offset));
                copied = at;
                continue;
            }
            b'/' if next == Some(b'*') => {
                out.push_str(text.get(copied..at)?);
                space(&mut out);
                at = block_comment_end(bytes, at)?;
                copied = at;
                continue;
            }
            _ if byte.is_ascii_whitespace() => {
                out.push_str(text.get(copied..at)?);
                space(&mut out);
                while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                    at = at.saturating_add(1);
                }
                copied = at;
                continue;
            }
            b'"' => Some(string_end(bytes, at)?),
            b'r' | b'b' | b'c' if !after_ident => raw_string_end(bytes, at),
            b'\'' => char_end(text, at),
            _ => None,
        };
        at = literal_end.unwrap_or_else(|| at.saturating_add(1));
    }
    out.push_str(text.get(copied..)?);
    Some(out.trim_end().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(left: &str, right: &str) -> bool {
        let digest = |text: &str| comment_free_digest(text.as_bytes());
        digest(left).is_some() && digest(left) == digest(right)
    }

    #[test]
    fn comments_and_whitespace_do_not_change_the_digest() {
        let base = "use serde::Serialize;\nfn main() {}\n";
        for edited in [
            "use serde::Serialize;\nfn main() {} // trailing\n",
            "// head\nuse serde::Serialize;\n/// doc\nfn main() {}\n",
            "use serde::Serialize;\n/* a /* nested */ block */fn main() {}\n",
            "//! inner doc\nuse serde::Serialize;\nfn main() {}\n",
            "use  serde::Serialize;\n\n\nfn main()  {}\n",
        ] {
            assert!(same(base, edited), "{edited}");
        }
    }

    #[test]
    fn code_edits_change_the_digest() {
        let base = "use serde::Serialize;\nfn main() {}\n";
        for edited in [
            "use serde::Serialize;\nuse std::fmt;\nfn main() {}\n",
            "use serde::Deserialize;\nfn main() {}\n",
            "use serde::Serialize;\nfn main() { serde_json::to_string(&1); }\n",
            "use serde::Serialize;\nmod extra;\nfn main() {}\n",
            "use serde::Serialize;\nfn main() { let a = 1; }\n",
        ] {
            assert!(!same(base, edited), "{edited}");
        }
    }

    #[test]
    fn comment_markers_inside_literals_are_code() {
        let base = "const A: &str = \"// not a comment\";\n";
        assert!(!same(base, "const A: &str = \"\";\n"));
        assert!(!same(
            "const A: &str = r#\"/* x \" */\"#;\nuse a::b;\n",
            "const A: &str = r#\"\"#;\nuse a::b;\n"
        ));
        assert!(!same(
            "const Q: char = '\"'; use a::b; // c\n",
            "const Q: char = '\"';\n"
        ));
        assert!(!same(
            "const A: &str = \"\\\"// x\";\n",
            "const A: &str = \"\\\"\";\n"
        ));
        assert!(!same("let q = b\"//\";\n", "let q = b\"\";\n"));
        assert!(same(
            "fn f<'a>(x: &'a str) {} // note\n",
            "fn f<'a>(x: &'a str) {}\n"
        ));
    }

    #[test]
    fn a_comment_between_tokens_still_separates_them() {
        assert!(!same("let ab = 1;\n", "let a/**/b = 1;\n"));
    }

    #[test]
    fn unlexable_text_has_no_digest() {
        for text in ["/* open", "let s = \"open", "let s = r#\"open"] {
            assert_eq!(comment_free_digest(text.as_bytes()), None, "{text}");
        }
        assert_eq!(comment_free_digest(&[0xff, 0xfe]), None);
    }
}
