use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;

const PUNCT: [&str; 14] = [
    "..", "==", "~=", "{", "}", "[", "]", "(", ")", "=", ",", ";", ".", ":",
];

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

    const fn truthy(&self) -> bool {
        !matches!(*self, Self::Nil | Self::Flag(false))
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

#[derive(Clone, Debug)]
struct Function {
    body: usize,
    params: Vec<String>,
}

struct Parser {
    at: usize,
    tokens: Vec<Token>,
    vars: BTreeMap<String, Value>,
    functions: BTreeMap<String, Function>,
}

impl Parser {
    fn chunk(&mut self) -> Result<BTreeMap<String, Value>, String> {
        let mut globals = BTreeSet::new();
        while self.peek().is_some() {
            self.statement(&mut globals, true)?;
        }
        Ok(globals
            .into_iter()
            .filter_map(|name| self.vars.remove_entry(&name))
            .collect())
    }

    fn statement(&mut self, globals: &mut BTreeSet<String>, run: bool) -> Result<(), String> {
        if self.eat_word("if") {
            return self.branches(globals, run);
        }
        let token = self.peek().cloned();
        let local = self.eat_word("local");
        if local && self.eat_word("function") {
            return self.function();
        }
        let Some(Token::Name(name)) = self.peek().cloned() else {
            return Err(format!("unsupported statement at {token:?}"));
        };
        self.at += 1;
        let field = if self.eat(".") {
            Some(self.name()?)
        } else {
            None
        };
        self.expect("=")?;
        let value = self.expression()?;
        let _unused5 = self.eat(";");
        if !run {
            return Ok(());
        }
        if let Some(field) = field {
            let Some(&mut Value::Table(ref mut table)) = self.vars.get_mut(&name) else {
                return Err(format!("{name} is not a table"));
            };
            let _unused4 = table.map.insert(field, value);
        } else {
            let _unused3 = self.vars.insert(name.clone(), value);
            if !local {
                let _unused12 = globals.insert(name);
            }
        }
        Ok(())
    }

    fn branches(&mut self, globals: &mut BTreeSet<String>, run: bool) -> Result<(), String> {
        let mut open = run;
        loop {
            let condition = self.expression()?;
            if !self.eat_word("then") {
                return Err(format!("expected then, found {:?}", self.peek()));
            }
            let taken = open && condition.truthy();
            self.block(globals, taken)?;
            open = open && !taken;
            if !self.eat_word("elseif") {
                break;
            }
        }
        if self.eat_word("else") {
            self.block(globals, open)?;
        }
        if self.eat_word("end") {
            Ok(())
        } else {
            Err(format!("expected end, found {:?}", self.peek()))
        }
    }

    fn block(&mut self, globals: &mut BTreeSet<String>, run: bool) -> Result<(), String> {
        while self.peek().is_some() && !self.closes_block() {
            self.statement(globals, run)?;
        }
        Ok(())
    }

    fn closes_block(&self) -> bool {
        matches!(self.peek(), Some(Token::Name(word)) if ["else", "elseif", "end"].contains(&word.as_str()))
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

    fn eat_word(&mut self, word: &str) -> bool {
        if matches!(self.peek(), Some(Token::Name(found)) if found == word) {
            self.at += 1;
            return true;
        }
        false
    }

    fn name(&mut self) -> Result<String, String> {
        let Some(Token::Name(name)) = self.peek().cloned() else {
            return Err(format!("expected a name, found {:?}", self.peek()));
        };
        self.at += 1;
        Ok(name)
    }

    fn function(&mut self) -> Result<(), String> {
        let name = self.name()?;
        self.expect("(")?;
        let mut params = Vec::new();
        while !self.eat(")") {
            params.push(self.name()?);
            let _unused6 = self.eat(",");
        }
        let body = self.at;
        while !self.eat_word("end") {
            if self.peek().is_none() {
                return Err(format!("function {name} has no end"));
            }
            self.at += 1;
        }
        let _unused7 = self.functions.insert(name, Function { body, params });
        Ok(())
    }

    fn call(&mut self, name: &str) -> Result<Value, String> {
        let Some(function) = self.functions.remove(name) else {
            return Err(format!("{name} is not a local function"));
        };
        let mut args = Vec::new();
        while !self.eat(")") {
            args.push(self.expression()?);
            let _unused8 = self.eat(",");
        }
        let resume = self.at;
        let outer = self.vars.clone();
        let mut args = args.into_iter();
        for param in &function.params {
            let _unused9 = self
                .vars
                .insert(param.clone(), args.next().unwrap_or(Value::Nil));
        }
        self.at = function.body;
        let value = loop {
            if self.eat_word("return") {
                break self.expression()?;
            }
            if !self.eat_word("local") {
                return Err(format!("function {name} may only set locals and return"));
            }
            let local = self.name()?;
            self.expect("=")?;
            let value = self.expression()?;
            let _unused10 = self.vars.insert(local, value);
        };
        self.at = resume;
        self.vars = outer;
        let _unused11 = self.functions.insert(name.to_owned(), function);
        Ok(value)
    }

    fn expression(&mut self) -> Result<Value, String> {
        let mut value = self.conjunction()?;
        while self.eat_word("or") {
            let right = self.conjunction()?;
            if !value.truthy() {
                value = right;
            }
        }
        Ok(value)
    }

    fn conjunction(&mut self) -> Result<Value, String> {
        let mut value = self.comparison()?;
        while self.eat_word("and") {
            let right = self.comparison()?;
            if value.truthy() {
                value = right;
            }
        }
        Ok(value)
    }

    fn comparison(&mut self) -> Result<Value, String> {
        let value = self.concatenation()?;
        if self.eat("==") {
            return Ok(Value::Flag(value == self.concatenation()?));
        }
        if self.eat("~=") {
            return Ok(Value::Flag(value != self.concatenation()?));
        }
        Ok(value)
    }

    fn concatenation(&mut self) -> Result<Value, String> {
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
                    _ => self.named(&name),
                }
            }
            Token::Punct("(") => {
                self.at += 1;
                let value = self.expression()?;
                self.expect(")")?;
                self.method(value)
            }
            Token::Punct("{") => {
                self.at += 1;
                self.table()
            }
            other @ Token::Punct(_) => Err(format!("unsupported expression at {other:?}")),
        }
    }

    fn named(&mut self, name: &str) -> Result<Value, String> {
        if self.eat("(") {
            return self.call(name);
        }
        let mut value = self.vars.get(name).cloned().ok_or_else(|| {
            format!("{name} is not a plain value; rockspecs may only use strings and tables")
        })?;
        loop {
            let key = if self.eat("[") {
                let key = self.expression()?;
                self.expect("]")?;
                key.text().ok_or("a table key must be a string")?.to_owned()
            } else if self.eat(".") {
                self.name()?
            } else {
                return self.method(value);
            };
            value = value
                .table()
                .and_then(|table| table.map.get(&key))
                .cloned()
                .unwrap_or(Value::Nil);
        }
    }

    fn method(&mut self, value: Value) -> Result<Value, String> {
        if !self.eat(":") {
            return Ok(value);
        }
        if !self.eat_word("format") {
            return Err("the only string method is format".to_owned());
        }
        self.expect("(")?;
        let mut args = Vec::new();
        while !self.eat(")") {
            args.push(self.expression()?);
            let _unused13 = self.eat(",");
        }
        let template = value.text().ok_or("format needs a string")?;
        format(template, &args).map(Value::Text)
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

fn format(template: &str, args: &[Value]) -> Result<String, String> {
    let mut args = args.iter();
    let mut text = String::new();
    for (index, piece) in template.split("%%").enumerate() {
        if index > 0 {
            text.push('%');
        }
        let mut parts = piece.split("%s");
        let mut part = parts.next().unwrap_or_default();
        loop {
            if part.contains('%') {
                return Err(format!("format {template:?} may only use %s"));
            }
            text.push_str(part);
            let Some(next) = parts.next() else {
                break;
            };
            let arg = args.next().and_then(Value::text);
            text.push_str(arg.ok_or_else(|| format!("format {template:?} needs a string"))?);
            part = next;
        }
    }
    Ok(text)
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

fn digits(chars: &[char], from: usize, radix: u32, most: usize) -> (u32, usize) {
    let mut number = 0;
    let mut at = from;
    while at - from < most {
        let Some(digit) = chars.get(at).and_then(|ch| ch.to_digit(radix)) else {
            break;
        };
        number = number * radix + digit;
        at += 1;
    }
    (number, at)
}

fn escape(chars: &[char], at: usize, value: &mut String) -> Result<usize, String> {
    let next = *chars.get(at).ok_or("unterminated string")?;
    let simple = match next {
        'a' => Some('\u{7}'),
        'b' => Some('\u{8}'),
        'f' => Some('\u{c}'),
        'n' | '\n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        'v' => Some('\u{b}'),
        '\\' | '"' | '\'' => Some(next),
        _ => None,
    };
    if let Some(ch) = simple {
        value.push(ch);
        return Ok(at + 1);
    }
    let (code, end) = match next {
        'z' => {
            let mut end = at + 1;
            while chars.get(end).is_some_and(|ch| ch.is_whitespace()) {
                end += 1;
            }
            return Ok(end);
        }
        'x' => {
            let (code, end) = digits(chars, at + 1, 16, 2);
            if end != at + 3 {
                return Err("\\x needs two hex digits".to_owned());
            }
            (code, end)
        }
        '0'..='9' => digits(chars, at, 10, 3),
        'u' if chars.get(at + 1) == Some(&'{') => {
            let (code, end) = digits(chars, at + 2, 16, 8);
            if end == at + 2 || chars.get(end) != Some(&'}') {
                return Err("\\u needs hex digits in braces".to_owned());
            }
            (code, end + 1)
        }
        other => return Err(format!("invalid escape \\{other}")),
    };
    let ch = char::from_u32(code)
        .filter(|ch| next == 'u' || ch.is_ascii())
        .ok_or_else(|| {
            format!("escape for code {code} is not an ASCII byte or a character; write it directly")
        })?;
    value.push(ch);
    Ok(end)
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
                    Some('\\') => at = escape(&chars, at + 1, &mut value)?,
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

pub(crate) fn parse(text: &str) -> Result<BTreeMap<String, Value>, String> {
    let tokens = tokenize(text)?;
    Parser {
        at: 0,
        tokens,
        vars: BTreeMap::new(),
        functions: BTreeMap::new(),
    }
    .chunk()
}
