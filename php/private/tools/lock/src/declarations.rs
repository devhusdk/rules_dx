use alloc::collections::BTreeSet;
use alloc::string::FromUtf8Error;

#[derive(Clone, Copy)]
enum Frame<'source> {
    Code { braces: usize },
    Heredoc { label: &'source [u8], raw: bool },
    Quoted { end: u8 },
}

struct Lexer<'source> {
    frames: Vec<Frame<'source>>,
    rest: &'source [u8],
    tokens: Vec<&'source [u8]>,
}

#[derive(Default)]
pub(crate) struct Declared {
    pub(crate) classes: BTreeSet<String>,
    pub(crate) functions: BTreeSet<String>,
}

#[derive(Default)]
struct Nesting {
    class_bodies: Vec<usize>,
    open: usize,
    pending: Vec<usize>,
}

impl Nesting {
    fn expect_class_body(&mut self) {
        self.pending.push(self.open);
    }

    const fn in_class(&self) -> bool {
        !self.class_bodies.is_empty()
    }

    fn read(&mut self, token: &[u8]) {
        match token {
            b"{" if self.pending.last() == Some(&self.open) => {
                let _expected = self.pending.pop();
                self.class_bodies.push(self.open);
                self.open = self.open.saturating_add(1);
            }
            b"{" | b"(" => self.open = self.open.saturating_add(1),
            b"}" | b")" => {
                self.open = self.open.saturating_sub(1);
                if token == b"}" && self.class_bodies.last() == Some(&self.open) {
                    let _closed = self.class_bodies.pop();
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn declared(source: &[u8]) -> Declared {
    let tokens = Lexer::tokens(source);
    let mut found = Declared::default();
    let mut nesting = Nesting::default();
    let mut namespace: &[u8] = b"";
    let mut member = false;
    let mut rest = tokens.as_slice();
    while let Some((token, after)) = rest.split_first() {
        if !member && token.eq_ignore_ascii_case(b"namespace") {
            match after {
                [name, b";" | b"{", ..] => namespace = name,
                [b"{", ..] => namespace = b"",
                _ => {}
            }
        } else if !member
            && is_any(token, &[b"class", b"interface", b"trait", b"enum"])
            && let [name, next, ..] = after
            && name.iter().all(|byte| in_name(*byte))
            && !is_any(name, &[b"extends", b"implements"])
            && is_any(next, &[b"{", b":", b"extends", b"implements"])
        {
            found.classes.extend(qualified(namespace, name));
            nesting.expect_class_body();
        } else if !member
            && token.eq_ignore_ascii_case(b"class")
            && let [next, ..] = after
            && is_any(next, &[b"(", b"{", b"extends", b"implements"])
        {
            nesting.expect_class_body();
        } else if !nesting.in_class()
            && token.eq_ignore_ascii_case(b"function")
            && let [name, b"(", ..] | [b"&", name, b"(", ..] = after
            && name.first().is_some_and(|byte| starts_name(*byte))
        {
            found.functions.extend(qualified(namespace, name));
        }
        nesting.read(token);
        member = matches!(*token, b"->" | b"::");
        rest = after;
    }
    found
}

fn qualified(namespace: &[u8], name: &[u8]) -> Result<String, FromUtf8Error> {
    let parts: Vec<&[u8]> = [namespace, name]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    String::from_utf8(parts.join(&b'\\'))
}

fn is_any(word: &[u8], keywords: &[&[u8]]) -> bool {
    keywords
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

const fn starts_name(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphabetic() || !byte.is_ascii()
}

const fn in_name(byte: u8) -> bool {
    starts_name(byte) || byte.is_ascii_digit()
}

fn after<'source>(source: &'source [u8], end: &[u8]) -> &'source [u8] {
    source
        .windows(end.len())
        .position(|window| window == end)
        .and_then(|start| source.get(start.saturating_add(end.len())..))
        .unwrap_or_default()
}

fn heredoc(source: &[u8]) -> Option<(Frame<'_>, &[u8])> {
    let opened = source.strip_prefix(b"<<<")?.trim_ascii_start();
    let quote = opened
        .first()
        .copied()
        .filter(|byte| matches!(byte, b'\'' | b'"'));
    let named = opened.get(usize::from(quote.is_some())..)?;
    let length = named
        .iter()
        .position(|byte| !in_name(*byte))
        .unwrap_or(named.len());
    let (label, closing) = named.split_at_checked(length)?;
    if !label.first().is_some_and(|byte| starts_name(*byte)) {
        return None;
    }
    let body = match quote {
        Some(end) => closing.strip_prefix(&[end])?,
        None => closing,
    };
    let raw = quote == Some(b'\'');
    matches!(body.first(), Some(b'\n' | b'\r')).then_some((Frame::Heredoc { label, raw }, body))
}

impl<'source> Lexer<'source> {
    fn tokens(source: &'source [u8]) -> Vec<&'source [u8]> {
        let mut lexer = Self {
            frames: Vec::new(),
            rest: source,
            tokens: Vec::new(),
        };
        lexer.skip_html();
        while !lexer.rest.is_empty() {
            match lexer.frames.last().copied() {
                None => lexer.code(None),
                Some(Frame::Code { braces }) => lexer.code(Some(braces)),
                Some(Frame::Heredoc { label, raw }) => lexer.heredoc_text(label, raw),
                Some(Frame::Quoted { end }) => lexer.quoted_text(end),
            }
        }
        lexer.tokens
    }

    fn skip(&mut self, count: usize) {
        self.rest = self.rest.get(count..).unwrap_or_default();
    }

    fn skip_html(&mut self) {
        loop {
            self.rest = after(self.rest, b"<?");
            let is_xml = self
                .rest
                .first_chunk::<3>()
                .is_some_and(|name| name.eq_ignore_ascii_case(b"xml"));
            if !is_xml {
                break;
            }
        }
        if self
            .rest
            .first_chunk::<3>()
            .is_some_and(|name| name.eq_ignore_ascii_case(b"php"))
        {
            self.skip(3);
        }
    }

    fn take(&mut self, belongs: impl Fn(u8) -> bool) -> &'source [u8] {
        let length = self
            .rest
            .iter()
            .position(|byte| !belongs(*byte))
            .unwrap_or(self.rest.len());
        let (taken, rest) = self.rest.split_at_checked(length).unwrap_or_default();
        self.rest = rest;
        taken
    }

    fn push(&mut self, token: &'source [u8]) {
        if self.frames.is_empty() {
            self.tokens.push(token);
        }
    }

    fn code(&mut self, braces: Option<usize>) {
        match self.rest {
            [b'?', b'>', ..] if braces.is_none() => {
                self.push(b";");
                self.skip(2);
                self.skip_html();
            }
            [b'#', b'[', ..] | [b'-', b'>', ..] | [b':', b':', ..] => self.sign(2),
            [b'#', ..] | [b'/', b'/', ..] => self.line_comment(),
            [b'/', b'*', body @ ..] => self.rest = after(body, b"*/"),
            [b'\'', ..] => {
                self.sign(1);
                self.single_quoted();
            }
            [end @ (b'"' | b'`'), ..] => {
                self.sign(1);
                self.frames.push(Frame::Quoted { end: *end });
            }
            [b'$', ..] => {
                self.sign(1);
                let _variable = self.take(in_name);
            }
            [b'{', ..] => {
                self.sign(1);
                self.set_braces(braces.map(|open| open.saturating_add(1)));
            }
            [b'}', ..] => {
                self.sign(1);
                if braces == Some(0) {
                    let _closed = self.frames.pop();
                } else {
                    self.set_braces(braces.map(|open| open.saturating_sub(1)));
                }
            }
            [byte, ..] if byte.is_ascii_whitespace() => self.skip(1),
            [byte, ..] if byte.is_ascii_digit() => {
                self.sign(1);
                let _number = self.take(in_name);
            }
            [byte, ..] if *byte == b'\\' || starts_name(*byte) => self.word(),
            [_, ..] => {
                if let Some((frame, text)) = heredoc(self.rest) {
                    self.sign(3);
                    self.frames.push(frame);
                    self.rest = text;
                } else {
                    self.sign(1);
                }
            }
            [] => {}
        }
    }

    fn sign(&mut self, length: usize) {
        let (sign, rest) = self.rest.split_at_checked(length).unwrap_or_default();
        self.push(sign);
        self.rest = rest;
    }

    fn set_braces(&mut self, braces: Option<usize>) {
        if let (Some(open), Some(frame)) = (braces, self.frames.last_mut()) {
            *frame = Frame::Code { braces: open };
        }
    }

    fn word(&mut self) {
        let word = self.take(|byte| byte == b'\\' || in_name(byte));
        let halts = word.eq_ignore_ascii_case(b"__halt_compiler")
            && !matches!(self.tokens.last(), Some(&(b"->" | b"::")));
        self.push(word);
        if halts {
            self.rest = b"";
        }
    }

    fn line_comment(&mut self) {
        while !matches!(self.rest, [] | [b'\n' | b'\r', ..] | [b'?', b'>', ..]) {
            self.skip(1);
        }
    }

    fn single_quoted(&mut self) {
        loop {
            match self.rest {
                [] => break,
                [b'\\', ..] => self.skip(2),
                [b'\'', ..] => {
                    self.skip(1);
                    break;
                }
                _ => self.skip(1),
            }
        }
    }

    fn quoted_text(&mut self, end: u8) {
        if self.rest.first() == Some(&end) {
            self.skip(1);
            let _closed = self.frames.pop();
        } else if self.rest.first() == Some(&b'\\') {
            self.skip(2);
        } else {
            self.text();
        }
    }

    fn heredoc_text(&mut self, label: &[u8], raw: bool) {
        match self.rest {
            [b'\n' | b'\r', ..] => {
                self.skip(1);
                let line = self.rest.trim_ascii_start();
                if let Some(rest) = line.strip_prefix(label)
                    && !rest.first().is_some_and(|byte| in_name(*byte))
                {
                    self.rest = rest;
                    let _closed = self.frames.pop();
                }
            }
            [b'\\', escaped, ..] if !raw && !matches!(escaped, b'\n' | b'\r') => self.skip(2),
            _ if raw => self.skip(1),
            _ => self.text(),
        }
    }

    fn text(&mut self) {
        match self.rest {
            [b'{', b'$', ..] => {
                self.skip(1);
                self.frames.push(Frame::Code { braces: 0 });
            }
            [b'$', b'{', ..] => {
                self.skip(2);
                self.frames.push(Frame::Code { braces: 0 });
            }
            _ => self.skip(1),
        }
    }
}
