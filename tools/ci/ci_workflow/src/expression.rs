use core::iter::Peekable;
use core::str::Chars;

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Known(Value),
    Truthy,
    Falsy,
    Unknown,
}

impl Outcome {
    #[must_use]
    #[inline]
    pub fn truth(&self) -> Option<bool> {
        match *self {
            Self::Known(ref value) => Some(truthy(value)),
            Self::Truthy => Some(true),
            Self::Falsy => Some(false),
            Self::Unknown => None,
        }
    }
}

#[must_use]
#[inline]
pub fn truthy(value: &Value) -> bool {
    match *value {
        Value::Null => false,
        Value::Bool(flag) => flag,
        Value::String(ref text) => !text.is_empty(),
        Value::Number(ref number) => number.as_f64().is_some_and(|float| float.abs() > 0.0),
        Value::Array(_) | Value::Object(_) => true,
    }
}

#[must_use]
#[inline]
pub fn string_of(value: &Value) -> String {
    match *value {
        Value::Null => String::new(),
        Value::String(ref text) => text.clone(),
        ref other => other.to_string(),
    }
}

fn equal(left: &Outcome, right: &Outcome) -> Option<bool> {
    match (left, right) {
        (Outcome::Known(Value::String(one)), Outcome::Known(Value::String(other))) => {
            Some(one.eq_ignore_ascii_case(other))
        }
        (Outcome::Known(Value::Bool(one)), Outcome::Known(Value::Bool(other))) => {
            Some(one == other)
        }
        (Outcome::Known(Value::Null), Outcome::Known(Value::Null)) => Some(true),
        _ => None,
    }
}

fn known(flag: Option<bool>) -> Outcome {
    flag.map_or(Outcome::Unknown, |found| Outcome::Known(Value::Bool(found)))
}

fn word(chars: &mut Peekable<Chars<'_>>, first: char) -> String {
    let mut found = first.to_string();
    while let Some(next) =
        chars.next_if(|next| next.is_alphanumeric() || matches!(next, '_' | '.' | '-' | '*'))
    {
        found.push(next);
    }
    found
}

fn literal(chars: &mut Peekable<Chars<'_>>) -> Result<String, String> {
    let mut found = String::from("'");
    loop {
        match chars.next().ok_or("an open string literal")? {
            '\'' if chars.next_if_eq(&'\'').is_some() => found.push('\''),
            '\'' => return Ok(found),
            other => found.push(other),
        }
    }
}

fn tokens(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(first) = chars.next() {
        match first {
            '\'' => out.push(literal(&mut chars)?),
            '(' | ')' | ',' => out.push(first.to_string()),
            '&' | '|' | '=' => {
                if chars.next() != Some(first) {
                    return Err(format!("a single {first}"));
                }
                out.push(format!("{first}{first}"));
            }
            '!' if chars.next_if_eq(&'=').is_some() => out.push("!=".to_owned()),
            '!' => out.push("!".to_owned()),
            _ if first.is_whitespace() => {}
            _ if first.is_alphanumeric() || matches!(first, '_' | '-') => {
                out.push(word(&mut chars, first));
            }
            other => return Err(format!("the operator {other}")),
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [String],
    at: usize,
    context: &'a dyn Fn(&str) -> Outcome,
}

impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        let found = self.tokens.get(self.at).is_some_and(|next| next == token);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(format!("no {token} where one must follow"))
        }
    }

    fn or(&mut self) -> Result<Outcome, String> {
        let mut left = self.and()?;
        while self.eat("||") {
            let right = self.and()?;
            left = match (left.truth(), right.truth()) {
                (Some(true), _) => left,
                (Some(false), _) => right,
                (None, Some(true)) => Outcome::Truthy,
                (None, _) => Outcome::Unknown,
            };
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Outcome, String> {
        let mut left = self.not()?;
        while self.eat("&&") {
            let right = self.not()?;
            left = match (left.truth(), right.truth()) {
                (Some(false), _) => left,
                (Some(true), _) => right,
                (None, Some(false)) => Outcome::Falsy,
                (None, _) => Outcome::Unknown,
            };
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Outcome, String> {
        if self.eat("!") {
            return Ok(known(self.not()?.truth().map(|flag| !flag)));
        }
        let left = self.primary()?;
        if self.eat("==") {
            return Ok(known(equal(&left, &self.primary()?)));
        }
        if self.eat("!=") {
            return Ok(known(equal(&left, &self.primary()?).map(|same| !same)));
        }
        Ok(left)
    }

    fn arguments(&mut self) -> Result<Vec<Outcome>, String> {
        let mut found = Vec::new();
        if self.eat(")") {
            return Ok(found);
        }
        loop {
            found.push(self.or()?);
            if !self.eat(",") {
                self.expect(")")?;
                return Ok(found);
            }
        }
    }

    fn primary(&mut self) -> Result<Outcome, String> {
        let token = self
            .tokens
            .get(self.at)
            .ok_or("nothing after an operator")?;
        self.at += 1;
        if let Some(text) = token.strip_prefix('\'') {
            return Ok(Outcome::Known(Value::String(text.to_owned())));
        }
        if token == "(" {
            let inner = self.or()?;
            self.expect(")")?;
            return Ok(inner);
        }
        if self.eat("(") {
            let arguments = self.arguments()?;
            return call(token, &arguments);
        }
        match token.as_str() {
            "true" => Ok(Outcome::Known(Value::Bool(true))),
            "false" => Ok(Outcome::Known(Value::Bool(false))),
            "null" => Ok(Outcome::Known(Value::Null)),
            name if name.starts_with(|first: char| first.is_alphabetic() || first == '_') => {
                Ok((self.context)(name))
            }
            other => Err(format!("{other} where a value must follow")),
        }
    }
}

fn call(name: &str, arguments: &[Outcome]) -> Result<Outcome, String> {
    let values: Option<Vec<&Value>> = arguments
        .iter()
        .map(|argument| match *argument {
            Outcome::Known(ref value) => Some(value),
            Outcome::Truthy | Outcome::Falsy | Outcome::Unknown => None,
        })
        .collect();
    let Some(values) = values else {
        return Ok(Outcome::Unknown);
    };
    let found = match (name, values.as_slice()) {
        ("always", &[]) => Value::Bool(true),
        ("format", &[pattern, ref parts @ ..]) => Value::String(
            parts
                .iter()
                .enumerate()
                .fold(string_of(pattern), |text, (index, part)| {
                    text.replace(&format!("{{{index}}}"), &string_of(part))
                }),
        ),
        ("startsWith", &[text, start]) => Value::Bool(
            string_of(text)
                .to_lowercase()
                .starts_with(&string_of(start).to_lowercase()),
        ),
        ("fromJSON", &[text]) => serde_json::from_str(&string_of(text))
            .map_err(|error| format!("fromJSON of invalid JSON: {error}"))?,
        _ => return Ok(Outcome::Unknown),
    };
    Ok(Outcome::Known(found))
}

fn body(text: &str) -> Result<&str, String> {
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix("${{")
        .and_then(|rest| rest.strip_suffix("}}"))
        .unwrap_or(trimmed);
    if inner.contains("${{") || inner.contains("}}") {
        return Err("text around an expression".to_owned());
    }
    Ok(inner)
}

#[inline]
pub fn evaluate(text: &str, context: &dyn Fn(&str) -> Outcome) -> Result<Outcome, String> {
    let read = || {
        let found = tokens(body(text)?)?;
        let mut parser = Parser {
            tokens: &found,
            at: 0,
            context,
        };
        let value = parser.or()?;
        if parser.at == found.len() {
            Ok(value)
        } else {
            Err("text after the end".to_owned())
        }
    };
    read().map_err(|error| format!("cannot read the expression {text}: {error}"))
}

pub(crate) fn calls_any(text: &str, functions: &[&str]) -> Result<bool, String> {
    let found = tokens(body(text)?)?;
    Ok(found
        .iter()
        .zip(found.iter().skip(1))
        .any(|(name, next)| next == "(" && functions.contains(&name.as_str())))
}
