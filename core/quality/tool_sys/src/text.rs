use std::borrow::Cow;

#[inline]
#[must_use]
pub fn strip_ansi(text: &str) -> Cow<'_, str> {
    if !text.contains("\u{1b}[") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.next_if_eq(&'[').is_some() {
            let _end = chars.find(|code| ('@'..='~').contains(code));
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}
