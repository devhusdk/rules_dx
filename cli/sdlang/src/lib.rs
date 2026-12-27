extern crate alloc;

use alloc::collections::BTreeMap;
use core::error;
use core::fmt;
use core::iter::Peekable;
use core::str::Chars;

const DEPTH: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    line: u32,
    what: String,
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.what)
    }
}

impl error::Error for Error {}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Tag {
    pub attributes: BTreeMap<String, String>,
    pub children: Vec<Self>,
    pub line: u32,
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Close,
    End,
    Equals,
    Open,
    Text(String),
    Word(String),
}

struct Lexer<'text> {
    chars: Peekable<Chars<'text>>,
    line: u32,
}

impl Lexer<'_> {
    fn fail<T>(&self, what: &str) -> Result<T, Error> {
        Err(Error {
            line: self.line,
            what: what.to_owned(),
        })
    }

    fn blanks(&mut self) {
        while self
            .chars
            .next_if(|ch| ch.is_whitespace() && *ch != '\n')
            .is_some()
        {}
    }

    fn comment(&mut self) {
        while self.chars.next_if(|&ch| ch != '\n').is_some() {}
    }

    fn block_comment(&mut self) -> Result<(), Error> {
        while let Some(ch) = self.chars.next() {
            match ch {
                '*' if self.chars.next_if_eq(&'/').is_some() => return Ok(()),
                '\n' => self.line = self.line.saturating_add(1),
                _ => {}
            }
        }
        self.fail("a comment has no end")
    }

    fn text(&mut self, quote: char) -> Result<Token, Error> {
        let mut text = String::new();
        while let Some(ch) = self.chars.next() {
            match ch {
                _ if ch == quote => return Ok(Token::Text(text)),
                '\\' if quote == '"' => match self.chars.next() {
                    Some('n') => text.push('\n'),
                    Some('r') => text.push('\r'),
                    Some('t') => text.push('\t'),
                    Some('\n') => {
                        self.line = self.line.saturating_add(1);
                        self.blanks();
                    }
                    Some(other) => text.push(other),
                    None => break,
                },
                '\n' if quote == '"' => return self.fail("a string has no end"),
                '\n' => {
                    self.line = self.line.saturating_add(1);
                    text.push(ch);
                }
                _ => text.push(ch),
            }
        }
        self.fail("a string has no end")
    }

    fn next(&mut self) -> Result<Option<Token>, Error> {
        while let Some(ch) = self.chars.next() {
            return Ok(Some(match ch {
                '\n' => {
                    self.line = self.line.saturating_add(1);
                    Token::End
                }
                ';' => Token::End,
                '{' => Token::Open,
                '}' => Token::Close,
                '=' => Token::Equals,
                '"' | '`' => self.text(ch)?,
                '\\' => {
                    self.blanks();
                    if self.chars.next_if_eq(&'\n').is_none() {
                        return self.fail("a \\ is not at the end of the line");
                    }
                    self.line = self.line.saturating_add(1);
                    continue;
                }
                '#' => {
                    self.comment();
                    continue;
                }
                '/' | '-' if self.chars.next_if_eq(&ch).is_some() => {
                    self.comment();
                    continue;
                }
                '/' if self.chars.next_if_eq(&'*').is_some() => {
                    self.block_comment()?;
                    continue;
                }
                _ if ch.is_whitespace() || ch == '\u{feff}' => continue,
                _ => {
                    let mut word = String::from(ch);
                    while let Some(more) = self.chars.next_if(|next| {
                        !next.is_whitespace() && !matches!(next, '=' | '{' | '}' | ';' | '"' | '`')
                    }) {
                        word.push(more);
                    }
                    Token::Word(word)
                }
            }));
        }
        Ok(None)
    }

    fn tags(&mut self, depth: usize) -> Result<Vec<Tag>, Error> {
        if depth > DEPTH {
            return self.fail("blocks are nested too deeply");
        }
        let mut tags = Vec::new();
        let mut current: Option<Tag> = None;
        loop {
            let token = self.next()?;
            let line = self.line;
            match token {
                None | Some(Token::Close) => {
                    if token.is_none() != (depth == 0) {
                        return self.fail(if token.is_none() {
                            "a block has no end"
                        } else {
                            "a } closes no block"
                        });
                    }
                    tags.extend(current);
                    return Ok(tags);
                }
                Some(Token::End) => tags.extend(current.take()),
                Some(Token::Open) => {
                    let Some(mut tag) = current.take() else {
                        return self.fail("a block has no name");
                    };
                    tag.children = self.tags(depth.saturating_add(1))?;
                    tags.push(tag);
                }
                Some(Token::Equals) => {
                    let name = current.as_mut().and_then(|tag| tag.values.pop());
                    let (Some(name), Some(Token::Text(value) | Token::Word(value))) =
                        (name, self.next()?)
                    else {
                        return self.fail("a = needs a name before it and a value after it");
                    };
                    if let Some(tag) = &mut current {
                        let _replaced = tag.attributes.insert(name, value);
                    }
                }
                Some(Token::Word(word)) => match &mut current {
                    Some(tag) => tag.values.push(word),
                    None => {
                        current = Some(Tag {
                            line,
                            name: word,
                            ..Tag::default()
                        });
                    }
                },
                Some(Token::Text(text)) => {
                    current
                        .get_or_insert_with(|| Tag {
                            line,
                            ..Tag::default()
                        })
                        .values
                        .push(text);
                }
            }
        }
    }
}

#[inline]
pub fn parse(text: &str) -> Result<Vec<Tag>, Error> {
    Lexer {
        chars: text.chars().peekable(),
        line: 1,
    }
    .tags(0)
}

#[cfg(test)]
mod tests;
