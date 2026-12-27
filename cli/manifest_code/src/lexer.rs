use core::ops::Range;

#[derive(Clone, Copy, Debug)]
pub struct Syntax {
    pub file: &'static str,
    pub advice: &'static str,
    pub line_comments: &'static [&'static str],
    pub block_comments: &'static [(&'static str, &'static str)],
    pub quotes: &'static [Quote],
    pub word_lists: &'static [&'static str],
    pub symbol: Option<char>,
    pub long_brackets: bool,
    pub sigils: bool,
    pub pairs: &'static [&'static str],
    pub operators: &'static [&'static str],
    pub constants: &'static [&'static str],
    pub calls: bool,
    pub trailing_comma: bool,
    pub indent: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub mark: &'static str,
    pub code: &'static [&'static str],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Shape {
    Text(String),
    Code,
    Words(Vec<String>),
    Symbol(String),
    Word(String),
    Mark(&'static str),
    Other(char),
    Unclosed(&'static str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Token {
    pub(crate) shape: Shape,
    pub(crate) span: Range<usize>,
    pub(crate) line: usize,
}

const MARKS: &[&str] = &[
    "..<", "...", "===", "<<<", ">>>", "=>", "==", "!=", ">=", "<=", "&&", "||", "->", "|>", "<>",
    "..", "%{", "(", ")", "[", "]", "{", "}", ",", ";", ":", "=", "+", "-", "@", "|", "&", "<",
    ">", ".", "?", "!", "%", "$", "*", "/", "#", "~", "\\",
];

pub(crate) fn tokens(syntax: &Syntax, text: &str) -> Vec<Token> {
    let mut lexer = Lexer {
        syntax,
        text,
        at: text
            .len()
            .saturating_sub(text.trim_start_matches('\u{feff}').len()),
        line: 1,
        after: None,
    };
    let mut found = Vec::new();
    while let Some(token) = lexer.token() {
        lexer.after = Some(token.span.end);
        found.push(token);
    }
    found
}

pub(crate) fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        same => same,
    }
}

struct Lexer<'text> {
    syntax: &'text Syntax,
    text: &'text str,
    at: usize,
    line: usize,
    after: Option<usize>,
}

impl<'text> Lexer<'text> {
    fn rest(&self) -> &'text str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn advance(&mut self, bytes: usize) {
        let taken = self.rest().get(..bytes).unwrap_or_else(|| self.rest());
        self.line = self.line.saturating_add(taken.matches('\n').count());
        self.at = self.at.saturating_add(taken.len());
    }

    fn skip_blank(&mut self) {
        loop {
            let rest = self.rest();
            let blank = rest.len().saturating_sub(rest.trim_start().len());
            let comment = self
                .syntax
                .block_comments
                .iter()
                .find(|(open, _)| rest.starts_with(open))
                .map(|(open, close)| past(rest, open.len(), close))
                .or_else(|| {
                    self.syntax
                        .line_comments
                        .iter()
                        .any(|open| rest.starts_with(open))
                        .then(|| rest.find('\n').unwrap_or(rest.len()))
                });
            match comment {
                _ if blank > 0 => self.advance(blank),
                Some(length) => self.advance(length),
                None => return,
            }
        }
    }

    fn token(&mut self) -> Option<Token> {
        self.skip_blank();
        let start = self.at;
        let line = self.line;
        let (shape, length) = self.shape()?;
        self.advance(length);
        Some(Token {
            shape,
            span: start..self.at,
            line,
        })
    }

    fn shape(&self) -> Option<(Shape, usize)> {
        let rest = self.rest();
        let first = rest.chars().next()?;
        let found = self
            .words(rest)
            .or_else(|| self.sigil(rest))
            .or_else(|| self.long(rest))
            .or_else(|| self.quoted(rest))
            .or_else(|| self.symbol(rest));
        Some(found.unwrap_or_else(|| {
            let word = word_length(rest);
            if word > 0 {
                return (Shape::Word(prefix(rest, word)), word);
            }
            MARKS
                .iter()
                .find(|mark| rest.starts_with(**mark))
                .map_or_else(
                    || (Shape::Other(first), first.len_utf8()),
                    |mark| (Shape::Mark(mark), mark.len()),
                )
        }))
    }

    fn words(&self, rest: &str) -> Option<(Shape, usize)> {
        let start = self
            .syntax
            .word_lists
            .iter()
            .find(|start| rest.starts_with(**start))?;
        let body = rest.get(start.len()..)?;
        let open = body
            .chars()
            .next()
            .filter(|ch| !ch.is_alphanumeric() && !ch.is_whitespace())?;
        let inner = body.get(open.len_utf8()..)?;
        let Some(end) = inner.find(closing(open)) else {
            return Some((Shape::Unclosed("word list"), rest.len()));
        };
        let after = inner.get(end..)?.get(closing(open).len_utf8()..)?;
        let suffix = usize::from(self.syntax.sigils && after.starts_with('a'));
        let words = inner
            .get(..end)?
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let used = rest
            .len()
            .saturating_sub(after.len())
            .saturating_add(suffix);
        Some((Shape::Words(words), used))
    }

    fn sigil(&self, rest: &str) -> Option<(Shape, usize)> {
        if !self.syntax.sigils {
            return None;
        }
        if let Some(after) = rest.strip_prefix('?') {
            let mut chars = after.chars().filter(|ch| !ch.is_whitespace());
            let first = chars.next()?;
            let escaped = if first == '\\' {
                chars.next().map_or(0, char::len_utf8)
            } else {
                0
            };
            let used = first.len_utf8().saturating_add(escaped).saturating_add(1);
            return Some((Shape::Code, used));
        }
        let after = rest.strip_prefix('~')?;
        let name = after
            .find(|ch: char| !ch.is_ascii_alphabetic())
            .filter(|length| *length > 0)?;
        let body = after.get(name..)?;
        let head = name.saturating_add(1);
        for heredoc in ["\"\"\"", "'''"] {
            if body.starts_with(heredoc) {
                let end = past(body, heredoc.len(), heredoc);
                return Some((Shape::Code, head.saturating_add(end)));
            }
        }
        let open = body.chars().next().filter(|ch| "/|\"'([{<".contains(*ch))?;
        let end = string_end(
            body.get(open.len_utf8()..)?,
            closing(open).encode_utf8(&mut [0; 4]),
        );
        Some(end.map_or((Shape::Unclosed("sigil"), rest.len()), |end| {
            let used = open.len_utf8().saturating_mul(2).saturating_add(end);
            (Shape::Code, head.saturating_add(used))
        }))
    }

    fn long(&self, rest: &str) -> Option<(Shape, usize)> {
        if !self.syntax.long_brackets {
            return None;
        }
        let after = rest.strip_prefix('[')?;
        let level = after
            .len()
            .saturating_sub(after.trim_start_matches('=').len());
        let body = after.get(level..)?.strip_prefix('[')?;
        let close = format!("]{}]", "=".repeat(level));
        let Some(end) = body.find(&close) else {
            return Some((Shape::Unclosed("long string"), rest.len()));
        };
        let inner = body.get(..end)?;
        let used = level
            .saturating_add(2)
            .saturating_mul(2)
            .saturating_add(end);
        Some((
            Shape::Text(inner.strip_prefix('\n').unwrap_or(inner).to_owned()),
            used,
        ))
    }

    fn quoted(&self, rest: &str) -> Option<(Shape, usize)> {
        let quote = self
            .syntax
            .quotes
            .iter()
            .find(|quote| rest.starts_with(quote.mark))?;
        let body = rest.get(quote.mark.len()..)?;
        let Some(end) = string_end(body, quote.mark) else {
            return Some((Shape::Unclosed("text"), rest.len()));
        };
        let inner = body.get(..end)?;
        let used = quote.mark.len().saturating_mul(2).saturating_add(end);
        Some((plain(quote, inner).map_or(Shape::Code, Shape::Text), used))
    }

    fn symbol(&self, rest: &str) -> Option<(Shape, usize)> {
        let mark = self.syntax.symbol?;
        let body = rest.strip_prefix(mark)?;
        if self.after == Some(self.at) && self.at > 0 && !self.follows_open() {
            return None;
        }
        let word = word_length(body);
        if word > 0 && !body.starts_with(|ch: char| ch.is_ascii_digit()) {
            let used = word.saturating_add(mark.len_utf8());
            return Some((Shape::Symbol(prefix(body, word)), used));
        }
        match self.quoted(body)? {
            (Shape::Text(name), length) => {
                Some((Shape::Symbol(name), length.saturating_add(mark.len_utf8())))
            }
            (other, length) => Some((other, length.saturating_add(mark.len_utf8()))),
        }
    }

    fn follows_open(&self) -> bool {
        self.text
            .get(..self.at)
            .is_some_and(|before| before.ends_with(['(', '[', '{', ',', ':', '=', '<', '>', '|']))
    }
}

fn past(text: &str, from: usize, close: &str) -> usize {
    text.get(from..)
        .and_then(|body| body.find(close))
        .map_or(text.len(), |end| {
            from.saturating_add(end).saturating_add(close.len())
        })
}

fn string_end(body: &str, close: &str) -> Option<usize> {
    let mut escaped = false;
    body.char_indices()
        .find(|&(at, ch)| {
            let closes = !escaped && body.get(at..).is_some_and(|rest| rest.starts_with(close));
            escaped = !escaped && ch == '\\';
            closes
        })
        .map(|(at, _)| at)
}

fn plain(quote: &Quote, inner: &str) -> Option<String> {
    let mut found = String::new();
    let mut at = 0_usize;
    while let Some(ch) = inner.get(at..)?.chars().next() {
        let rest = inner.get(at..)?;
        if quote.code.iter().any(|code| rest.starts_with(code)) {
            return None;
        }
        at = at.saturating_add(ch.len_utf8());
        if ch != '\\' {
            found.push(ch);
            continue;
        }
        let escaped = inner.get(at..)?.chars().next()?;
        at = at.saturating_add(escaped.len_utf8());
        match escaped {
            'n' => found.push('\n'),
            't' => found.push('\t'),
            letter if letter.is_alphanumeric() => return None,
            other => found.push(other),
        }
    }
    Some(found)
}

fn prefix(text: &str, length: usize) -> String {
    text.get(..length).unwrap_or_default().to_owned()
}

fn word_length(text: &str) -> usize {
    let part = |rest: &str| {
        rest.find(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .unwrap_or(rest.len())
    };
    let mut length = part(text);
    if length == 0 {
        return 0;
    }
    loop {
        let rest = text.get(length..).unwrap_or_default();
        let joined = ["::", "."].iter().find_map(|join| {
            let more = part(rest.strip_prefix(join)?);
            (more > 0).then(|| more.saturating_add(join.len()))
        });
        match joined {
            Some(more) => length = length.saturating_add(more),
            None => break,
        }
    }
    let rest = text.get(length..).unwrap_or_default();
    if rest.starts_with(['?', '!']) && !rest.get(1..).is_some_and(|more| more.starts_with('=')) {
        length = length.saturating_add(1);
    }
    length
}
