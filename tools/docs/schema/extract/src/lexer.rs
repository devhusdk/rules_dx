#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum SyntaxError {
    #[error("line {line}: a string or comment has no end")]
    Unterminated { line: u64 },
    #[error("line {line}: expected {expected}, found '{found}'")]
    Unexpected {
        expected: String,
        found: String,
        line: u64,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Syntax {
    pub block_comments: bool,
    pub doc_line: Option<&'static str>,
    pub line_comments: &'static [&'static str],
    pub quotes: &'static [char],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Comment {
    pub doc: bool,
    pub line: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Token<'text> {
    pub comments: Vec<Comment>,
    pub line: u64,
    pub spaced: bool,
    pub text: &'text str,
}

impl Token<'_> {
    pub(crate) fn is_word(&self) -> bool {
        self.text
            .starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
    }
}

struct Lexer<'text> {
    comments: Vec<Comment>,
    line: u64,
    rest: &'text str,
    spaced: bool,
    syntax: Syntax,
    tokens: Vec<Token<'text>>,
}

impl<'text> Lexer<'text> {
    fn block_comment(&mut self) -> Result<(), SyntaxError> {
        let end = self
            .rest
            .get(2..)
            .and_then(|body| body.find("*/"))
            .ok_or(SyntaxError::Unterminated { line: self.line })?;
        let line = self.line;
        let raw = self.take(end + 4);
        let doc = raw.starts_with("/**") && raw.len() > 4;
        let body = raw.trim_start_matches('/').trim_end_matches('/');
        let text = body
            .trim_matches('*')
            .lines()
            .map(|entry| {
                let entry = entry.trim();
                let entry = entry.strip_prefix('*').unwrap_or(entry);
                entry.strip_prefix(' ').unwrap_or(entry).trim_end()
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.comments.push(Comment {
            doc,
            line,
            text: text.trim().to_owned(),
        });
        Ok(())
    }

    fn line_comment(&mut self, marker: &str) {
        let end = self.rest.find('\n').unwrap_or(self.rest.len());
        let line = self.line;
        let raw = self.take(end);
        let doc_marker = self
            .syntax
            .doc_line
            .filter(|doc_marker| raw.starts_with(doc_marker));
        let body = raw
            .get(doc_marker.unwrap_or(marker).len()..)
            .unwrap_or_default();
        self.comments.push(Comment {
            doc: doc_marker.is_some(),
            line,
            text: body.strip_prefix(' ').unwrap_or(body).trim_end().to_owned(),
        });
    }

    fn quoted_end(&self, quote: char) -> Result<usize, SyntaxError> {
        let mut escaped = false;
        for (index, letter) in self.rest.char_indices().skip(1) {
            if escaped {
                escaped = false;
            } else if letter == '\\' {
                escaped = true;
            } else if letter == quote {
                return Ok(index + letter.len_utf8());
            }
        }
        Err(SyntaxError::Unterminated { line: self.line })
    }

    fn run(mut self) -> Result<Vec<Token<'text>>, SyntaxError> {
        while let Some(first) = self.rest.chars().next() {
            if first.is_whitespace() || first == '\u{feff}' {
                let _blank = self.take(first.len_utf8());
                continue;
            }
            let marker = self
                .syntax
                .line_comments
                .iter()
                .find(|marker| self.rest.starts_with(**marker));
            if let Some(marker) = marker {
                self.line_comment(marker);
                self.spaced = true;
                continue;
            }
            if self.syntax.block_comments && self.rest.starts_with("/*") {
                self.block_comment()?;
                self.spaced = true;
                continue;
            }
            let length = if self.syntax.quotes.contains(&first) {
                self.quoted_end(first)?
            } else if is_word_char(first) {
                self.rest
                    .find(|letter| !is_word_char(letter) && letter != '.')
                    .unwrap_or(self.rest.len())
            } else {
                first.len_utf8()
            };
            self.push(length);
        }
        self.push(0);
        Ok(self.tokens)
    }

    fn push(&mut self, length: usize) {
        let line = self.line;
        let spaced = self.spaced;
        let text = self.take(length);
        self.spaced = false;
        self.tokens.push(Token {
            comments: std::mem::take(&mut self.comments),
            line,
            spaced,
            text,
        });
    }

    fn take(&mut self, length: usize) -> &'text str {
        let (taken, rest) = self.rest.split_at(length);
        self.rest = rest;
        self.line += taken.matches('\n').count() as u64;
        self.spaced |= taken.chars().all(char::is_whitespace);
        taken
    }
}

fn is_word_char(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

pub(crate) struct Cursor<'text> {
    at: usize,
    tokens: Vec<Token<'text>>,
}

impl<'text> Cursor<'text> {
    pub(crate) fn new(text: &'text str, syntax: Syntax) -> Result<Self, SyntaxError> {
        let lexer = Lexer {
            comments: Vec::new(),
            line: 1,
            rest: text,
            spaced: false,
            syntax,
            tokens: Vec::new(),
        };
        Ok(Self {
            at: 0,
            tokens: lexer.run()?,
        })
    }

    pub(crate) fn advance(&mut self) {
        if !self.is_end() {
            self.at += 1;
        }
    }

    pub(crate) fn at(&self) -> usize {
        self.at
    }

    pub(crate) fn doc(&self) -> String {
        let comments = self
            .tokens
            .get(self.at)
            .map_or(&[][..], |token| token.comments.as_slice());
        let trailing = comments
            .iter()
            .rev()
            .take_while(|comment| comment.doc)
            .count();
        comments
            .iter()
            .skip(comments.len() - trailing)
            .map(|comment| comment.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(crate) fn eat(&mut self, text: &str) -> bool {
        let found = self.is(text);
        if found {
            self.advance();
        }
        found
    }

    pub(crate) fn expect(&mut self, text: &str) -> Result<(), SyntaxError> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("'{text}'")))
        }
    }

    pub(crate) fn is(&self, text: &str) -> bool {
        !self.is_end() && self.text() == text
    }

    pub(crate) fn is_end(&self) -> bool {
        self.at + 1 >= self.tokens.len()
    }

    pub(crate) fn line(&self) -> u64 {
        self.tokens.get(self.at).map_or(0, |token| token.line)
    }

    pub(crate) fn peek(&self, ahead: usize) -> &'text str {
        self.tokens
            .get(self.at + ahead)
            .map_or("", |token| token.text)
    }

    pub(crate) fn skip_group(&mut self) -> Result<(), SyntaxError> {
        let mut depth = 0_u32;
        loop {
            if self.is_end() {
                return Err(self.unexpected("a closing bracket"));
            }
            match self.text() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.advance();
            if depth == 0 {
                return Ok(());
            }
        }
    }

    pub(crate) fn skip_past(&mut self, end: &str) -> Result<(), SyntaxError> {
        self.skip_until(&[end])?;
        self.expect(end)
    }

    pub(crate) fn skip_until(&mut self, ends: &[&str]) -> Result<(), SyntaxError> {
        while !ends.contains(&self.text()) {
            if self.is_end() {
                return Err(self.unexpected(&format!("'{}'", ends.join("' or '"))));
            }
            if matches!(self.text(), "(" | "[" | "{") {
                self.skip_group()?;
            } else {
                self.advance();
            }
        }
        Ok(())
    }

    pub(crate) fn source(&self, from: usize, to: usize) -> String {
        render(self.tokens.get(from..to).unwrap_or_default())
    }

    pub(crate) fn text(&self) -> &'text str {
        self.peek(0)
    }

    pub(crate) fn tokens(&self, from: usize, to: usize) -> &[Token<'text>] {
        self.tokens.get(from..to).unwrap_or_default()
    }

    pub(crate) fn unexpected(&self, expected: &str) -> SyntaxError {
        let found = self.text();
        SyntaxError::Unexpected {
            expected: expected.to_owned(),
            found: if found.is_empty() {
                "end of file".to_owned()
            } else {
                found.to_owned()
            },
            line: self.line(),
        }
    }

    pub(crate) fn word(&mut self) -> Result<&'text str, SyntaxError> {
        let is_word = self.tokens.get(self.at).is_some_and(Token::is_word);
        if !is_word {
            return Err(self.unexpected("a name"));
        }
        let text = self.text();
        self.advance();
        Ok(text)
    }
}

pub(crate) fn render(tokens: &[Token<'_>]) -> String {
    let mut out = String::new();
    for token in tokens {
        if token.spaced && !out.is_empty() {
            out.push(' ');
        }
        out.push_str(token.text);
    }
    out
}
