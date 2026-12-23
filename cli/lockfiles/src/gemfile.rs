use core::ops::Range;

use dx_error::line_at;

use crate::scan::string_end;
use crate::{Error, checked};

const BLOCKS: [&str; 9] = [
    "begin", "case", "class", "def", "if", "module", "unless", "until", "while",
];
const MODIFIERS: [&str; 2] = ["if", "unless"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument<'text> {
    pub key: &'text str,
    pub literals: Vec<Literal>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gem {
    pub dev: bool,
    pub name: String,
    pub requirements: Vec<Literal>,
    pub statement: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Literal {
    pub span: Range<usize>,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Statement<'text> {
    pub args: Vec<Argument<'text>>,
    pub block: bool,
    pub groups: Vec<&'text str>,
    pub line: usize,
    pub text: &'text str,
    pub word: &'text str,
}

impl Statement<'_> {
    #[inline]
    #[must_use]
    pub fn gem(&self) -> Option<Gem> {
        let (first, rest) = self.args.split_first()?;
        let [ref name] = *first.literals.as_slice() else {
            return None;
        };
        first.key.is_empty().then(|| Gem {
            dev: !self.groups.is_empty()
                && self
                    .groups
                    .iter()
                    .all(|group| matches!(*group, "development" | "test")),
            name: name.text.clone(),
            requirements: rest
                .iter()
                .filter(|arg| arg.key.is_empty())
                .flat_map(|arg| arg.literals.clone())
                .collect(),
            statement: self.text.to_owned(),
        })
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Literal,
    Newline,
    Punct(char),
    Word,
}

struct Token<'text> {
    kind: Kind,
    start: usize,
    text: &'text str,
}

impl Token<'_> {
    const fn end(&self) -> usize {
        self.start.saturating_add(self.text.len())
    }

    fn literal(&self) -> Literal {
        let span = self.start.saturating_add(1)..self.end().saturating_sub(1);
        let inner = self.text.get(1..self.text.len().saturating_sub(1));
        Literal {
            span,
            text: inner.unwrap_or_default().to_owned(),
        }
    }
}

#[inline]
pub fn gems(text: &str) -> Result<Vec<Gem>, Error> {
    statements(text)?
        .iter()
        .filter(|statement| statement.word == "gem")
        .map(|statement| {
            statement
                .gem()
                .ok_or_else(|| Error::at(statement.line, "a gem without a quoted name"))
        })
        .collect()
}

#[inline]
pub fn statements(text: &str) -> Result<Vec<Statement<'_>>, Error> {
    let _text = checked(text)?;
    let all = tokens(text);
    let mut rest = all.as_slice();
    let mut found = Vec::new();
    let mut open: Vec<Vec<&str>> = Vec::new();
    while let Some(first) = rest.first() {
        let line = line_at(text, first.start);
        let size = statement_size(rest)
            .ok_or_else(|| Error::at(line, "a bracket is not closed in the statement"))?;
        let (own, after) = rest.split_at(size);
        rest = after;
        let word = match first.kind {
            Kind::Punct('}') => "end",
            Kind::Newline | Kind::Punct(';') => continue,
            Kind::Literal | Kind::Punct(_) | Kind::Word => first.text,
        };
        let opens = own
            .last()
            .is_some_and(|last| last.kind == Kind::Punct('{') || is_word(last, &["do"]));
        let block = opens || BLOCKS.contains(&word);
        let body = own.get(1..size.saturating_sub(usize::from(opens)));
        let mut args = Vec::new();
        let mut groups: Vec<&str> = open.iter().flatten().copied().collect();
        let mut names = Vec::new();
        for tokens in arguments(body.unwrap_or_default()) {
            let (key, value) = keyed(tokens);
            match key {
                "" => names.extend(symbols(value)),
                "group" | "groups" => groups.extend(symbols(value)),
                _ => {}
            }
            args.push(Argument {
                key,
                literals: literals(value),
            });
        }
        if word == "end" {
            let _closed = open.pop();
        } else if block {
            open.push(if word == "group" { names } else { Vec::new() });
        }
        let end = rest.first().map_or(text.len(), |token| token.start);
        found.push(Statement {
            args,
            block,
            groups,
            line,
            text: text.get(first.start..end).unwrap_or_default(),
            word,
        });
    }
    Ok(found)
}

fn arguments<'all, 'text>(tokens: &'all [Token<'text>]) -> Vec<&'all [Token<'text>]> {
    let own = match *tokens {
        [ref open, ref inner @ ..] if open.kind == Kind::Punct('(') => inner,
        _ => tokens,
    };
    let mut depth = 0_usize;
    let mut found = Vec::new();
    let mut from = 0_usize;
    for (at, token) in own.iter().enumerate() {
        match token.kind {
            Kind::Punct('(' | '[' | '{') => depth = depth.saturating_add(1),
            Kind::Punct(')' | ']' | '}') if depth > 0 => depth = depth.saturating_sub(1),
            Kind::Punct(',' | ')') if depth == 0 => {
                found.extend(own.get(from..at));
                from = at.saturating_add(1);
            }
            Kind::Word if depth == 0 && is_word(token, &MODIFIERS) => {
                found.extend(own.get(from..at));
                from = at;
            }
            Kind::Literal | Kind::Newline | Kind::Punct(_) | Kind::Word => {}
        }
    }
    found.extend(own.get(from..));
    found
        .into_iter()
        .map(|arg| {
            let lead = arg.iter().take_while(|token| token.kind == Kind::Newline);
            arg.get(lead.count()..).unwrap_or_default()
        })
        .filter(|arg| !arg.is_empty())
        .collect()
}

fn is_name(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_word(token: &Token<'_>, words: &[&str]) -> bool {
    token.kind == Kind::Word && words.contains(&token.text)
}

fn keyed<'all, 'text>(tokens: &'all [Token<'text>]) -> (&'text str, &'all [Token<'text>]) {
    if let [ref first, ref condition @ ..] = *tokens
        && is_word(first, &MODIFIERS)
    {
        return (first.text, condition);
    }
    let named = match *tokens {
        [ref colon, ref rest @ ..] if colon.kind == Kind::Punct(':') => rest,
        _ => tokens,
    };
    let (key, value) = match *named {
        [ref key, ref colon, ref value @ ..] if colon.kind == Kind::Punct(':') => (key, value),
        [ref key, ref equals, ref arrow, ref value @ ..]
            if equals.kind == Kind::Punct('=') && arrow.kind == Kind::Punct('>') =>
        {
            (key, value)
        }
        _ => return ("", tokens),
    };
    (key.text.trim_matches(['"', '\'']), value)
}

fn literals(tokens: &[Token<'_>]) -> Vec<Literal> {
    let list = tokens.iter().all(|token| {
        matches!(
            token.kind,
            Kind::Literal | Kind::Newline | Kind::Punct('[' | ']' | ',')
        )
    });
    tokens
        .iter()
        .filter(|token| list && token.kind == Kind::Literal)
        .map(Token::literal)
        .collect()
}

fn statement_size(tokens: &[Token<'_>]) -> Option<usize> {
    let mut last = tokens.first()?;
    let mut depth = match last.kind {
        Kind::Newline | Kind::Punct(';' | '}') => return Some(1),
        Kind::Punct('(' | '[') => 1_usize,
        Kind::Literal | Kind::Punct(_) | Kind::Word => 0,
    };
    for (next, token) in tokens.iter().enumerate().skip(1) {
        match token.kind {
            Kind::Punct('(' | '[') => depth = depth.saturating_add(1),
            Kind::Punct('{')
                if depth > 0 || matches!(last.kind, Kind::Punct(',' | '=' | '>' | ':')) =>
            {
                depth = depth.saturating_add(1);
            }
            Kind::Punct(')' | ']' | '}') if depth > 0 => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            // Blank and comment lines after a comma do not end the statement, so `last` stays.
            Kind::Newline if last.kind == Kind::Punct(',') => continue,
            Kind::Newline if last.kind == Kind::Punct('\\') => {}
            Kind::Newline | Kind::Punct(';' | '}') => return Some(next),
            Kind::Punct('{') => return Some(next.saturating_add(1)),
            Kind::Word if is_word(token, &["do"]) => return Some(next.saturating_add(1)),
            Kind::Word if is_word(token, &["end", "gem"]) => {
                let names_a_value = matches!(last.kind, Kind::Punct('.' | ':' | '@' | '$'))
                    || tokens.get(next.saturating_add(1)).is_some_and(|after| {
                        after.kind == Kind::Punct(':') && after.start == token.end()
                    });
                if !names_a_value {
                    return Some(next);
                }
            }
            Kind::Literal | Kind::Punct(_) | Kind::Word => {}
        }
        last = token;
    }
    (depth == 0).then_some(tokens.len())
}

fn symbols<'text>(tokens: &[Token<'text>]) -> Vec<&'text str> {
    let mut last = None;
    let mut found = Vec::new();
    for token in tokens {
        if matches!(token.kind, Kind::Literal | Kind::Word) && last != Some(Kind::Punct('%')) {
            found.push(token.text.trim_matches(['"', '\'']));
        }
        last = Some(token.kind);
    }
    found
}

fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let string = matches!(first, '"' | '\'')
            .then(|| string_end(rest.get(1..)?, first)?.checked_add(2))
            .flatten()
            .and_then(|size| rest.get(..size))
            .filter(|string| !string.contains('\n'));
        let size = match (first, string) {
            ('#', _) => rest.find('\n').unwrap_or(rest.len()),
            (_, Some(string)) => string.len(),
            _ if is_name(first) => rest.find(|ch| !is_name(ch)).unwrap_or(rest.len()),
            _ => first.len_utf8(),
        };
        let (own, after) = rest.split_at(size);
        let kind = match first {
            '\n' => Some(Kind::Newline),
            '#' | '\u{feff}' => None,
            _ if first.is_whitespace() => None,
            _ if is_name(first) => Some(Kind::Word),
            '"' if own.contains("#{") => Some(Kind::Punct(first)),
            _ if string.is_some() => Some(Kind::Literal),
            _ => Some(Kind::Punct(first)),
        };
        if let Some(kind) = kind {
            found.push(Token {
                kind,
                start: text.len().saturating_sub(rest.len()),
                text: own,
            });
        }
        rest = after;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gem_is_read_with_its_requirements_and_groups() {
        for (text, want) in [
            ("gem 'a'\n", vec![("a", "", false)]),
            ("gem(\"a\", \"~> 1\")\n", vec![("a", "~> 1", false)]),
            (
                "gem \"a\",\n  \">= 1\", # low\n  \"< 2\"\n",
                vec![("a", ">= 1|< 2", false)],
            ),
            (
                "gem \"a\",\n  # why\n\n  \"~> 7.0\",\n  # when\n  group: :test\ngem \"b\"\n",
                vec![("a", "~> 7.0", true), ("b", "", false)],
            ),
            (
                "gem \"a\",\n\n  { git: \"d\" }\ngem \"b\",\n\ngem \"c\"\n",
                vec![("a", "", false), ("b", "", false), ("c", "", false)],
            ),
            (
                "gem \"a\", [\">= 1\", \"< 2\"], require: \"b\"\n",
                vec![("a", ">= 1|< 2", false)],
            ),
            ("gem \"a\", A_VERSION\n", vec![("a", "", false)]),
            ("gem \"a\", \"~> #{v}\"\n", vec![("a", "", false)]),
            (
                "gem \"a#b\", \"1\" # gem \"c\"\n# gem \"d\"\n",
                vec![("a#b", "1", false)],
            ),
            (
                "gem \"a\", \"1\" if ENV[\"X\"] == \"2\"\n",
                vec![("a", "1", false)],
            ),
            ("gem \"a\", { git: \"b\" }\n", vec![("a", "", false)]),
            (
                "gem \"a\", :group => :test, \"require\" => false\n",
                vec![("a", "", true)],
            ),
            (
                "gem \"a\", groups: %i[development test]\n",
                vec![("a", "", true)],
            ),
            (
                "gem \"a\", groups: [:test, :production]\n",
                vec![("a", "", false)],
            ),
            (
                "group :test, optional: true do\n  gem \"a\"\nend\ngem \"b\"\n",
                vec![("a", "", true), ("b", "", false)],
            ),
            (
                "group(:test) { gem \"a\"; gem \"b\" }; gem \"c\"\n",
                vec![("a", "", true), ("b", "", true), ("c", "", false)],
            ),
            (
                "group :test do\n  if ENV[\"X\"] then gem \"a\" end\n  platforms :ruby do\n    gem \"b\"\n  end\n  gem \"c\"\nend\n",
                vec![("a", "", true), ("b", "", true), ("c", "", true)],
            ),
            (
                "group :test do\n  install_if -> { true } do\n    gem \"a\"\n  end\n  gem \"b\", group: :production\nend\n",
                vec![("a", "", true), ("b", "", false)],
            ),
            (
                "[\n  \"x\",\n].each do |name|\n  puts name\nend\ngem(\"a\", \"1\") unless x\n",
                vec![("a", "1", false)],
            ),
            (
                "spec.gem\nx = { gem: 1 }\ngem \"a\"\n",
                vec![("a", "", false)],
            ),
        ] {
            for source in [
                text.to_owned(),
                text.replace('\n', "\r\n"),
                format!("\u{feff}{text}"),
            ] {
                let found = gems(&source).expect(text);
                let read: Vec<(&str, String, bool)> = found
                    .iter()
                    .map(|gem| {
                        for part in &gem.requirements {
                            assert_eq!(source.get(part.span.clone()), Some(part.text.as_str()));
                        }
                        let parts: Vec<&str> = gem
                            .requirements
                            .iter()
                            .map(|part| part.text.as_str())
                            .collect();
                        (gem.name.as_str(), parts.join("|"), gem.dev)
                    })
                    .collect();
                let expected: Vec<(&str, String, bool)> = want
                    .iter()
                    .map(|&(name, parts, dev)| (name, parts.to_owned(), dev))
                    .collect();
                assert_eq!(read, expected, "{source}");
            }
        }
    }

    #[test]
    fn a_gem_that_cannot_be_read_is_refused_with_its_line() {
        for (text, message, line) in [
            ("\ngem name\n", "a gem without a quoted name", 2),
            (
                "%w[a b].each { |name| gem name }\n",
                "a gem without a quoted name",
                1,
            ),
            ("gem \"a-#{b}\"\n", "a gem without a quoted name", 1),
            ("gem \"a\n", "a gem without a quoted name", 1),
            (
                "gem \"a\"\ngem \"b\", [\ngem \"c\"\n",
                "a bracket is not closed in the statement",
                2,
            ),
            ("gem \"a\"\n<<<<<<< HEAD\n", "merge conflict marker", 2),
        ] {
            let error = gems(text).expect_err(text).to_string();
            assert!(error.starts_with(message), "{text}{error}");
            assert!(error.contains(&format!("on line {line}")), "{text}{error}");
        }
    }
}
