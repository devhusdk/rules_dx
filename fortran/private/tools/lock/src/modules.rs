use alloc::collections::BTreeSet;
use core::mem::take;

const FIXED_FORM_TEXT_START: usize = 6;
const FIXED_FORM_TEXT_LENGTH: usize = 66;

#[derive(Default)]
struct Scanner {
    continued: bool,
    modules: BTreeSet<String>,
    quote: Option<char>,
    statement: String,
}

impl Scanner {
    fn add(&mut self, text: &str, free: bool) {
        for (index, ch) in text.char_indices() {
            if free && ch == '&' {
                let after = text.get(index + 1..).unwrap_or_default().trim_start();
                if after.is_empty() || (self.quote.is_none() && after.starts_with('!')) {
                    self.continued = true;
                    return;
                }
            }
            match (self.quote, ch) {
                (Some(open), close) => {
                    if open == close {
                        self.quote = None;
                    }
                }
                (None, '!') => return,
                (None, ';') => {
                    self.end();
                    continue;
                }
                (None, '\'' | '"') => self.quote = Some(ch),
                (None, _) => {}
            }
            self.statement.push(ch);
        }
    }

    fn end(&mut self) {
        let statement = take(&mut self.statement);
        self.quote = None;
        let mut words = statement.split_whitespace();
        if let (Some(keyword), Some(name), None) = (words.next(), words.next(), words.next())
            && keyword.eq_ignore_ascii_case("module")
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            let _new: bool = self.modules.insert(name.to_ascii_lowercase());
        }
    }

    fn fixed_line(&mut self, line: &str) {
        if line.starts_with(['c', 'C', 'd', 'D', '*', '!']) {
            return;
        }
        let (continues, text) = match line.split_once('\t') {
            Some((label, rest)) if label.len() < FIXED_FORM_TEXT_START => {
                match rest.strip_prefix(|ch: char| matches!(ch, '1'..='9')) {
                    Some(tail) => (true, tail.to_owned()),
                    None => (false, rest.to_owned()),
                }
            }
            _ => {
                let mut columns = line.chars().skip(FIXED_FORM_TEXT_START - 1);
                let Some(mark) = columns.next() else {
                    return;
                };
                (
                    !matches!(mark, ' ' | '0'),
                    columns.take(FIXED_FORM_TEXT_LENGTH).collect(),
                )
            }
        };
        if !continues {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.starts_with('!') {
                return;
            }
            self.end();
        }
        self.add(&text, false);
    }

    fn free_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('!') {
            return;
        }
        let mut text = trimmed;
        if !self.continued {
            self.end();
        } else if let Some(rest) = trimmed.strip_prefix('&') {
            text = rest;
        } else {
            self.statement.push(' ');
        }
        self.continued = false;
        self.add(text, true);
    }
}

pub(crate) fn declared(source: &str, fixed: bool) -> BTreeSet<String> {
    let mut scanner = Scanner::default();
    let mut directive = false;
    for line in source.trim_start_matches('\u{feff}').lines() {
        if directive || line.starts_with('#') {
            directive = line.ends_with('\\');
        } else if fixed {
            scanner.fixed_line(line);
        } else {
            scanner.free_line(line);
        }
    }
    scanner.end();
    scanner.modules
}
