use alloc::collections::BTreeMap;
use core::iter;

const PUNCT: [&str; 10] = ["..", "{", "}", "[", "]", "(", ")", "=", ",", ";"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Value {
    Flag(bool),
    Nil,
    Table(Table),
    Text(String),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Table {
    pub list: Vec<Value>,
    pub map: BTreeMap<String, Value>,
}

impl Value {
    #[must_use]
    pub(crate) const fn table(&self) -> Option<&Table> {
        match *self {
            Self::Table(ref table) => Some(table),
            Self::Text(_) | Self::Flag(_) | Self::Nil => None,
        }
    }

    #[must_use]
    pub(crate) fn text(&self) -> Option<&str> {
        match *self {
            Self::Text(ref text) => Some(text),
            Self::Flag(_) | Self::Nil | Self::Table(_) => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Name(String),
    Number(String),
    Punct(&'static str),
    Text(String),
}

struct Parser<'a> {
    at: usize,
    tokens: Vec<Token>,
    vars: &'a mut BTreeMap<String, Value>,
}

impl Parser<'_> {
    fn chunk(&mut self) -> Result<BTreeMap<String, Value>, String> {
        let mut globals = BTreeMap::new();
        while let Some(token) = self.peek().cloned() {
            let local = token == Token::Name("local".to_owned());
            if local {
                self.at += 1;
            }
            let Some(Token::Name(name)) = self.peek().cloned() else {
                return Err(format!("unsupported statement at {token:?}"));
            };
            self.at += 1;
            self.expect("=")?;
            let value = self.expression()?;
            let _unused3 = self.vars.insert(name.clone(), value.clone());
            if !local {
                let _unused4 = globals.insert(name, value);
            }
            let _unused5 = self.eat(";");
        }
        Ok(globals)
    }

    fn eat(&mut self, punct: &str) -> bool {
        if matches!(self.peek(), Some(&Token::Punct(found)) if found == punct) {
            self.at += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, punct: &str) -> Result<(), String> {
        if self.eat(punct) {
            Ok(())
        } else {
            Err(format!("expected {punct:?}, found {:?}", self.peek()))
        }
    }

    fn expression(&mut self) -> Result<Value, String> {
        let mut value = self.primary()?;
        while self.eat("..") {
            let right = self.primary()?;
            match (value.text(), right.text()) {
                (Some(left), Some(right)) => value = Value::Text(format!("{left}{right}")),
                _ => return Err("only strings are concatenated".to_owned()),
            }
        }
        Ok(value)
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn primary(&mut self) -> Result<Value, String> {
        let token = self
            .peek()
            .cloned()
            .ok_or("the file ends inside an expression")?;
        match token {
            Token::Text(text) | Token::Number(text) => {
                self.at += 1;
                Ok(Value::Text(text))
            }
            Token::Name(name) => {
                self.at += 1;
                match name.as_str() {
                    "true" => Ok(Value::Flag(true)),
                    "false" => Ok(Value::Flag(false)),
                    "nil" => Ok(Value::Nil),
                    _ => self.vars.get(&name).cloned().ok_or_else(|| {
                        format!(
                            "{name} is not a plain value; rockspecs may only use strings and tables"
                        )
                    }),
                }
            }
            Token::Punct("{") => {
                self.at += 1;
                self.table()
            }
            other @ Token::Punct(_) => Err(format!("unsupported expression at {other:?}")),
        }
    }

    fn table(&mut self) -> Result<Value, String> {
        let mut table = Table::default();
        while !self.eat("}") {
            match (self.peek().cloned(), self.tokens.get(self.at + 1)) {
                (Some(Token::Name(key)), Some(&Token::Punct("="))) => {
                    self.at += 2;
                    let _unused1 = table.map.insert(key, self.expression()?);
                }
                (Some(Token::Punct("[")), _) => {
                    self.at += 1;
                    let key = self.expression()?;
                    self.expect("]")?;
                    self.expect("=")?;
                    let key = key.text().ok_or("a table key must be a string")?.to_owned();
                    let _unused2 = table.map.insert(key, self.expression()?);
                }
                _ => table.list.push(self.expression()?),
            }
            if !self.eat(",") && !self.eat(";") {
                self.expect("}")?;
                break;
            }
        }
        Ok(Value::Table(table))
    }
}

fn long_bracket(chars: &[char], at: usize) -> Option<(usize, usize)> {
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while chars.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (chars.get(at + 1 + level) == Some(&'[')).then_some((level, at + 2 + level))
}

fn long_end(chars: &[char], from: usize, level: usize) -> Option<usize> {
    let close: Vec<char> = iter::once(']')
        .chain(iter::repeat_n('=', level))
        .chain(iter::once(']'))
        .collect();
    (from..chars.len()).find(|&at| chars.get(at..).is_some_and(|rest| rest.starts_with(&close)))
}

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&ch) = chars.get(at) {
        if ch.is_whitespace() {
            at += 1;
        } else if ch == '-' && chars.get(at + 1) == Some(&'-') {
            at += 2;
            if let Some((level, body)) = long_bracket(&chars, at) {
                let end = long_end(&chars, body, level).ok_or("unterminated comment")?;
                at = end + level + 2;
            } else {
                while chars.get(at).is_some_and(|&next| next != '\n') {
                    at += 1;
                }
            }
        } else if ch == '"' || ch == '\'' {
            let mut value = String::new();
            at += 1;
            loop {
                match chars.get(at).copied() {
                    None | Some('\n') => return Err("unterminated string".to_owned()),
                    Some('\\') => {
                        let next = chars.get(at + 1).ok_or("unterminated string")?;
                        value.push(match *next {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        at += 2;
                    }
                    Some(end) if end == ch => {
                        at += 1;
                        break;
                    }
                    Some(other) => {
                        value.push(other);
                        at += 1;
                    }
                }
            }
            tokens.push(Token::Text(value));
        } else if let Some((level, body)) = long_bracket(&chars, at) {
            let end = long_end(&chars, body, level).ok_or("unterminated string")?;
            let value: String = chars
                .get(body..end)
                .ok_or("unterminated string")?
                .iter()
                .collect();
            tokens.push(Token::Text(
                value.strip_prefix('\n').unwrap_or(&value).to_owned(),
            ));
            at = end + level + 2;
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            let start = at;
            while chars
                .get(at)
                .is_some_and(|&next| next.is_ascii_alphanumeric() || next == '_')
            {
                at += 1;
            }
            tokens.push(Token::Name(
                chars
                    .get(start..at)
                    .ok_or("name out of range")?
                    .iter()
                    .collect(),
            ));
        } else if ch.is_ascii_digit() {
            let start = at;
            while chars
                .get(at)
                .is_some_and(|&next| next.is_ascii_alphanumeric() || next == '.')
            {
                at += 1;
            }
            tokens.push(Token::Number(
                chars
                    .get(start..at)
                    .ok_or("number out of range")?
                    .iter()
                    .collect(),
            ));
        } else if let Some(punct) = PUNCT.iter().find(|punct| {
            chars
                .get(at..)
                .is_some_and(|rest| rest.starts_with(&punct.chars().collect::<Vec<_>>()))
        }) {
            tokens.push(Token::Punct(punct));
            at += punct.len();
        } else {
            return Err(format!("unsupported character {ch:?}"));
        }
    }
    Ok(tokens)
}

/// # Errors
/// Fails when the file uses more than assignments of strings and tables.
pub(crate) fn parse(text: &str) -> Result<BTreeMap<String, Value>, String> {
    let mut vars = BTreeMap::new();
    let tokens = tokenize(text)?;
    Parser {
        at: 0,
        tokens,
        vars: &mut vars,
    }
    .chunk()
}
