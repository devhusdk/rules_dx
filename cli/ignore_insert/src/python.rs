use core::ops::Range;

const MAX_NESTING: usize = 150;

#[derive(Debug, Default)]
pub(crate) struct Layout {
    pub(crate) comments: Vec<Range<usize>>,
    pub(crate) line_starts: Vec<usize>,
    pub(crate) open_ends: Vec<Range<usize>>,
}

#[derive(Clone, Copy)]
struct Literal {
    formatted: bool,
    quote: u8,
    raw: bool,
    triple: bool,
}

struct Scanner<'text> {
    at: usize,
    layout: Layout,
    nesting: usize,
    text: &'text [u8],
}

pub(crate) fn scan(text: &str) -> Option<Layout> {
    let mut scanner = Scanner {
        at: 0,
        layout: Layout {
            line_starts: vec![0],
            ..Layout::default()
        },
        nesting: 0,
        text: text.as_bytes(),
    };
    scanner.code(None)?;
    scanner.layout.open_ends.push(text.len()..text.len());
    Some(scanner.layout)
}

impl Scanner<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.text.get(self.at.saturating_add(ahead)).copied()
    }

    fn skip(&mut self, bytes: usize) {
        self.at = self.at.saturating_add(bytes);
    }

    fn newline(&mut self, joined: bool) -> bool {
        let length = match (self.peek(0), self.peek(1)) {
            (Some(b'\r'), Some(b'\n')) => 2,
            (Some(b'\r' | b'\n'), _) => 1,
            _ => return false,
        };
        let start = self.at;
        self.skip(length);
        self.layout.line_starts.push(self.at);
        if !joined {
            self.layout.open_ends.push(start..self.at);
        }
        true
    }

    fn code(&mut self, replaced_in: Option<Literal>) -> Option<()> {
        let mut brackets = 0_usize;
        loop {
            let Some(byte) = self.peek(0) else {
                return replaced_in.is_none().then_some(());
            };
            match (byte, replaced_in) {
                (b'\n' | b'\r', _) => {
                    let _ended = self.newline(replaced_in.is_some());
                }
                (b'#', _) => self.comment(),
                (b'\\', _) => {
                    self.skip(1);
                    if !self.newline(true) {
                        return None;
                    }
                }
                (b'"' | b'\'', _) => self.string(byte)?,
                (b'}', Some(_)) if brackets == 0 => {
                    self.skip(1);
                    return Some(());
                }
                (b':', Some(literal)) if brackets == 0 => {
                    self.skip(1);
                    return self.format_spec(literal);
                }
                (b'(' | b'[' | b'{', _) => {
                    self.skip(1);
                    brackets = brackets.saturating_add(1);
                }
                (b')' | b']' | b'}', _) => {
                    self.skip(1);
                    brackets = brackets.saturating_sub(1);
                }
                _ => self.skip(1),
            }
        }
    }

    fn comment(&mut self) {
        let start = self.at;
        while self
            .peek(0)
            .is_some_and(|byte| !matches!(byte, b'\n' | b'\r'))
        {
            self.skip(1);
        }
        if self.nesting == 0 {
            self.layout.comments.push(start..self.at);
        }
    }

    fn prefix(&self) -> String {
        let before = self.text.get(..self.at).unwrap_or_default();
        let word = before
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
            .count();
        let word = before.get(before.len().saturating_sub(word)..);
        String::from_utf8_lossy(word.unwrap_or_default()).to_ascii_lowercase()
    }

    fn string(&mut self, quote: u8) -> Option<()> {
        let prefix = self.prefix();
        let formatted = matches!(prefix.as_str(), "f" | "fr" | "rf" | "t" | "tr" | "rt");
        let literal = Literal {
            formatted,
            quote,
            raw: formatted && prefix.contains('r'),
            triple: self.peek(1) == Some(quote) && self.peek(2) == Some(quote),
        };
        self.skip(if literal.triple { 3 } else { 1 });
        while !self.closes(literal) {
            match self.peek(0)? {
                b'{' if formatted && self.peek(1) == Some(b'{') => self.skip(2),
                b'{' if formatted => self.replacement(literal)?,
                _ => self.character(literal)?,
            }
        }
        self.skip(if literal.triple { 3 } else { 1 });
        Some(())
    }

    fn format_spec(&mut self, literal: Literal) -> Option<()> {
        while !self.closes(literal) {
            match self.peek(0)? {
                b'{' => self.replacement(literal)?,
                b'}' => {
                    self.skip(1);
                    return Some(());
                }
                _ => self.character(literal)?,
            }
        }
        None
    }

    fn closes(&self, literal: Literal) -> bool {
        let length = if literal.triple { 3 } else { 1 };
        (0..length).all(|ahead| self.peek(ahead) == Some(literal.quote))
    }

    fn replacement(&mut self, literal: Literal) -> Option<()> {
        if self.nesting >= MAX_NESTING {
            return None;
        }
        self.nesting = self.nesting.saturating_add(1);
        self.skip(1);
        self.code(Some(literal))?;
        self.nesting = self.nesting.saturating_sub(1);
        Some(())
    }

    fn character(&mut self, literal: Literal) -> Option<()> {
        if self.peek(0) != Some(b'\\') {
            if !self.newline(true) {
                self.skip(1);
            } else if !literal.triple {
                return None;
            }
            return Some(());
        }
        self.skip(1);
        match self.peek(0)? {
            b'{' | b'}' if literal.formatted => {}
            b'N' if literal.formatted && !literal.raw && self.peek(1) == Some(b'{') => {
                while self.peek(0)? != b'}' {
                    if self.newline(true) {
                        return None;
                    }
                    self.skip(1);
                }
                self.skip(1);
            }
            _ => {
                if !self.newline(true) {
                    self.skip(1);
                }
            }
        }
        Some(())
    }
}
