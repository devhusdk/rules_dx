use crate::{Error, checked};

const OPERATORS: [&str; 19] = [
    "and", "cmp", "eq", "for", "foreach", "ge", "gt", "if", "isa", "le", "lt", "ne", "or",
    "unless", "until", "while", "x", "xor", "not",
];
const BEFORE_PATTERN: [&str; 5] = ["grep", "join", "map", "return", "split"];

pub(crate) enum Token<'text> {
    Punct(usize, char),
    Text(usize, &'text str),
    Variable,
    Word(usize, &'text str),
}

pub(crate) fn tokens(source: &str) -> Result<Vec<Token<'_>>, Error> {
    let start = source.len().saturating_sub(checked(source)?.len());
    let mut lexer = Lexer {
        at: start,
        found: Vec::new(),
        literal: None,
        long_string: None,
        source,
        start,
        term: false,
    };
    while let Some(first) = lexer.rest().chars().next() {
        if matches!(lexer.word(), "__END__" | "__DATA__") {
            break;
        }
        lexer.step(first)?;
    }
    Ok(lexer.found)
}

pub(crate) fn is_number(word: &str) -> bool {
    word.strip_prefix('v')
        .unwrap_or(word)
        .starts_with(|ch: char| ch.is_ascii_digit())
}

pub(crate) fn unclosed(source: &str, at: usize) -> Error {
    on_line(source, at, "unclosed string on")
}

pub(crate) fn unfinished(source: &str, at: usize) -> Error {
    on_line(source, at, "missing ';' after")
}

pub(crate) fn on_line(source: &str, at: usize, problem: &str) -> Error {
    let before = source.get(..at).unwrap_or(source);
    let line = before.matches('\n').count().saturating_add(1);
    Error {
        line: Some(line),
        message: format!("{problem} line {line}"),
    }
}

struct Lexer<'text> {
    at: usize,
    found: Vec<Token<'text>>,
    literal: Option<usize>,
    long_string: Option<usize>,
    source: &'text str,
    start: usize,
    term: bool,
}

impl<'text> Lexer<'text> {
    fn after(&self, at: usize) -> &'text str {
        self.source.get(at..).unwrap_or_default()
    }

    fn before(&self) -> &'text str {
        self.source.get(self.start..self.at).unwrap_or_default()
    }

    fn body(&self, open_at: usize) -> Result<usize, Error> {
        let mut chars = self.after(open_at).char_indices();
        let open = chars.next().map_or('\'', |(_, ch)| ch);
        let close = closing(open);
        let mut depth = 0_usize;
        while let Some((at, ch)) = chars.next() {
            if ch == '\\' {
                let _escaped = chars.next();
            } else if ch == close && depth == 0 {
                return Ok(open_at.saturating_add(at).saturating_add(ch.len_utf8()));
            } else if ch == close {
                depth = depth.saturating_sub(1);
            } else if ch == open {
                depth = depth.saturating_add(1);
            }
        }
        Err(unclosed(self.source, self.long_string.unwrap_or(open_at)))
    }

    fn code_after(&self, from: usize) -> usize {
        let mut at = from;
        loop {
            let rest = self.after(at);
            let code = rest.trim_start();
            at = at.saturating_add(rest.len().saturating_sub(code.len()));
            if at == from || !code.starts_with('#') {
                return at;
            }
            at = at.saturating_add(line_end(code));
        }
    }

    fn end_term(&mut self, end: usize) {
        self.literal = Some(self.at);
        self.term = true;
        self.at = end;
    }

    fn operator(&mut self, ch: char, length: usize, term: bool) {
        self.found.push(Token::Punct(self.at, ch));
        self.literal = None;
        self.term = term;
        self.at = self.at.saturating_add(length);
    }

    fn pod_end(&self) -> usize {
        let rest = self.rest();
        let end = rest
            .match_indices("\n=cut")
            .map(|(at, cut)| at.saturating_add(cut.len()))
            .find(|&at| {
                !rest
                    .get(at..)
                    .is_some_and(|tail| tail.starts_with(|ch: char| ch.is_ascii_alphabetic()))
            })
            .map_or(rest.len(), |at| {
                at.saturating_add(line_end(rest.get(at..).unwrap_or_default()))
            });
        self.at.saturating_add(end)
    }

    fn punct(&mut self, ch: char) {
        if ch == ';' {
            self.long_string = None;
        }
        self.operator(ch, ch.len_utf8(), matches!(ch, ')' | ']' | '}'));
    }

    fn quoted(&mut self, name: &str, open: usize) -> Result<(), Error> {
        self.refuse_after_literal()?;
        let mut end = self.body(open)?;
        let delimiter = self.after(open).chars().next().map_or(1, char::len_utf8);
        let first = open.saturating_add(delimiter);
        let inner = self
            .source
            .get(first..end.saturating_sub(delimiter))
            .unwrap_or_default();
        match name {
            "q" | "qq" => self.found.push(Token::Text(first, inner)),
            "qw" => {
                let mut at = first;
                for part in inner.split_inclusive(char::is_whitespace) {
                    let word = part.trim_end();
                    if !word.is_empty() {
                        self.found.push(Token::Text(at, word));
                        self.found.push(Token::Punct(at, ','));
                    }
                    at = at.saturating_add(part.len());
                }
            }
            _ => {
                if matches!(name, "s" | "tr" | "y") {
                    let bracket = self.after(open).starts_with(|ch: char| closing(ch) != ch);
                    end = self.body(if bracket {
                        self.code_after(end)
                    } else {
                        end.saturating_sub(delimiter)
                    })?;
                }
                self.found.push(Token::Punct(self.at, '/'));
                end = end.saturating_add(name_length(self.after(end)));
            }
        }
        self.end_term(end);
        Ok(())
    }

    fn quote_start(&self, name: &str) -> Option<usize> {
        if !matches!(
            name,
            "m" | "q" | "qq" | "qr" | "qw" | "qx" | "s" | "tr" | "y"
        ) || (name == "s" && self.before().ends_with('-'))
        {
            return None;
        }
        let end = self.at.saturating_add(name.len());
        let open = self.code_after(end);
        let rest = self.after(open);
        let plain = rest.is_empty()
            || rest.starts_with("=>")
            || rest.starts_with('}')
            || rest.starts_with("::");
        (!plain).then_some(open)
    }

    fn refuse_after_literal(&self) -> Result<(), Error> {
        self.literal.map_or(Ok(()), |at| {
            Err(self.long_string.map_or_else(
                || unfinished(self.source, at),
                |long| unclosed(self.source, long),
            ))
        })
    }

    fn rest(&self) -> &'text str {
        self.after(self.at)
    }

    fn step(&mut self, first: char) -> Result<(), Error> {
        let rest = self.rest();
        match first {
            '#' => self.at = self.at.saturating_add(line_end(rest)),
            _ if first.is_whitespace() => self.at = self.at.saturating_add(first.len_utf8()),
            '=' if starts_pod(self.before(), rest) => self.at = self.pod_end(),
            '"' | '\'' => {
                self.refuse_after_literal()?;
                let end = self.body(self.at)?;
                let open = self.at.saturating_add(1);
                let text = self
                    .source
                    .get(open..end.saturating_sub(1))
                    .unwrap_or_default();
                if text.contains('\n') {
                    self.long_string = self.long_string.or(Some(self.at));
                }
                self.found.push(Token::Text(open, text));
                self.end_term(end);
            }
            '`' => self.quoted("qx", self.at)?,
            '/' if self.term && rest.starts_with("//") => self.operator(first, 2, false),
            '+' | '-' if self.term && (rest.starts_with("++") || rest.starts_with("--")) => {
                self.operator(first, 2, true);
            }
            '/' if !self.term => self.quoted("m", self.at)?,
            '<' if starts_here_document(rest) => {
                return Err(on_line(
                    self.source,
                    self.at,
                    "unsupported here-document on",
                ));
            }
            '$' => {
                self.refuse_after_literal()?;
                self.variable();
            }
            _ if is_name(first) => self.step_word()?,
            _ => self.punct(first),
        }
        Ok(())
    }

    fn step_word(&mut self) -> Result<(), Error> {
        let name = self.rest();
        let name = name.get(..name_length(name)).unwrap_or_default();
        if ["$", "$#", "%", "->", "::", "@"]
            .iter()
            .any(|sigil| self.before().ends_with(sigil))
        {
            self.found.push(Token::Variable);
            self.at = self.at.saturating_add(name.len());
            self.literal = None;
            self.term = true;
            return Ok(());
        }
        if let Some(open) = self.quote_start(name) {
            return self.quoted(name, open);
        }
        let word = if self.term && is_repetition(name) {
            "x"
        } else {
            self.word()
        };
        let operator = OPERATORS.contains(&word);
        if !operator {
            self.refuse_after_literal()?;
        }
        let imports = matches!(
            *self.found,
            [.., Token::Word(_, "use" | "no"), Token::Word(..)]
        );
        self.found.push(Token::Word(self.at, word));
        self.literal = (is_number(word) && !imports).then_some(self.at);
        self.term = !operator && !BEFORE_PATTERN.contains(&word);
        self.at = self.at.saturating_add(word.len());
        Ok(())
    }

    fn variable(&mut self) {
        let rest = self.rest();
        let name = rest.trim_start_matches('$');
        let sigils = rest.len().saturating_sub(name.len());
        let special = name
            .chars()
            .next()
            .filter(|&ch| sigils == 1 && !is_name(ch) && !matches!(ch, '{' | ':'))
            .filter(|ch| !ch.is_whitespace())
            .map_or(0, char::len_utf8);
        self.found.push(Token::Variable);
        self.at = self.at.saturating_add(sigils).saturating_add(special);
        self.literal = None;
        self.term = true;
    }

    fn word(&self) -> &'text str {
        let rest = self.rest();
        if !rest.starts_with(is_name) {
            return "";
        }
        let end = rest
            .find(|ch| !is_name(ch) && !matches!(ch, ':' | '.'))
            .unwrap_or(rest.len());
        rest.get(..end).unwrap_or_default()
    }
}

const fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '<' => '>',
        '[' => ']',
        '{' => '}',
        _ => open,
    }
}

fn is_name(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_repetition(name: &str) -> bool {
    name.strip_prefix('x')
        .is_some_and(|count| !count.is_empty() && count.chars().all(|ch| ch.is_ascii_digit()))
}

fn line_end(text: &str) -> usize {
    text.find('\n').unwrap_or(text.len())
}

fn name_length(text: &str) -> usize {
    text.find(|ch| !is_name(ch)).unwrap_or(text.len())
}

fn starts_here_document(rest: &str) -> bool {
    rest.strip_prefix("<<").is_some_and(|tail| {
        tail.strip_prefix('~')
            .unwrap_or(tail)
            .starts_with(|ch: char| matches!(ch, '"' | '\'' | '_') || ch.is_ascii_alphabetic())
    })
}

fn starts_pod(before: &str, rest: &str) -> bool {
    (before.is_empty() || before.ends_with('\n'))
        && rest
            .strip_prefix('=')
            .is_some_and(|name| name.starts_with(|ch: char| ch.is_ascii_alphabetic()))
}
