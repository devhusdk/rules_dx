use crate::layout::Layout;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Language {
    Dart,
    Php,
}

#[derive(Clone, Copy)]
struct Literal<'text> {
    close: &'text str,
    escapes: bool,
    interpolates: bool,
    is_heredoc: bool,
    multiline: bool,
}

enum Frame<'text> {
    Code { braces: usize },
    Literal(Literal<'text>),
    Markup,
}

struct Scanner<'text> {
    at: usize,
    language: Language,
    layout: Layout,
    stack: Vec<Frame<'text>>,
    text: &'text str,
}

pub(crate) fn scan_dart(text: &str) -> Option<Layout> {
    scan(text, Language::Dart, Frame::Code { braces: 0 })
}

pub(crate) fn scan_php(text: &str) -> Option<Layout> {
    if text.to_ascii_lowercase().contains("__halt_compiler") {
        return None;
    }
    scan(text, Language::Php, Frame::Markup)
}

fn scan<'text>(text: &'text str, language: Language, first: Frame<'text>) -> Option<Layout> {
    let mut scanner = Scanner {
        at: 0,
        language,
        layout: Layout {
            line_starts: vec![0],
            ..Layout::default()
        },
        stack: vec![first],
        text,
    };
    while !scanner.rest().is_empty() {
        match *scanner.stack.last()? {
            Frame::Code { braces } => scanner.code(braces)?,
            Frame::Literal(literal) => scanner.literal(literal)?,
            Frame::Markup => scanner.markup(),
        }
    }
    if scanner.stack.len() != 1 {
        return None;
    }
    if matches!(scanner.stack.last(), Some(Frame::Code { .. })) {
        scanner.layout.open_ends.push(text.len()..text.len());
    }
    Some(scanner.layout)
}

const fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || !ch.is_ascii()
}

fn starts_php(rest: &str) -> bool {
    rest.starts_with("<?=")
        || rest
            .get(..5)
            .is_some_and(|tag| tag.eq_ignore_ascii_case("<?php"))
            && !rest.get(5..).unwrap_or_default().starts_with(is_word)
}

impl<'text> Scanner<'text> {
    fn rest(&self) -> &'text str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn skip(&mut self, bytes: usize) -> Option<()> {
        let to = self.at.saturating_add(bytes);
        self.at = self.layout.join(self.text, self.at, to)?;
        Some(())
    }

    fn skip_char(&mut self) -> Option<()> {
        self.skip(self.rest().chars().next()?.len_utf8())
    }

    fn markup(&mut self) {
        let rest = self.rest();
        let mut tags = rest.match_indices("<?").map(|(at, _)| at);
        let start = tags.find(|&at| rest.get(at..).is_some_and(starts_php));
        let _skipped = self.skip(start.map_or(rest.len(), |at| at.saturating_add(3)));
        if start.is_some() {
            self.stack = vec![Frame::Code { braces: 0 }];
        }
    }

    fn code(&mut self, braces: usize) -> Option<()> {
        let rest = self.rest();
        let is_php = self.language == Language::Php;
        let is_base = self.stack.len() == 1;
        let first = rest.chars().next()?;
        if first == '\n' {
            let before = self.text.get(..self.at)?;
            let start = self.at.saturating_sub(usize::from(before.ends_with('\r')));
            self.skip(1)?;
            if is_base {
                self.layout.open_ends.push(start..self.at);
            }
            return Some(());
        }
        if is_php && is_base && rest.starts_with("?>") {
            self.stack = vec![Frame::Markup];
            return self.skip(2);
        }
        if rest.starts_with("//") || (is_php && first == '#' && !rest.starts_with("#[")) {
            let line = rest.lines().next()?;
            let ends = if is_php { line.find("?>") } else { None };
            let length = ends.unwrap_or(line.len());
            if is_base {
                self.layout
                    .comments
                    .push(self.at..self.at.saturating_add(length));
            }
            return self.skip(length);
        }
        if rest.starts_with("/*") {
            return self.block_comment();
        }
        if let Some((open, literal)) = self.opened() {
            self.stack.push(Frame::Literal(literal));
            return self.skip(open);
        }
        match first {
            '{' => self.set_braces(braces.saturating_add(1)),
            '}' if braces == 0 && !is_base => drop(self.stack.pop()),
            '}' => self.set_braces(braces.saturating_sub(1)),
            _ => {}
        }
        self.skip_char()
    }

    fn set_braces(&mut self, braces: usize) {
        if let Some(frame) = self.stack.last_mut() {
            *frame = Frame::Code { braces };
        }
    }

    fn block_comment(&mut self) -> Option<()> {
        let mut depth = 0_usize;
        loop {
            let rest = self.rest();
            if rest.starts_with("/*") && (depth == 0 || self.language == Language::Dart) {
                depth = depth.saturating_add(1);
                self.skip(2)?;
            } else if rest.starts_with("*/") {
                depth = depth.saturating_sub(1);
                self.skip(2)?;
                if depth == 0 {
                    return Some(());
                }
            } else {
                self.skip_char()?;
            }
        }
    }

    fn opened(&self) -> Option<(usize, Literal<'text>)> {
        match self.language {
            Language::Dart => self.opened_dart(),
            Language::Php => self.opened_php(),
        }
    }

    fn opened_dart(&self) -> Option<(usize, Literal<'text>)> {
        let rest = self.rest();
        let close = ["'''", "\"\"\"", "'", "\""]
            .into_iter()
            .find(|quote| rest.starts_with(quote))?;
        let before = self.text.get(..self.at)?;
        let is_raw = before
            .strip_suffix('r')
            .is_some_and(|before| !before.ends_with(|ch| is_word(ch) || ch == '$'));
        let literal = Literal {
            close,
            escapes: !is_raw,
            interpolates: !is_raw,
            is_heredoc: false,
            multiline: close.len() == 3,
        };
        Some((close.len(), literal))
    }

    fn opened_php(&self) -> Option<(usize, Literal<'text>)> {
        let rest = self.rest();
        if let Some(close) = ["'", "\"", "`"]
            .into_iter()
            .find(|quote| rest.starts_with(quote))
        {
            let literal = Literal {
                close,
                escapes: true,
                interpolates: close != "'",
                is_heredoc: false,
                multiline: true,
            };
            return Some((1, literal));
        }
        let line = rest.strip_prefix("<<<")?.lines().next()?;
        let label = line.trim_start_matches([' ', '\t']);
        let quote = label.chars().next().filter(|ch| matches!(ch, '\'' | '"'));
        let label = quote.map_or(Some(label), |quote| {
            label.strip_prefix(quote)?.strip_suffix(quote)
        })?;
        if label.is_empty() || !label.chars().all(is_word) {
            return None;
        }
        let literal = Literal {
            close: label,
            escapes: quote != Some('\''),
            interpolates: quote != Some('\''),
            is_heredoc: true,
            multiline: true,
        };
        Some((line.len().saturating_add(3), literal))
    }

    fn literal(&mut self, literal: Literal<'text>) -> Option<()> {
        let rest = self.rest();
        if let Some(length) = self.closed(literal) {
            self.stack.truncate(self.stack.len().saturating_sub(1));
            return self.skip(length);
        }
        if literal.escapes && rest.starts_with('\\') {
            self.skip(1)?;
            if self.rest().starts_with(['\r', '\n']) {
                return Some(());
            }
            return self.skip_char();
        }
        let opens =
            rest.starts_with("${") || (self.language == Language::Php && rest.starts_with("{$"));
        if literal.interpolates && opens {
            self.stack.push(Frame::Code { braces: 0 });
            return self.skip(if rest.starts_with('$') { 2 } else { 1 });
        }
        if rest.starts_with('\n') && !literal.multiline {
            return None;
        }
        self.skip_char()
    }

    fn closed(&self, literal: Literal<'_>) -> Option<usize> {
        let rest = self.rest();
        if !literal.is_heredoc {
            return rest
                .starts_with(literal.close)
                .then_some(literal.close.len());
        }
        if self.layout.line_starts.last() != Some(&self.at) {
            return None;
        }
        let label = rest.trim_start_matches([' ', '\t']);
        let after = label.strip_prefix(literal.close)?;
        (!after.starts_with(is_word)).then(|| rest.len().saturating_sub(after.len()))
    }
}
