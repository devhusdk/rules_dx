use crate::Error;

#[derive(Debug)]
pub(crate) struct Cursor<'text> {
    at: usize,
    text: &'text str,
}

impl<'text> Cursor<'text> {
    pub(crate) const fn new(text: &'text str) -> Self {
        Self { at: 0, text }
    }

    pub(crate) fn between(&mut self, open: &str, close: &str) -> Result<&'text str, Error> {
        let _open = self.skip(open.len());
        let end = self
            .rest()
            .find(close)
            .ok_or_else(|| self.error(&format!("unclosed {open}")))?;
        let inner = self.skip(end);
        let _close = self.skip(close.len());
        Ok(inner)
    }

    pub(crate) fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            let _token = self.skip(token.len());
        }
        found
    }

    pub(crate) fn error(&self, what: &str) -> Error {
        let before = self.text.get(..self.at).unwrap_or(self.text);
        Error::at(before.matches('\n').count().saturating_add(1), what)
    }

    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    pub(crate) fn quoted(&mut self, quote: char) -> Result<&'text str, Error> {
        let _open = self.skip(1);
        let end = string_end(self.rest(), quote).ok_or_else(|| self.error("unclosed string"))?;
        let value = self.skip(end);
        let _close = self.skip(1);
        Ok(value)
    }

    pub(crate) fn rest(&self) -> &'text str {
        self.text.get(self.at..).unwrap_or_default()
    }

    pub(crate) fn rest_of_line(&mut self) -> &'text str {
        self.until(|ch| ch == '\n')
    }

    pub(crate) fn skip(&mut self, len: usize) -> &'text str {
        let skipped = self.rest().get(..len).unwrap_or_default();
        self.at = self.at.saturating_add(skipped.len());
        skipped
    }

    pub(crate) fn until(&mut self, stop: impl Fn(char) -> bool) -> &'text str {
        let rest = self.rest();
        self.skip(rest.find(stop).unwrap_or(rest.len()))
    }
}

pub(crate) fn unescaped(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        out.extend(if ch == '\\' { chars.next() } else { Some(ch) });
    }
    out
}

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
