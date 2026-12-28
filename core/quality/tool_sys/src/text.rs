use std::borrow::Cow;

#[inline]
#[must_use]
pub fn plain_stderr(stderr: &[u8]) -> String {
    strip_ansi(&String::from_utf8_lossy(stderr)).replace('\r', "\n")
}

#[inline]
#[must_use]
pub fn strip_ansi(text: &str) -> Cow<'_, str> {
    if !text.contains("\u{1b}[") && !text.contains("\u{1b}]") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.next_if_eq(&'[').is_some() {
            let _end = chars.find(|code| ('@'..='~').contains(code));
        } else if ch == '\u{1b}' && chars.next_if_eq(&']').is_some() {
            while let Some(part) = chars.next() {
                if part == '\u{7}' || part == '\u{1b}' && chars.next_if_eq(&'\\').is_some() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}
