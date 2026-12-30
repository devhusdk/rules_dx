use std::path::PathBuf;

#[cfg(unix)]
#[must_use]
#[inline]
pub fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
#[must_use]
#[inline]
pub fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

fn hex_pair(pair: &[u8]) -> Option<u8> {
    let [high, low] = pair else {
        return None;
    };
    let value = char::from(*high).to_digit(16)? * 16 + char::from(*low).to_digit(16)?;
    u8::try_from(value).ok()
}

#[must_use]
#[inline]
pub fn percent_decoded(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let decoded = tail.get(..2).filter(|_| byte == b'%').and_then(hex_pair);
        if let Some(value) = decoded {
            out.push(value);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_sign_that_starts_no_escape_stays_as_written() {
        for (text, want) in [
            ("a%20b", &b"a b"[..]),
            ("a%2520b", b"a%20b"),
            ("%c3%A6", b"\xc3\xa6"),
            ("50%", b"50%"),
            ("50%2", b"50%2"),
            ("%zz", b"%zz"),
            ("%+5", b"%+5"),
            ("%\u{e6}x", b"%\xc3\xa6x"),
            ("a%FFb", b"a\xffb"),
        ] {
            assert_eq!(percent_decoded(text), want, "{text}");
        }
    }
}
