use crate::scan::{Cursor, unescaped};
use crate::{Error, checked};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Term {
    Atom(String),
    List(Vec<Self>),
    Map(Vec<(Self, Self)>),
    Text(String),
    Tuple(Vec<Self>),
}

impl Term {
    #[inline]
    #[must_use]
    pub fn items(&self) -> Option<&[Self]> {
        match *self {
            Self::Tuple(ref items) | Self::List(ref items) => Some(items),
            Self::Text(_) | Self::Atom(_) | Self::Map(_) => None,
        }
    }

    #[inline]
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match *self {
            Self::Text(ref text) | Self::Atom(ref text) => Some(text),
            Self::Tuple(_) | Self::List(_) | Self::Map(_) => None,
        }
    }
}

#[inline]
pub fn elixir(text: &str) -> Result<Term, Error> {
    let mut parser = Parser {
        comment: '#',
        cursor: Cursor::new(checked(text)?),
    };
    let term = parser.term()?;
    parser.space();
    if parser.cursor.peek().is_some() {
        return Err(parser.cursor.error("trailing text"));
    }
    Ok(term)
}

#[inline]
pub fn erlang(text: &str) -> Result<Vec<Term>, Error> {
    let mut parser = Parser {
        comment: '%',
        cursor: Cursor::new(checked(text)?),
    };
    let mut terms = Vec::new();
    loop {
        parser.space();
        if parser.cursor.peek().is_none() {
            return Ok(terms);
        }
        terms.push(parser.term()?);
        if !parser.eat(".") {
            return Err(parser.cursor.error("expected ."));
        }
    }
}

#[inline]
#[must_use]
pub fn option<'term>(options: &'term [Term], key: &str) -> Option<&'term Term> {
    options.iter().find_map(|entry| match entry.items() {
        Some([name, value]) if name.text() == Some(key) => Some(value),
        _ => None,
    })
}

const fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '@' | '-' | '+')
}

struct Parser<'text> {
    comment: char,
    cursor: Cursor<'text>,
}

impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        self.space();
        self.cursor.eat(token)
    }

    fn keyword(&mut self) -> Result<Option<String>, Error> {
        self.space();
        let rest = self.cursor.rest();
        let mut ahead = Cursor::new(rest);
        let name = match ahead.peek() {
            Some('"') => ahead
                .quoted('"')
                .map(unescaped)
                .map_err(|_error| self.cursor.error("unclosed string"))?,
            Some(ch) if is_word(ch) => ahead.until(|next| !is_word(next)).to_owned(),
            _ => return Ok(None),
        };
        if !ahead.eat(":") || ahead.peek().is_some_and(|next| !next.is_ascii_whitespace()) {
            return Ok(None);
        }
        let _keyword = self
            .cursor
            .skip(rest.len().saturating_sub(ahead.rest().len()));
        Ok(Some(name))
    }

    fn map(&mut self) -> Result<Vec<(Term, Term)>, Error> {
        let mut entries = Vec::new();
        while !self.eat("}") {
            let entry = if let Some(key) = self.keyword()? {
                (Term::Atom(key), self.term()?)
            } else {
                let key = self.term()?;
                if !self.eat("=>") {
                    return Err(self.cursor.error("expected =>"));
                }
                (key, self.term()?)
            };
            entries.push(entry);
            if !self.eat(",") {
                if self.eat("}") {
                    break;
                }
                return Err(self.cursor.error("expected , or }"));
            }
        }
        Ok(entries)
    }

    fn sequence(&mut self, close: &str) -> Result<Vec<Term>, Error> {
        let mut items = Vec::new();
        while !self.eat(close) {
            let item = match self.keyword()? {
                Some(key) => Term::Tuple(vec![Term::Atom(key), self.term()?]),
                None => self.term()?,
            };
            items.push(item);
            if !self.eat(",") {
                if self.eat(close) {
                    break;
                }
                return Err(self.cursor.error(&format!("expected , or {close}")));
            }
        }
        Ok(items)
    }

    fn space(&mut self) {
        while let Some(ch) = self.cursor.peek() {
            if ch == self.comment {
                let _comment = self.cursor.rest_of_line();
            } else if ch.is_whitespace() {
                let _space = self.cursor.skip(ch.len_utf8());
            } else {
                break;
            }
        }
    }

    fn term(&mut self) -> Result<Term, Error> {
        self.space();
        let map = if self.comment == '%' { "#{" } else { "%{" };
        if self.cursor.eat(map) {
            return Ok(Term::Map(self.map()?));
        }
        if self.cursor.eat("<<") {
            self.space();
            let text = if self.cursor.peek() == Some('"') {
                self.text()?
            } else {
                String::new()
            };
            if self.cursor.eat("/") {
                let _encoding = self.cursor.until(|ch| !is_word(ch));
            }
            if !self.eat(">>") {
                return Err(self.cursor.error("expected >>"));
            }
            return Ok(Term::Text(text));
        }
        match self.cursor.peek() {
            Some('{') => {
                let _open = self.cursor.skip(1);
                Ok(Term::Tuple(self.sequence("}")?))
            }
            Some('[') => {
                let _open = self.cursor.skip(1);
                Ok(Term::List(self.sequence("]")?))
            }
            Some('"') => Ok(Term::Text(self.text()?)),
            Some('\'') => Ok(Term::Atom(unescaped(self.cursor.quoted('\'')?))),
            Some('$') => {
                let _dollar = self.cursor.skip(1);
                let _escape = self.cursor.eat("\\");
                let width = self.cursor.peek().map_or(0, char::len_utf8);
                Ok(Term::Atom(self.cursor.skip(width).to_owned()))
            }
            Some(':') => {
                let _colon = self.cursor.skip(1);
                Ok(Term::Atom(if self.cursor.peek() == Some('"') {
                    unescaped(self.cursor.quoted('"')?)
                } else {
                    self.word()
                }))
            }
            Some(ch) if is_word(ch) => Ok(Term::Atom(self.word())),
            Some(_) => Err(self.cursor.error("unexpected character")),
            None => Err(self.cursor.error("unexpected end")),
        }
    }

    fn text(&mut self) -> Result<String, Error> {
        let mut text = String::new();
        while self.cursor.peek() == Some('"') {
            text.push_str(&unescaped(self.cursor.quoted('"')?));
            self.space();
        }
        Ok(text)
    }

    fn word(&mut self) -> String {
        let mut word = self.cursor.until(|ch| !is_word(ch)).to_owned();
        let number = word
            .trim_start_matches(['-', '+'])
            .starts_with(|ch: char| ch.is_ascii_digit());
        let mut rest = self.cursor.rest().chars();
        if number
            && matches!(rest.next(), Some('.' | '#'))
            && rest.next().is_some_and(|ch| ch.is_ascii_alphanumeric())
        {
            word.push_str(self.cursor.skip(1));
            word.push_str(self.cursor.until(|ch| !is_word(ch)));
        }
        word
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erlang_terms_are_read_past_comments_and_quotes() {
        let atom = |text: &str| Term::Atom(text.to_owned());
        let word = |text: &str| Term::Text(text.to_owned());
        for (text, key, want) in [
            ("", "deps", None),
            ("{erl_opts, [debug_info]}.", "deps", None),
            ("{deps, []}.", "deps", Some(Term::List(Vec::new()))),
            (
                "{'deps',[{'a-b',\"~> 1 % x ]}\"}]}. %{deps, [z]}.",
                "deps",
                Some(Term::List(vec![Term::Tuple(vec![
                    atom("a-b"),
                    word("~> 1 % x ]}"),
                ])])),
            ),
            (
                "{overrides, [{override, x, [{deps, [z]}]}]}. {deps, [a]}.",
                "deps",
                Some(Term::List(vec![atom("a")])),
            ),
            (
                "{x, #{a => -1.5e-3, <<\"b\"/utf8>> => 16#FF, c => $}, d => \"p\" \"q\"}}. {deps, [a]}.",
                "deps",
                Some(Term::List(vec![atom("a")])),
            ),
        ] {
            let terms = erlang(text).expect(text);
            assert_eq!(option(&terms, key), want.as_ref(), "{text}");
        }
    }

    #[test]
    fn elixir_terms_hold_keywords_maps_and_atoms() {
        let atom = |text: &str| Term::Atom(text.to_owned());
        assert_eq!(
            elixir(
                "# lock\n%{\"a\": {:hex, :\"b c\", \"1\", [x: true, \"y\": false]}, :k => \"v\"}"
            ),
            Ok(Term::Map(vec![
                (
                    atom("a"),
                    Term::Tuple(vec![
                        atom("hex"),
                        atom("b c"),
                        Term::Text("1".to_owned()),
                        Term::List(vec![
                            Term::Tuple(vec![atom("x"), atom("true")]),
                            Term::Tuple(vec![atom("y"), atom("false")]),
                        ]),
                    ]),
                ),
                (atom("k"), Term::Text("v".to_owned())),
            ]))
        );
    }

    #[test]
    fn broken_terms_are_errors_with_their_line() {
        for (text, line) in [
            ("{deps, [\n a", 2),
            ("{deps, []}\n{x, y}.", 2),
            ("{deps, [\n \"a]}.", 2),
            ("{deps, [a b]}.", 1),
            ("#{a, b}.", 1),
            ("\n{deps, ?X}.", 2),
        ] {
            assert_eq!(erlang(text).expect_err(text).line(), Some(line), "{text}");
        }
        for text in ["%{} x", "%{a: 1", "%{a: \"b}"] {
            assert_eq!(elixir(text).expect_err(text).line(), Some(1), "{text}");
        }
    }
}
