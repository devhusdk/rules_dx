use core::mem::take;
use core::ops::Range;

use crate::scan::string_end;
use crate::{Error, checked};

const KEYWORDS: [&str; 6] = [
    "build_requires",
    "configure_requires",
    "recommends",
    "requires",
    "suggests",
    "test_requires",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Requirement {
    pub keyword: String,
    pub module: String,
    pub phase: String,
    pub version: Option<Version>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub span: Range<usize>,
    pub text: String,
}

enum Token<'text> {
    Punct(char),
    Text(usize, &'text str),
    Word(usize, &'text str),
}

#[inline]
pub fn requirements(text: &str) -> Result<Vec<Requirement>, Error> {
    let tokens = tokens(text)?;
    let mut rest = tokens.as_slice();
    let mut found = Vec::new();
    let mut outer = Vec::new();
    let mut phase = String::new();
    let mut next_phase = None;
    let mut starts = true;
    while let [ref first, ref tail @ ..] = *rest {
        rest = tail;
        match *first {
            Token::Punct('{') => {
                let inner = next_phase.take().unwrap_or_else(|| phase.clone());
                outer.push(take(&mut phase));
                phase = inner;
            }
            Token::Punct('}') => phase = outer.pop().unwrap_or_default(),
            Token::Punct(';') => next_phase = None,
            Token::Word(_, "on") if starts => {
                next_phase = phase_name(tail);
            }
            Token::Word(_, keyword) if starts && KEYWORDS.contains(&keyword) => {
                if let [Token::Text(_, module), ref after @ ..] = *skip(tail, &['(']) {
                    found.push(Requirement {
                        keyword: keyword.to_owned(),
                        module: module.to_owned(),
                        phase: phase.clone(),
                        version: version(after),
                    });
                }
            }
            Token::Punct(_) | Token::Text(..) | Token::Word(..) => {}
        }
        starts = matches!(*first, Token::Punct(';' | '{' | '}'));
    }
    Ok(found)
}

fn skip<'tokens, 'text>(
    tokens: &'tokens [Token<'text>],
    puncts: &[char],
) -> &'tokens [Token<'text>] {
    let count = tokens
        .iter()
        .take_while(|token| matches!(**token, Token::Punct(ref ch) if puncts.contains(ch)))
        .count();
    tokens.get(count..).unwrap_or_default()
}

fn phase_name(tokens: &[Token<'_>]) -> Option<String> {
    match *skip(tokens, &['(']) {
        [Token::Text(_, name) | Token::Word(_, name), ..] => Some(name.to_owned()),
        _ => None,
    }
}

fn version(tokens: &[Token<'_>]) -> Option<Version> {
    let argument = skip(tokens, &[',', '=', '>']);
    if argument.len() == tokens.len() {
        return None;
    }
    let (at, text) = match *argument {
        [Token::Text(at, text), ..] => (at, text),
        [Token::Word(at, word), ..]
            if word
                .trim_start_matches('v')
                .starts_with(|ch: char| ch.is_ascii_digit()) =>
        {
            (at, word)
        }
        _ => return None,
    };
    Some(Version {
        span: at..at.saturating_add(text.len()),
        text: text.to_owned(),
    })
}

fn tokens(source: &str) -> Result<Vec<Token<'_>>, Error> {
    let text = checked(source)?;
    let bom = source.len().saturating_sub(text.len());
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let at = text.len().saturating_sub(rest.len());
        let inner = rest.get(first.len_utf8()..).unwrap_or_default();
        let taken = match first {
            '#' => rest.find('\n').unwrap_or(rest.len()),
            '"' | '\'' => {
                let end = string_end(inner, first).ok_or_else(|| unclosed(text, at))?;
                found.push(Token::Text(
                    bom.saturating_add(at).saturating_add(1),
                    inner.get(..end).unwrap_or_default(),
                ));
                end.saturating_add(2)
            }
            '=' if starts_pod(text, at) => rest
                .find("\n=cut")
                .map_or(rest.len(), |end| end.saturating_add("\n=cut".len())),
            _ if is_word(first) => {
                let end = rest.find(|ch| !is_word(ch)).unwrap_or(rest.len());
                if matches!(rest.get(..end), Some("__END__" | "__DATA__")) {
                    break;
                }
                found.push(Token::Word(
                    bom.saturating_add(at),
                    rest.get(..end).unwrap_or_default(),
                ));
                end
            }
            _ => {
                if !first.is_whitespace() {
                    found.push(Token::Punct(first));
                }
                first.len_utf8()
            }
        };
        rest = rest.get(taken..).unwrap_or_default();
    }
    Ok(found)
}

fn starts_pod(text: &str, at: usize) -> bool {
    let (before, line) = text.split_at_checked(at).unwrap_or_default();
    (before.is_empty() || before.ends_with('\n'))
        && line
            .strip_prefix('=')
            .is_some_and(|name| name.starts_with(|ch: char| ch.is_ascii_alphabetic()))
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | ':' | '.')
}

fn unclosed(text: &str, at: usize) -> Error {
    let before = text.get(..at).unwrap_or(text);
    let line = before.matches('\n').count().saturating_add(1);
    Error {
        line: Some(line),
        message: format!("unclosed string on line {line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_statement_is_read_with_its_phase_and_version() {
        for (text, expected) in [
            (
                "requires 'A::B', '== 1';\n",
                vec![("requires", "A::B", "", Some("== 1"))],
            ),
            (
                "requires(\"A\" => 1.5);",
                vec![("requires", "A", "", Some("1.5"))],
            ),
            (
                "requires 'A',\n  v1.2.3;",
                vec![("requires", "A", "", Some("v1.2.3"))],
            ),
            (
                "requires 'A'; recommends 'B';",
                vec![("requires", "A", "", None), ("recommends", "B", "", None)],
            ),
            (
                "on test => sub { requires 'A'; }; requires 'B';",
                vec![("requires", "A", "test", None), ("requires", "B", "", None)],
            ),
            (
                "on('develop', sub {\n  if ($x) { requires 'A'; }\n  suggests 'B';\n});\ntest_requires 'C';",
                vec![
                    ("requires", "A", "develop", None),
                    ("suggests", "B", "develop", None),
                    ("test_requires", "C", "", None),
                ],
            ),
            (
                "requires 'A', dist => 'X/A-1.tar.gz';",
                vec![("requires", "A", "", None)],
            ),
            (
                "requires 'A' if $] < 5.010;",
                vec![("requires", "A", "", None)],
            ),
            (
                "=head1 It's\n\nrequires 'A';\n\n=cut\n\nrequires 'B';\n__END__\nit's\n",
                vec![("requires", "B", "", None)],
            ),
            (
                "# requires 'A', it's\nrequires $module;\nmy %h = (requires => 'B');\n",
                Vec::new(),
            ),
        ] {
            let found = requirements(text).expect(text);
            let read: Vec<_> = found
                .iter()
                .map(|item| {
                    (
                        item.keyword.as_str(),
                        item.module.as_str(),
                        item.phase.as_str(),
                        item.version.as_ref().map(|version| version.text.as_str()),
                    )
                })
                .collect();
            assert_eq!(read, expected, "{text}");
        }
    }

    #[test]
    fn a_version_span_points_into_the_source() {
        for text in [
            "requires 'A', '>= 1.5';",
            "\u{feff}# für\nrequires 'A', 1.5;",
        ] {
            let found = requirements(text).expect(text);
            let version = found[0].version.as_ref().expect(text);
            assert_eq!(text[version.span.clone()], version.text, "{text}");
        }
    }

    #[test]
    fn a_broken_file_is_an_error() {
        for (text, message, line) in [
            (
                "requires 'A';\nrequires 'B;\n",
                "unclosed string on line 2",
                Some(2),
            ),
            (
                "requires 'A';\n<<<<<<< HEAD\n",
                "merge conflict marker on line 2",
                None,
            ),
        ] {
            let error = requirements(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
