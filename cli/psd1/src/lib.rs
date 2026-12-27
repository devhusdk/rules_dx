use core::error;
use core::fmt;
use core::iter::Peekable;
use core::str::Chars;

const DEPENDENCY_LISTS: &[&str] = &["requirements.psd1", "requiredmodules.psd1"];
const DEPENDENCY_SUFFIX: &str = ".depend.psd1";
const DEPTH: usize = 64;
pub const REQUIRED_MODULES: &str = "RequiredModules";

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
pub struct Table(pub Vec<Entry>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub line: u32,
    pub name: String,
    pub value: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub line: u32,
    pub value: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    List(Vec<Item>),
    Null,
    Table(Table),
    Text(String),
    Word(String),
}

impl Table {
    #[inline]
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Entry> {
        self.0
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    #[inline]
    #[must_use]
    pub fn text(&self, name: &str) -> Option<&str> {
        let entry = self.get(name)?;
        entry.value.text()
    }
}

impl Entry {
    #[inline]
    #[must_use]
    pub fn items(&self) -> Vec<(u32, &Value)> {
        match &self.value {
            Value::List(items) => items.iter().map(|item| (item.line, &item.value)).collect(),
            Value::Null => Vec::new(),
            Value::Table(_) | Value::Text(_) | Value::Word(_) => vec![(self.line, &self.value)],
        }
    }
}

impl Value {
    #[inline]
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::Word(text) => Some(text),
            Self::List(_) | Self::Null | Self::Table(_) => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Close,
    Comma,
    End,
    Eof,
    Equals,
    ListOpen,
    Shut,
    TableOpen,
    Text(String),
    Word(String),
}

struct Parser<'text> {
    chars: Peekable<Chars<'text>>,
    line: u32,
    peeked: Option<Token>,
    start: u32,
}

impl Parser<'_> {
    fn fail<T>(&self, what: &str) -> Result<T, Error> {
        Err(Error {
            line: self.start,
            what: what.to_owned(),
        })
    }

    fn step(&mut self) -> Option<char> {
        let ch = self.chars.next()?;
        if ch == '\n' {
            self.line = self.line.saturating_add(1);
        }
        Some(ch)
    }

    fn block_comment(&mut self) -> Result<(), Error> {
        while let Some(ch) = self.step() {
            if ch == '#' && self.chars.next_if_eq(&'>').is_some() {
                return Ok(());
            }
        }
        self.fail("a comment has no end")
    }

    fn quoted(&mut self, quote: char) -> Result<Token, Error> {
        let mut text = String::new();
        while let Some(ch) = self.step() {
            match ch {
                _ if ch == quote => {
                    if self.chars.next_if_eq(&quote).is_none() {
                        return Ok(Token::Text(text));
                    }
                    text.push(quote);
                }
                '`' if quote == '"' => match self.step() {
                    Some('n') => text.push('\n'),
                    Some('r') => text.push('\r'),
                    Some('t') => text.push('\t'),
                    Some(other) => text.push(other),
                    None => break,
                },
                _ => text.push(ch),
            }
        }
        self.fail("a string has no end")
    }

    fn here_string(&mut self, quote: char) -> Result<Token, Error> {
        let mut text = String::new();
        while self.step().is_some_and(|ch| ch != '\n') {}
        while self.chars.peek().is_some() {
            if self.chars.next_if_eq(&quote).is_some() {
                if self.chars.next_if_eq(&'@').is_some() {
                    let _last = text.pop();
                    return Ok(Token::Text(text));
                }
                text.push(quote);
            }
            while let Some(ch) = self.step() {
                text.push(ch);
                if ch == '\n' {
                    break;
                }
            }
        }
        self.fail("a string has no end")
    }

    fn lexed(&mut self) -> Result<Token, Error> {
        loop {
            self.start = self.line;
            let Some(ch) = self.step() else {
                return Ok(Token::Eof);
            };
            return Ok(match ch {
                '\n' | ';' => Token::End,
                ',' => Token::Comma,
                '=' => Token::Equals,
                '(' => Token::ListOpen,
                ')' => Token::Shut,
                '}' => Token::Close,
                '\'' | '"' => self.quoted(ch)?,
                '@' => match self.step() {
                    Some('{') => Token::TableOpen,
                    Some('(') => Token::ListOpen,
                    Some(quote @ ('\'' | '"')) => self.here_string(quote)?,
                    _ => return self.fail("a @ starts no table, list or string"),
                },
                '<' if self.chars.next_if_eq(&'#').is_some() => {
                    self.block_comment()?;
                    continue;
                }
                '#' => {
                    while self.chars.next_if(|&next| next != '\n').is_some() {}
                    continue;
                }
                '`' => {
                    let _carriage = self.chars.next_if_eq(&'\r');
                    if self.chars.next_if_eq(&'\n').is_none() {
                        return self.fail("a ` is not at the end of the line");
                    }
                    self.line = self.line.saturating_add(1);
                    continue;
                }
                _ if ch.is_whitespace() || ch == '\u{feff}' => continue,
                _ if ch.is_alphanumeric() || matches!(ch, '$' | '-' | '_' | '.') => {
                    let mut word = String::from(ch);
                    while let Some(more) = self.chars.next_if(|next| {
                        next.is_alphanumeric() || matches!(next, '-' | '_' | '.' | ':' | '/' | '+')
                    }) {
                        word.push(more);
                    }
                    Token::Word(word)
                }
                _ => return self.fail(&format!("{ch} is not part of a data file")),
            });
        }
    }

    fn at(&mut self, tokens: &[Token]) -> Result<bool, Error> {
        let token = self.take()?;
        let found = tokens.contains(&token);
        self.peeked = Some(token);
        Ok(found)
    }

    fn take(&mut self) -> Result<Token, Error> {
        self.peeked.take().map_or_else(|| self.lexed(), Ok)
    }

    fn skip_ends(&mut self) -> Result<(), Error> {
        while self.at(&[Token::End])? {
            self.peeked = None;
        }
        Ok(())
    }

    fn one(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > DEPTH {
            return self.fail("values are nested too deeply");
        }
        Ok(match self.take()? {
            Token::Text(text) => Value::Text(text),
            Token::Word(word) if word.eq_ignore_ascii_case("$null") => Value::Null,
            Token::Word(word) => Value::Word(word),
            Token::TableOpen => Value::Table(self.table(depth.saturating_add(1))?),
            Token::ListOpen => Value::List(self.list(depth.saturating_add(1))?),
            _ => return self.fail("a value is missing"),
        })
    }

    fn value(&mut self, depth: usize) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        loop {
            self.skip_ends()?;
            let line = self.start;
            let value = self.one(depth)?;
            items.push(Item { line, value });
            if !self.at(&[Token::Comma])? {
                return Ok(items);
            }
            self.peeked = None;
        }
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Item>, Error> {
        let mut items = Vec::new();
        loop {
            self.skip_ends()?;
            if self.at(&[Token::Shut])? {
                self.peeked = None;
                return Ok(items);
            }
            items.extend(self.value(depth)?);
            if !self.at(&[Token::End, Token::Shut])? {
                return self.fail("a list has no end");
            }
        }
    }

    fn table(&mut self, depth: usize) -> Result<Table, Error> {
        let mut table = Table::default();
        loop {
            self.skip_ends()?;
            let line = self.start;
            let name = match self.take()? {
                Token::Close => return Ok(table),
                Token::Text(name) | Token::Word(name) => name,
                Token::Eof => return self.fail("a table has no end"),
                _ => return self.fail("an entry has no name"),
            };
            if self.take()? != Token::Equals {
                return self.fail("an entry has no value");
            }
            let mut items = self.value(depth)?;
            let value = match items.pop() {
                Some(item) if items.is_empty() => item.value,
                last => {
                    items.extend(last);
                    Value::List(items)
                }
            };
            if !self.at(&[Token::End, Token::Close])? {
                return self.fail("an entry has more than one value");
            }
            table.0.push(Entry { line, name, value });
        }
    }
}

#[inline]
#[must_use]
pub fn decoded(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest
            .chunks(2)
            .map(|pair| match *pair {
                [first, second] => unit([first, second]),
                _ => 0xfffd,
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match *bytes {
        [0xff, 0xfe, ref rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, ref rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[inline]
#[must_use]
pub fn is_dependency_list(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    DEPENDENCY_LISTS.contains(&base.as_str()) || base.ends_with(DEPENDENCY_SUFFIX)
}

#[inline]
#[must_use]
pub fn names_dependencies(path: &str, bytes: &[u8]) -> bool {
    if is_dependency_list(path) {
        return true;
    }
    let text = decoded(bytes);
    parse(&text).map_or_else(
        |_| text.contains(REQUIRED_MODULES),
        |table| {
            table
                .get(REQUIRED_MODULES)
                .is_some_and(|entry| !entry.items().is_empty())
        },
    )
}

#[inline]
pub fn parse(text: &str) -> Result<Table, Error> {
    let mut parser = Parser {
        chars: text.chars().peekable(),
        line: 1,
        peeked: None,
        start: 1,
    };
    parser.skip_ends()?;
    if parser.take()? != Token::TableOpen {
        return parser.fail("the file is not one @{ } table");
    }
    let table = parser.table(0)?;
    parser.skip_ends()?;
    if !parser.at(&[Token::Eof])? {
        return parser.fail("something follows the table");
    }
    Ok(table)
}

#[cfg(test)]
mod tests;
