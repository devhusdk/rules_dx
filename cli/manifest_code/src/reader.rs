use crate::lexer::{Shape, Syntax, Token, tokens};
use alloc::rc::Rc;
use core::ops::Range;
use dx_manifest::Error;

const DEEPEST: usize = 64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Value {
    pub kind: Kind,
    pub span: Range<usize>,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kind {
    Text(String),
    Symbol(String),
    Word(String),
    Words(Vec<String>),
    List(List),
    Call(String, List),
    Pair(Box<Value>, &'static str, Box<Value>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct List {
    pub items: Vec<Item>,
    pub open: Range<usize>,
    pub close: Range<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub key: Option<Key>,
    pub value: Value,
    pub span: Range<usize>,
    pub comma: Option<Range<usize>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Key {
    pub text: String,
    pub span: Range<usize>,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Nesting {
    Opens,
    Closes,
    Same,
}

#[derive(Clone, Debug)]
pub struct Reader<'text> {
    syntax: &'static Syntax,
    text: &'text str,
    tokens: Rc<[Token]>,
    at: usize,
    last: Range<usize>,
    last_line: usize,
}

impl Value {
    #[inline]
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(text) => Some(text),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(text) | Kind::Symbol(text) | Kind::Word(text) => Some(text),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub fn names(&self) -> Option<Vec<&str>> {
        match &self.kind {
            Kind::Words(words) => Some(words.iter().map(String::as_str).collect()),
            Kind::List(list) => list
                .items
                .iter()
                .map(|item| item.value.name().filter(|_| item.key.is_none()))
                .collect(),
            _ => Some(vec![self.name()?]),
        }
    }

    #[inline]
    #[must_use]
    pub const fn list(&self) -> Option<&List> {
        match &self.kind {
            Kind::List(list) => Some(list),
            _ => None,
        }
    }
}

impl List {
    #[inline]
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.items
            .iter()
            .find(|item| item.key.as_ref().is_some_and(|found| found.text == key))
            .map(|item| &item.value)
    }
}

impl<'text> Reader<'text> {
    #[inline]
    pub fn new(syntax: &'static Syntax, text: &'text str) -> Result<Self, Error> {
        if let Some(message) = dx_conflict::conflict_in(text) {
            return Err(Error::new(message));
        }
        Ok(Self {
            syntax,
            text,
            tokens: tokens(syntax, text).into(),
            at: 0,
            last: 0..0,
            last_line: 1,
        })
    }

    #[inline]
    #[must_use]
    pub fn written(&self, span: Range<usize>) -> &'text str {
        self.text.get(span).unwrap_or_default()
    }

    #[inline]
    pub fn done(&mut self) -> bool {
        self.peek().is_none()
    }

    #[inline]
    pub fn start(&mut self) -> usize {
        self.peek()
            .map_or(self.text.len(), |token| token.span.start)
    }

    #[inline]
    #[must_use]
    pub const fn end(&self) -> usize {
        self.last.end
    }

    #[inline]
    pub fn line(&mut self) -> usize {
        self.peek().map_or(self.last_line, |token| token.line)
    }

    #[inline]
    pub fn on_new_line(&mut self) -> bool {
        let end = self.last.end;
        let start = self.start();
        self.done() || self.written(end..start).contains('\n')
    }

    #[inline]
    pub fn at_mark(&mut self, mark: &str) -> bool {
        matches!(self.peek(), Some(Token { shape: Shape::Mark(found), .. }) if *found == mark)
    }

    #[inline]
    pub fn at_word(&mut self, word: &str) -> bool {
        matches!(self.peek(), Some(Token { shape: Shape::Word(found), .. }) if found == word)
    }

    #[inline]
    pub fn mark(&mut self, mark: &str) -> bool {
        self.at_mark(mark) && self.next().is_some()
    }

    #[inline]
    pub fn word(&mut self, word: &str) -> bool {
        self.at_word(word) && self.next().is_some()
    }

    #[inline]
    pub fn any_word(&mut self) -> Option<String> {
        let Some(Token {
            shape: Shape::Word(word),
            ..
        }) = self.peek()
        else {
            return None;
        };
        let word = word.clone();
        self.skip();
        Some(word)
    }

    fn skip(&mut self) {
        let _token = self.next();
    }

    #[inline]
    pub fn skip_closed(&mut self) -> bool {
        !self.at_unclosed() && self.next().is_some()
    }

    fn at_unclosed(&self) -> bool {
        self.peek()
            .is_some_and(|token| matches!(token.shape, Shape::Unclosed(_)))
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.peek()?.clone();
        self.at = self.at.saturating_add(1);
        self.last = token.span.clone();
        self.last_line = token.line;
        Some(token)
    }

    #[inline]
    pub fn need_mark(&mut self, mark: &str) -> Result<(), Error> {
        if self.mark(mark) {
            return Ok(());
        }
        Err(self.unexpected())
    }

    #[inline]
    pub fn need_word(&mut self, word: &str) -> Result<(), Error> {
        if self.word(word) {
            return Ok(());
        }
        Err(self.unexpected())
    }

    #[inline]
    #[must_use]
    pub fn error(&self, line: usize, problem: &str) -> Error {
        Error::at(line, format!("{problem}. {}", self.syntax.advice))
    }

    #[inline]
    #[must_use]
    pub fn logic(&self, line: usize, code: &str) -> Error {
        self.error(
            line,
            &format!(
                "dx reads {} as a plain list and does not run it, so it can't use `{code}`",
                self.syntax.file
            ),
        )
    }

    #[inline]
    pub fn unexpected(&mut self) -> Error {
        let Some(token) = self.peek().cloned() else {
            return self.error(
                self.last_line,
                &format!("{} ends too early", self.syntax.file),
            );
        };
        if let Shape::Unclosed(what) = token.shape {
            return self.error(token.line, &format!("the {what} is not closed"));
        }
        let code = self.written(token.span).lines().next().unwrap_or_default();
        self.logic(token.line, code)
    }

    #[inline]
    #[must_use]
    pub fn nesting(&self) -> Nesting {
        let Some(token) = self.peek() else {
            return Nesting::Same;
        };
        let next = self.tokens.get(self.at.saturating_add(1));
        let is_key = next.is_some_and(|next| next.shape == Shape::Mark(":"));
        match &token.shape {
            Shape::Mark("(" | "[" | "{" | "%{") => Nesting::Opens,
            Shape::Mark(")" | "]" | "}") => Nesting::Closes,
            Shape::Word(word) if !is_key => match word.as_str() {
                "do" | "fn" => Nesting::Opens,
                "end" => Nesting::Closes,
                _ => Nesting::Same,
            },
            _ => Nesting::Same,
        }
    }

    fn skip_value(&mut self) -> Result<Value, Error> {
        let start = self.start();
        let line = self.line();
        let mut depth = 0_usize;
        while !self.done() {
            if self.at_unclosed() {
                return Err(self.unexpected());
            }
            match self.nesting() {
                Nesting::Opens => depth = depth.saturating_add(1),
                Nesting::Closes if depth == 0 => break,
                Nesting::Closes => depth = depth.saturating_sub(1),
                Nesting::Same if depth == 0 && self.at_mark(",") => break,
                Nesting::Same => {}
            }
            self.skip();
        }
        Ok(Value {
            kind: Kind::Word(String::new()),
            span: start..self.last.end,
            line,
        })
    }

    #[inline]
    pub fn fields(&mut self, wanted: &str) -> Result<List, Error> {
        self.need_mark("[")?;
        let open = self.last.clone();
        let mut items = Vec::new();
        while !self.mark("]") {
            if self.done() {
                return Err(self.unexpected());
            }
            let span = self.start()..self.start();
            let line = self.line();
            let Some(text) = self.any_word() else {
                return Err(self.unexpected());
            };
            let key = Key {
                span: span.start..self.last.end,
                line,
                text,
            };
            self.need_mark(":")?;
            let value = if key.text == wanted {
                self.value()?
            } else {
                self.skip_value()?
            };
            let span = span.start..value.span.end;
            let comma = self.mark(",").then(|| self.last.clone());
            if comma.is_none() && !self.at_mark("]") {
                return Err(self.unexpected());
            }
            items.push(Item {
                key: Some(key),
                value,
                span,
                comma,
            });
        }
        Ok(List {
            items,
            open,
            close: self.last.clone(),
        })
    }

    #[inline]
    pub fn value(&mut self) -> Result<Value, Error> {
        self.value_at(0)
    }

    fn value_at(&mut self, depth: usize) -> Result<Value, Error> {
        let left = self.single(depth)?;
        let Some(Token {
            shape: Shape::Mark(mark),
            ..
        }) = self.peek()
        else {
            return Ok(left);
        };
        let mark = *mark;
        if !self.syntax.operators.contains(&mark) {
            return Ok(left);
        }
        self.skip();
        let right = self.single(depth)?;
        Ok(Value {
            span: left.span.start..right.span.end,
            line: left.line,
            kind: Kind::Pair(Box::new(left), mark, Box::new(right)),
        })
    }

    fn single(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > DEEPEST {
            let line = self.line();
            return Err(self.error(line, "the brackets are nested too deep"));
        }
        let Some(token) = self.peek().cloned() else {
            return Err(self.unexpected());
        };
        let line = token.line;
        let start = token.span.start;
        let kind = match token.shape {
            Shape::Text(text) => {
                self.skip();
                Kind::Text(text)
            }
            Shape::Words(words) => {
                self.skip();
                Kind::Words(words)
            }
            Shape::Symbol(name) => {
                self.skip();
                self.called(name, true, depth)?
            }
            Shape::Word(name) => {
                self.skip();
                let kind = self.called(name, false, depth)?;
                if !self.is_plain(&kind) {
                    return Err(self.logic(line, self.written(start..self.last.end)));
                }
                kind
            }
            Shape::Mark(open @ ("[" | "{" | "%{")) => {
                self.skip();
                Kind::List(self.items(open, depth)?)
            }
            _ => return Err(self.unexpected()),
        };
        Ok(Value {
            kind,
            span: start..self.last.end,
            line,
        })
    }

    fn is_plain(&mut self, kind: &Kind) -> bool {
        match kind {
            Kind::Call(..) => self.syntax.calls,
            Kind::Word(word) => {
                word.starts_with(|ch: char| ch.is_ascii_digit())
                    || self.syntax.constants.contains(&word.as_str())
                    || self.at_pair()
            }
            _ => true,
        }
    }

    fn at_pair(&mut self) -> bool {
        self.syntax.pairs.iter().any(|pair| self.at_mark(pair))
    }

    fn called(&mut self, name: String, symbol: bool, depth: usize) -> Result<Kind, Error> {
        if self.start() == self.last.end && self.mark("(") {
            return Ok(Kind::Call(name, self.items("(", depth)?));
        }
        Ok(if symbol {
            Kind::Symbol(name)
        } else {
            Kind::Word(name)
        })
    }

    #[inline]
    pub fn arguments(&mut self) -> Result<List, Error> {
        if self.start() == self.last.end && self.mark("(") {
            return self.items("(", 0);
        }
        let mut items = Vec::new();
        let open = self.last.end..self.last.end;
        while !self.done() {
            let mut item = self.item(0)?;
            let more = self.mark(",");
            if more {
                item.comma = Some(self.last.clone());
            }
            items.push(item);
            if !more {
                break;
            }
        }
        Ok(List {
            items,
            open,
            close: self.last.end..self.last.end,
        })
    }

    fn items(&mut self, open: &str, depth: usize) -> Result<List, Error> {
        let opened = self.last.clone();
        let line = self.last_line;
        let close = match open {
            "(" => ")",
            "[" => "]",
            _ => "}",
        };
        let mut items = Vec::new();
        while !self.mark(close) {
            if self.done() {
                return Err(self.error(line, &format!("the `{open}` is not closed")));
            }
            let mut item = self.item(depth.saturating_add(1))?;
            if self.mark(",") || self.syntax.long_brackets && self.mark(";") {
                item.comma = Some(self.last.clone());
            } else if !self.at_mark(close) && !self.done() {
                return Err(self.unexpected());
            }
            items.push(item);
        }
        Ok(List {
            items,
            open: opened,
            close: self.last.clone(),
        })
    }

    fn item(&mut self, depth: usize) -> Result<Item, Error> {
        if self.syntax.long_brackets && self.mark("[") {
            let start = self.last.start;
            let key = self.value_at(depth)?;
            self.need_mark("]")?;
            return self.keyed(&key, start, depth);
        }
        let value = self.value_at(depth)?;
        let start = value.span.start;
        if self.at_pair() {
            return self.keyed(&value, start, depth);
        }
        Ok(Item {
            key: None,
            span: value.span.clone(),
            value,
            comma: None,
        })
    }

    fn keyed(&mut self, key: &Value, start: usize, depth: usize) -> Result<Item, Error> {
        let Some(text) = key.name().map(str::to_owned) else {
            return Err(self.unexpected());
        };
        self.skip();
        let value = self.value_at(depth)?;
        Ok(Item {
            key: Some(Key {
                text,
                span: key.span.clone(),
                line: key.line,
            }),
            span: start..value.span.end,
            value,
            comma: None,
        })
    }
}
