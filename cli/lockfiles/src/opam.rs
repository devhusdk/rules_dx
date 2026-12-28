use alloc::collections::BTreeMap;
use alloc::collections::btree_map;
use core::ops::Range;

use dx_conflict::is_conflict_marker;
use dx_version_order::OpamVersion;

use crate::Error;

const DEV_FLAGS: [&str; 4] = ["dev", "with-dev-setup", "with-doc", "with-test"];

const TOOL_FLAGS: [&str; 3] = ["dev", "with-dev-setup", "with-doc"];

pub const LOCKED_SUFFIX: &str = ".opam.locked";

const TOOLCHAIN_PACKAGES: [&str; 8] = [
    "compiler-cloning",
    "dune",
    "ocaml",
    "ocaml-base-compiler",
    "ocaml-compiler",
    "ocaml-config",
    "ocaml-system",
    "ocaml-variants",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub bounds: Vec<Range<usize>>,
    pub condition: Option<Range<usize>>,
    pub dev: bool,
    pub filter: String,
    pub item: Range<usize>,
    pub line: usize,
    pub name: String,
    pub tooling: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub origin: Option<String>,
    pub tooling: bool,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Checksum {
    Sha256(String),
    Sha512(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub checksum: Checksum,
    pub src: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Close,
    Open,
    Str,
    Word,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Token {
    at: Range<usize>,
    kind: Kind,
    line: usize,
    text: String,
}

impl Token {
    fn is(&self, kind: Kind, text: &str) -> bool {
        self.kind == kind && self.text == text
    }

    fn is_sign(&self) -> bool {
        self.kind == Kind::Word && self.text.starts_with(is_sign)
    }

    fn is_comparison(&self) -> bool {
        self.kind == Kind::Word
            && matches!(self.text.as_str(), "=" | "!=" | "<" | "<=" | ">" | ">=")
    }

    fn is_joint(&self) -> bool {
        self.is(Kind::Word, "&") || self.is(Kind::Word, "|")
    }

    fn unexpected(&self) -> Error {
        Error::at(self.line, &format!("has an unexpected {}", self.render()))
    }

    fn render(&self) -> String {
        match self.kind {
            Kind::Str => format!("\"{}\"", self.text),
            Kind::Close | Kind::Open | Kind::Word => self.text.clone(),
        }
    }
}

#[derive(Debug)]
struct Entry<'token> {
    filter: &'token [Token],
    name: &'token Token,
}

#[inline]
#[must_use]
pub fn is_toolchain(name: &str) -> bool {
    TOOLCHAIN_PACKAGES.contains(&name)
        || name.starts_with("base-")
        || name.starts_with("ocaml-options-")
}

#[inline]
pub fn pins(text: &str) -> Result<BTreeMap<String, Pin>, Error> {
    let all = tokens(text)?;
    let list = field(&all, "depends")?.ok_or_else(|| Error::new("has no depends field"))?;
    let origins = origins(field(&all, "pin-depends")?.unwrap_or_default())?;
    let mut out = BTreeMap::new();
    for Entry { filter, name } in entries(list, false)? {
        let version = version(filter)
            .ok_or_else(|| Error::at(name.line, &format!("has no = version for {}", name.text)))?
            .to_owned();
        let tooling = needs(filter, &TOOL_FLAGS);
        match out.entry(name.text.clone()) {
            btree_map::Entry::Vacant(slot) => {
                let _pin = slot.insert(Pin {
                    origin: origins.get(&name.text).cloned(),
                    tooling,
                    version,
                });
            }
            btree_map::Entry::Occupied(slot) if slot.get().version != version => {
                return Err(Error::at(
                    name.line,
                    &format!(
                        "pins {} at both {} and {version}",
                        slot.key(),
                        slot.get().version
                    ),
                ));
            }
            btree_map::Entry::Occupied(mut slot) => slot.get_mut().tooling &= tooling,
        }
    }
    Ok(out)
}

fn origins(value: &[Token]) -> Result<BTreeMap<String, String>, Error> {
    let mut out = BTreeMap::new();
    let mut package: Option<&Token> = None;
    for token in value {
        match (token.kind, package.take()) {
            (Kind::Str, Some(pinned)) => {
                let name = pinned.text.split('.').next().unwrap_or(&pinned.text);
                let _earlier = out.insert(name.to_owned(), token.text.clone());
            }
            (Kind::Str, None) => package = Some(token),
            (Kind::Close | Kind::Open, None) if matches!(&*token.text, "[" | "]") => {}
            _ => return Err(token.unexpected()),
        }
    }
    Ok(out)
}

#[inline]
pub fn dependencies(text: &str, key: &str) -> Result<Vec<Dependency>, Error> {
    let all = tokens(text)?;
    let Some(list) = field(&all, key)? else {
        return Ok(Vec::new());
    };
    Ok(entries(list, true)?
        .into_iter()
        .map(|Entry { filter, name }| Dependency {
            bounds: bounds(filter),
            condition: range(filter),
            dev: needs(filter, &DEV_FLAGS),
            filter: filter
                .iter()
                .map(Token::render)
                .collect::<Vec<_>>()
                .join(" "),
            item: name.at.start..end(filter, list).unwrap_or(name.at.end),
            line: name.line,
            name: name.text.clone(),
            tooling: needs(filter, &TOOL_FLAGS),
        })
        .collect())
}

#[inline]
pub fn allows(condition: &str, version: &str) -> Result<bool, Error> {
    Ok(admits(&tokens(condition)?, version) != Some(false))
}

#[inline]
pub fn field_range(text: &str, key: &str) -> Result<Option<Range<usize>>, Error> {
    Ok(field(&tokens(text)?, key)?.and_then(range))
}

fn range(tokens: &[Token]) -> Option<Range<usize>> {
    Some(tokens.first()?.at.start..tokens.last()?.at.end)
}

fn end(filter: &[Token], list: &[Token]) -> Option<usize> {
    let after = filter.last()?.at.end;
    list.iter()
        .find(|token| token.at.start >= after)
        .map(|close| close.at.end)
}

fn bounds(filter: &[Token]) -> Vec<Range<usize>> {
    filter
        .iter()
        .enumerate()
        .filter(|&(at, token)| {
            let is_left_free = at
                .checked_sub(1)
                .and_then(|left| filter.get(left))
                .is_none_or(|left| left.is_joint() || left.kind == Kind::Open);
            token.is_comparison() && is_left_free
        })
        .filter_map(|(at, sign)| {
            let value = filter.get(at.saturating_add(1))?;
            (value.kind == Kind::Str).then_some(sign.at.start..value.at.end)
        })
        .collect()
}

#[inline]
pub fn source(text: &str) -> Result<Option<Source>, Error> {
    let all = tokens(text)?;
    let Some(section) = field(&all, "url")? else {
        return Ok(None);
    };
    let body = inside(section);
    let listed = match field(body, "src")? {
        Some([found]) if found.kind == Kind::Str => found.text.clone(),
        Some([found, ..]) => return Err(found.unexpected()),
        Some([]) | None => return Err(Error::new("has a url section without src")),
    };
    let src = listed
        .strip_prefix("https://")
        .or_else(|| listed.strip_prefix("http://"))
        .map(|address| format!("https://{address}"))
        .ok_or_else(|| {
            Error::new(format!(
                "has the source {listed}, which is not an https address"
            ))
        })?;
    let checksums = field(body, "checksum")?.unwrap_or_default();
    let named = |prefix: &str| {
        checksums
            .iter()
            .filter(|token| token.kind == Kind::Str)
            .find_map(|token| token.text.strip_prefix(prefix).map(str::to_owned))
    };
    let checksum = named("sha256=")
        .map(Checksum::Sha256)
        .or_else(|| named("sha512=").map(Checksum::Sha512))
        .ok_or_else(|| Error::new(format!("has no sha256 or sha512 for {src}")))?;
    Ok(Some(Source { checksum, src }))
}

fn tokens(source: &str) -> Result<Vec<Token>, Error> {
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut open: Vec<Token> = Vec::new();
    let mut rest = chars.as_slice();
    let mut line = 1usize;
    let mut offset = source.len().saturating_sub(text.len());
    while let Some(&ch) = rest.first() {
        let (length, found) = if ch.is_whitespace() {
            (1, None)
        } else if ch == '#' {
            (run(rest, |next| next != '\n'), None)
        } else if rest.starts_with(&['(', '*']) {
            let end = rest
                .windows(2)
                .skip(2)
                .position(|pair| pair == ['*', ')'])
                .ok_or_else(|| Error::at(line, "has an unterminated comment"))?;
            (end.saturating_add(4), None)
        } else if ch == '"' {
            let (value, length) =
                string(rest).ok_or_else(|| Error::at(line, "has an unterminated string"))?;
            (length, Some((Kind::Str, value)))
        } else if matches!(ch, '[' | '{' | '(') {
            (1, Some((Kind::Open, ch.to_string())))
        } else if matches!(ch, ']' | '}' | ')') {
            (1, Some((Kind::Close, ch.to_string())))
        } else {
            let length = if is_sign(ch) {
                run(rest, |next| {
                    next == ch || (is_comparison(ch) && is_comparison(next))
                })
            } else {
                run(rest, is_word)
            };
            let word: String = rest.iter().take(length).collect();
            if is_conflict_marker(&word) {
                return Err(Error {
                    line: Some(line),
                    message: format!(
                        "has a merge conflict marker on line {line}; resolve the conflict first"
                    ),
                });
            }
            (length, Some((Kind::Word, word)))
        };
        let (read, tail) = rest.split_at_checked(length).unwrap_or((rest, &[]));
        let next_offset = offset.saturating_add(read.iter().map(|next| next.len_utf8()).sum());
        if let Some((kind, word)) = found {
            let token = Token {
                at: offset..next_offset,
                kind,
                line,
                text: word,
            };
            match kind {
                Kind::Open => open.push(token.clone()),
                Kind::Close => {
                    if !open.pop().is_some_and(|start| {
                        matches!(
                            (start.text.as_str(), token.text.as_str()),
                            ("[", "]") | ("{", "}") | ("(", ")")
                        )
                    }) {
                        return Err(token.unexpected());
                    }
                }
                Kind::Str | Kind::Word => {}
            }
            out.push(token);
        }
        offset = next_offset;
        line = line.saturating_add(read.iter().filter(|next| **next == '\n').count());
        rest = tail;
    }
    match open.pop() {
        Some(start) => Err(Error::at(
            start.line,
            &format!("has an unclosed {}", start.text),
        )),
        None => Ok(out),
    }
}

fn run(chars: &[char], wanted: impl Fn(char) -> bool) -> usize {
    chars.iter().take_while(|next| wanted(**next)).count()
}

const fn is_comparison(ch: char) -> bool {
    matches!(ch, '=' | '<' | '>' | '!')
}

const fn is_sign(ch: char) -> bool {
    is_comparison(ch) || matches!(ch, '&' | '|')
}

const fn is_word(ch: char) -> bool {
    !(ch.is_whitespace()
        || is_sign(ch)
        || matches!(ch, '"' | '[' | ']' | '{' | '}' | '(' | ')' | '#'))
}

fn string(chars: &[char]) -> Option<(String, usize)> {
    let quote: &[char] = if chars.starts_with(&['"', '"', '"']) {
        &['"', '"', '"']
    } else {
        &['"']
    };
    let mut value = String::new();
    let mut idx = quote.len();
    while let Some(rest) = chars.get(idx..).filter(|rest| !rest.is_empty()) {
        if rest.starts_with(quote) {
            return Some((value, idx.saturating_add(quote.len())));
        }
        let escaped = rest.starts_with(&['\\']);
        value.extend(rest.get(usize::from(escaped)));
        idx = idx.saturating_add(if escaped { 2 } else { 1 });
    }
    None
}

fn field<'token>(all: &'token [Token], key: &str) -> Result<Option<&'token [Token]>, Error> {
    let mut found = None;
    let mut rest = all;
    while let Some(first) = rest.first() {
        let (name, body) = field_start(rest).ok_or_else(|| first.unexpected())?;
        let (value, tail) = body
            .split_at_checked(field_end(body)?)
            .unwrap_or((body, &[]));
        if name == key {
            if value.is_empty() {
                return Err(Error::at(first.line, &format!("has no value for {key}")));
            }
            if found.replace(value).is_some() {
                return Err(Error::at(first.line, &format!("has a second {key} field")));
            }
        }
        rest = tail;
    }
    Ok(found)
}

fn field_start(rest: &[Token]) -> Option<(&str, &[Token])> {
    let (first, tail) = rest.split_first()?;
    if first.kind != Kind::Word || first.is_sign() || first.text == ":" {
        return None;
    }
    if let Some(name) = first.text.strip_suffix(':') {
        return Some((name, tail));
    }
    match *tail {
        [ref colon, ref body @ ..] if colon.is(Kind::Word, ":") => Some((&first.text, body)),
        [ref open, ..] if open.is(Kind::Open, "{") => Some((&first.text, tail)),
        [ref label, ref open, ..] if label.kind == Kind::Str && open.is(Kind::Open, "{") => {
            Some((&first.text, tail))
        }
        _ => None,
    }
}

fn field_end(body: &[Token]) -> Result<usize, Error> {
    let mut end = 0usize;
    let mut ended = false;
    while let Some((first, tail)) = body.get(end..).and_then(<[_]>::split_first) {
        let rest = body.get(end..).unwrap_or_default();
        let named =
            first.text.ends_with(':') || tail.first().is_some_and(|next| next.is(Kind::Word, ":"));
        if field_start(rest).is_some() && (named || end > 0) {
            break;
        }
        if ended && !first.is_sign() && !first.is(Kind::Open, "{") {
            return Err(first.unexpected());
        }
        ended = first.kind != Kind::Word;
        end = end.saturating_add(group(rest).len());
    }
    Ok(end)
}

fn group(rest: &[Token]) -> &[Token] {
    let mut depth = 0usize;
    let end = rest.iter().position(|token| {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Str | Kind::Word => {}
        }
        depth == 0
    });
    end.and_then(|last| rest.get(..=last)).unwrap_or(rest)
}

fn inside(group: &[Token]) -> &[Token] {
    group
        .split_first()
        .and_then(|(_, rest)| rest.split_last())
        .map_or(&[], |(_, inner)| inner)
}

fn entries(value: &[Token], manifest: bool) -> Result<Vec<Entry<'_>>, Error> {
    let mut out = Vec::new();
    let rest = match value.split_first() {
        Some((open, mut rest)) if open.is(Kind::Open, "[") => {
            while rest.first().is_some_and(|token| token.kind != Kind::Close) {
                rest = formula(rest, manifest, &mut out)?;
            }
            rest.get(1..).unwrap_or_default()
        }
        _ => formula(value, manifest, &mut out)?,
    };
    rest.first()
        .map_or(Ok(out), |token| Err(token.unexpected()))
}

fn formula<'token>(
    value: &'token [Token],
    manifest: bool,
    out: &mut Vec<Entry<'token>>,
) -> Result<&'token [Token], Error> {
    let mut rest = value;
    loop {
        let Some((first, tail)) = rest.split_first() else {
            return Ok(rest);
        };
        rest = if manifest && first.is(Kind::Open, "(") {
            let mut inner = formula(tail, manifest, out)?;
            while inner.first().is_some_and(|token| token.kind != Kind::Close) {
                inner = formula(inner, manifest, out)?;
            }
            closed(inner)?
        } else if first.kind == Kind::Str && !first.text.is_empty() {
            let (filter, after) = match tail.split_first() {
                Some((open, body)) if open.is(Kind::Open, "{") => {
                    let found = group(tail);
                    if found.len() > 2 {
                        let _after = closed(condition(body, manifest)?)?;
                    }
                    (inside(found), tail.get(found.len()..).unwrap_or_default())
                }
                _ => (Default::default(), tail),
            };
            out.push(Entry {
                filter,
                name: first,
            });
            after
        } else {
            return Err(first.unexpected());
        };
        match rest.split_first() {
            Some((joint, next)) if manifest && joint.is_joint() => {
                if next.is_empty() {
                    return Err(joint.unexpected());
                }
                rest = next;
            }
            _ => return Ok(rest),
        }
    }
}

fn closed(rest: &[Token]) -> Result<&[Token], Error> {
    match rest.split_first() {
        Some((token, _)) if token.kind != Kind::Close => Err(token.unexpected()),
        Some((_, tail)) => Ok(tail),
        None => Ok(rest),
    }
}

fn condition(value: &[Token], manifest: bool) -> Result<&[Token], Error> {
    let mut rest = term(value, manifest)?;
    while let Some((next, tail)) = rest.split_first() {
        rest = if next.is_joint() {
            term(tail, manifest)?
        } else if manifest && next.kind != Kind::Close {
            term(rest, manifest)?
        } else {
            break;
        };
    }
    Ok(rest)
}

fn term(value: &[Token], manifest: bool) -> Result<&[Token], Error> {
    let Some((first, tail)) = value.split_first() else {
        return Ok(value);
    };
    if first.is(Kind::Word, "!") || first.is(Kind::Word, "?") {
        return term(tail, manifest);
    }
    if first.is_comparison() {
        return operand(tail, manifest);
    }
    let rest = operand(value, manifest)?;
    match rest.split_first() {
        Some((sign, right)) if sign.is_comparison() => operand(right, manifest),
        _ => Ok(rest),
    }
}

fn operand(value: &[Token], manifest: bool) -> Result<&[Token], Error> {
    match value.split_first() {
        Some((open, tail)) if open.is(Kind::Open, "(") => closed(condition(tail, manifest)?),
        Some((token, tail))
            if token.kind == Kind::Str || (token.kind == Kind::Word && !token.is_sign()) =>
        {
            Ok(tail)
        }
        Some((token, _)) => Err(token.unexpected()),
        None => Ok(value),
    }
}

fn split<'filter>(filter: &'filter [Token], sign: &str) -> Vec<&'filter [Token]> {
    let mut depth = 0usize;
    filter
        .split(|token| {
            match token.kind {
                Kind::Open => depth = depth.saturating_add(1),
                Kind::Close => depth = depth.saturating_sub(1),
                Kind::Str | Kind::Word => {}
            }
            depth == 0 && token.is(Kind::Word, sign)
        })
        .collect()
}

fn is_group(filter: &[Token]) -> bool {
    filter
        .first()
        .is_some_and(|token| token.is(Kind::Open, "("))
        && group(filter).len() == filter.len()
}

fn needs(filter: &[Token], flags: &[&str]) -> bool {
    if is_group(filter) {
        return needs(inside(filter), flags);
    }
    let choices = split(filter, "|");
    if choices.len() > 1 {
        return choices.into_iter().all(|choice| needs(choice, flags));
    }
    let terms = split(filter, "&");
    if terms.len() > 1 {
        return terms.into_iter().any(|term| needs(term, flags));
    }
    matches!(filter, [flag] if flag.kind == Kind::Word && flags.contains(&flag.text.as_str()))
}

fn version(filter: &[Token]) -> Option<&str> {
    if is_group(filter) {
        return version(inside(filter));
    }
    if split(filter, "|").len() > 1 {
        return None;
    }
    let terms = split(filter, "&");
    if terms.len() > 1 {
        let mut versions = terms.into_iter().filter_map(version);
        let first = versions.next()?;
        return versions.all(|other| other == first).then_some(first);
    }
    match *filter {
        [ref sign, ref found]
            if sign.is(Kind::Word, "=") && found.kind == Kind::Str && !found.text.is_empty() =>
        {
            Some(&found.text)
        }
        _ => None,
    }
}

fn admits(filter: &[Token], found: &str) -> Option<bool> {
    if is_group(filter) {
        return admits(inside(filter), found);
    }
    for (sign, decisive) in [("|", true), ("&", false)] {
        let parts = split(filter, sign);
        if parts.len() > 1 {
            return combined(parts.into_iter().map(|part| admits(part, found)), decisive);
        }
    }
    match *filter {
        [ref not, ref rest @ ..] if not.is(Kind::Word, "!") => {
            admits(rest, found).map(|is_allowed| !is_allowed)
        }
        [ref sign, ref bound, ref rest @ ..] if sign.is_comparison() => {
            let own = compared(sign, bound, found);
            if rest.is_empty() {
                own
            } else {
                combined([own, admits(rest, found)].into_iter(), false)
            }
        }
        _ => None,
    }
}

fn combined(mut parts: impl Iterator<Item = Option<bool>>, decisive: bool) -> Option<bool> {
    parts
        .try_fold(Some(!decisive), |all, part| {
            if part == Some(decisive) {
                Err(part)
            } else {
                Ok(all.and(part))
            }
        })
        .unwrap_or_else(|decided| decided)
}

fn compared(sign: &Token, bound: &Token, found: &str) -> Option<bool> {
    if bound.kind != Kind::Str || bound.text.contains("%{") {
        return None;
    }
    let order = OpamVersion::new(found).cmp(&OpamVersion::new(&bound.text));
    match sign.text.as_str() {
        "=" => Some(order.is_eq()),
        "!=" => Some(order.is_ne()),
        "<" => Some(order.is_lt()),
        "<=" => Some(order.is_le()),
        ">" => Some(order.is_gt()),
        ">=" => Some(order.is_ge()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    type Expected<'text> = Result<&'text [(&'text str, &'text str, bool)], &'text str>;

    const PINS: &[(&str, &str, Expected<'_>)] = &[
        (
            "plain pins, and a trailing filter",
            "\u{feff}depends: [\n  \"fmt\" {= \"0.9.0\"}\n  \"astring\" {post & = \"0.8.5\"}\n  \"zarith\" {= \"1.13\" & os != \"win32\"}\n]\n",
            Ok(&[
                ("astring", "0.8.5", false),
                ("fmt", "0.9.0", false),
                ("zarith", "1.13", false),
            ]),
        ),
        (
            "a dependency for development only",
            "depends: [\"a\" {with-test & = \"1\"} \"b\" {= \"2\" & (with-doc | with-dev-setup)} \"c\" {= \"3\" & (with-test | os = \"linux\")}]\n",
            Ok(&[("a", "1", false), ("b", "2", true), ("c", "3", false)]),
        ),
        (
            "comments",
            "# depends: [\"no\" {= \"1\"}]\n(* depends: [\"no\" {= \"1\"}] *)\ndepends: [\n  # \"no\" {= \"1\"}\n  (* \"no\" {= \"1\"} *)\n  \"fmt\" {= \"0.9.0\"}\n]\n",
            Ok(&[("fmt", "0.9.0", false)]),
        ),
        (
            "field names and signs inside strings",
            "synopsis: \"depends: [ \\\"no\\\" # 1\"\ndescription: \"\"\"\nTitle \"x\"\n=======\ndepends: [\"no\" {= \"1\"}]\"\"\"\ndepends: [\n  \"fmt\" {= \"0.9.0#1\"}\n]\n",
            Ok(&[("fmt", "0.9.0#1", false)]),
        ),
        (
            "a comparison of a variable is not the version",
            "depends: [\"lwt\" {os = \"linux\" & = \"5.7.0\"}]\n",
            Ok(&[("lwt", "5.7.0", false)]),
        ),
        (
            "no spaces, no brackets, and a space before the colon",
            "depends :\"fmt\"{with-doc&=\"0.9.0\"}\n",
            Ok(&[("fmt", "0.9.0", true)]),
        ),
        (
            "one package pinned twice at one version",
            "depends: [\"fmt\" {= \"1\" & with-test} \"fmt\" {= \"1\"}]\n",
            Ok(&[("fmt", "1", false)]),
        ),
        (
            "one package pinned at two versions",
            "depends: [\"fmt\" {= \"1\"} \"fmt\" {= \"2\"}]\n",
            Err("pins fmt at both 1 and 2 on line 1"),
        ),
        (
            "no filter",
            "depends: [\"fmt\"]\n",
            Err("has no = version for fmt on line 1"),
        ),
        (
            "a range",
            "depends: [\"fmt\" {>= \"1\"}]\n",
            Err("has no = version for fmt on line 1"),
        ),
        (
            "a choice of versions",
            "depends: [\"fmt\" {= \"1\" | = \"2\"}]\n",
            Err("has no = version for fmt on line 1"),
        ),
        (
            "two versions at once",
            "depends: [\"fmt\" {= \"1\" & = \"2\"}]\n",
            Err("has no = version for fmt on line 1"),
        ),
        (
            "no list",
            "opam-version: \"2.0\"\n",
            Err("has no depends field"),
        ),
        (
            "a list cut short",
            "depends: [\"fmt\" {= \"1\"}\n",
            Err("has an unclosed [ on line 1"),
        ),
        (
            "a string cut short",
            "depends: [\"fmt\" {= \"1\"}]\nsynopsis: \"a\n",
            Err("has an unterminated string on line 2"),
        ),
        (
            "a comment cut short",
            "depends: [\"fmt\" {= \"1\"}]\n(* a\n",
            Err("has an unterminated comment on line 2"),
        ),
        (
            "a closing bracket of the wrong type",
            "depends: [\n  \"a\" {= \"1\"}} \"b\" {= \"2\"}]\n",
            Err("has an unexpected } on line 2"),
        ),
        (
            "a second package without brackets",
            "depends: \"a\" {= \"1\"}\n\"b\" {= \"2\"}\n",
            Err("has an unexpected \"b\" on line 2"),
        ),
        (
            "a field without a value",
            "name: \"a\"\ndepends:\nbuild: [\"dune\"]\n",
            Err("has no value for depends on line 2"),
        ),
        (
            "a second filter",
            "depends: [\n  \"a\" {= \"1\"} {= \"2\"}\n]\n",
            Err("has an unexpected { on line 2"),
        ),
        (
            "a value after the list",
            "depends: [\"a\" {= \"1\"}]\n[\"b\" {= \"2\"}]\n",
            Err("has an unexpected [ on line 2"),
        ),
        (
            "a value after another field",
            "depends: [\"a\" {= \"1\"}]\nbuild: [\"dune\"]\n\"b\" {= \"2\"}\n",
            Err("has an unexpected \"b\" on line 3"),
        ),
        (
            "a value before the first field",
            "\"b\" {= \"2\"}\ndepends: [\"a\" {= \"1\"}]\n",
            Err("has an unexpected \"b\" on line 1"),
        ),
        (
            "a second list",
            "depends: [\"a\" {= \"1\"}]\ndepends: [\"b\" {= \"2\"}]\n",
            Err("has a second depends field on line 2"),
        ),
        (
            "a word in the list",
            "depends: [\"a\" {= \"1\"}\n  b {= \"2\"}]\n",
            Err("has an unexpected b on line 2"),
        ),
        (
            "a list in the list",
            "depends: [\n  [\"a\" {= \"1\"}]\n]\n",
            Err("has an unexpected [ on line 2"),
        ),
        (
            "a filter without a package",
            "depends: [\n  {= \"1\"}\n]\n",
            Err("has an unexpected { on line 2"),
        ),
        (
            "a choice of packages",
            "depends: [\"a\" {= \"1\"}\n  | \"b\" {= \"2\"}]\n",
            Err("has an unexpected | on line 2"),
        ),
        (
            "a filter with a stray value",
            "depends: [\n  \"a\" {= \"1\" & build \"2\"}\n]\n",
            Err("has an unexpected \"2\" on line 2"),
        ),
        (
            "two constraints without a sign between them",
            "depends: [\n  \"a\" {= \"1\" < \"2\"}\n]\n",
            Err("has an unexpected < on line 2"),
        ),
        (
            "a filter with a missing term",
            "depends: [\n  \"a\" {= \"1\" &}\n]\n",
            Err("has an unexpected } on line 2"),
        ),
        (
            "an empty version",
            "depends: [\n  \"a\" {= \"\"}\n]\n",
            Err("has no = version for a on line 2"),
        ),
        (
            "a merge conflict",
            "depends: [\n=======\n  \"fmt\" {= \"1\"}\n]\n",
            Err("has a merge conflict marker on line 2; resolve the conflict first"),
        ),
    ];

    #[test]
    fn a_locked_file_gives_its_pins_or_says_why_not() {
        for &(case, text, expected) in PINS {
            for source in [text.to_owned(), text.replace('\n', "\r\n")] {
                let found = pins(&source).map_err(|error| error.to_string());
                let found: Result<Vec<_>, _> = found
                    .as_ref()
                    .map(|read| {
                        read.iter()
                            .map(|(name, pin)| (name.as_str(), pin.version.as_str(), pin.tooling))
                            .collect()
                    })
                    .map_err(String::as_str);
                assert_eq!(found, expected.map(<[_]>::to_vec), "{case}");
            }
        }
    }

    #[test]
    fn a_pin_depends_entry_names_the_origin_of_its_package() {
        let depends = "depends: [\n  \"a\" {= \"1.2\"}\n  \"b\" {= \"2\"}\n]\n";
        for (origins, expected) in [
            ("", Ok(None)),
            ("pin-depends: []\n", Ok(None)),
            (
                "pin-depends: [\n  [\"a.1.2\" \"git+https://example.com/a#0123\"]\n  [\"c.1\" \"https://example.com/c.tgz\"]\n]\n",
                Ok(Some("git+https://example.com/a#0123")),
            ),
            ("pin-depends: [\"a.1.2\" \"../a\"]\n", Ok(Some("../a"))),
            (
                "pin-depends: [\n  [\"a.1.2\"]\n]\n",
                Err("has an unexpected ] on line 6"),
            ),
            (
                "pin-depends: [\n  [\"a.1.2\" name]\n]\n",
                Err("has an unexpected name on line 6"),
            ),
        ] {
            let read = pins(&format!("{depends}{origins}")).map_err(|error| error.to_string());
            let found = read
                .as_ref()
                .map(|found| found.get("a").and_then(|pin| pin.origin.as_deref()))
                .map_err(String::as_str);
            assert_eq!(found, expected, "{origins}");
            assert!(read.iter().all(|pinned| pinned["b"].origin.is_none()));
        }
    }

    #[test]
    fn every_locked_file_in_the_repository_is_read() {
        let path = env::var("OPAM_LOCKED").expect("OPAM_LOCKED");
        let found = pins(&fs::read_to_string(path).expect("lock")).expect("pins");
        let read: Vec<_> = found
            .iter()
            .map(|(name, pin)| (name.as_str(), pin.version.as_str(), pin.tooling))
            .collect();
        assert_eq!(
            read,
            [
                ("astring", "0.8.5", false),
                ("either", "1.0.0", false),
                ("ocaml", "5.5.2", false)
            ]
        );
        let fuzz = env::var("OPAM_LOCKED_FUZZ").expect("OPAM_LOCKED_FUZZ");
        let names = pins(&fs::read_to_string(fuzz).expect("lock")).expect("pins");
        assert_eq!(
            names.into_keys().collect::<Vec<_>>(),
            ["afl-persistent", "cmdliner", "crowbar", "ocaml"]
        );
    }

    #[test]
    fn a_manifest_formula_is_read_whole_or_refused() {
        for (text, expected) in [
            ("depends: \"a\" & \"b\"\n", Ok(vec!["a", "b"])),
            (
                "setenv: PATH += \"x\"\ndepends: [\"a\" {!(os = \"x\") & >= version} \"b\" {}]\nurl { src: \"x\" }\n",
                Ok(vec!["a", "b"]),
            ),
            (
                "depends: [\"a\" {>= \"1\" < \"2\"} | (\"b\" \"c\")]\n",
                Ok(vec!["a", "b", "c"]),
            ),
            ("depends: [\"a\" |]\n", Err("has an unexpected ] on line 1")),
            ("depends: \"a\" |\n", Err("has an unexpected | on line 1")),
            ("depends: [()]\n", Err("has an unexpected ) on line 1")),
        ] {
            let found = dependencies(text, "depends")
                .map(|items| items.into_iter().map(|item| item.name).collect::<Vec<_>>())
                .map_err(|error| error.to_string());
            assert_eq!(
                found,
                expected
                    .map(|names| names.into_iter().map(str::to_owned).collect())
                    .map_err(str::to_owned),
                "{text}"
            );
        }
    }

    #[test]
    fn a_condition_refuses_only_a_version_that_it_excludes() {
        for (condition, allowed, refused) in [
            ("", "1", None),
            (">= \"1.2\" & < \"2\"", "1.10", Some("2.0")),
            (">= \"1.2\" < \"2\"", "1.2", Some("1.1")),
            ("= \"1\" | > \"2\" & <= \"3\"", "3", Some("2")),
            ("(= \"1\" | = \"2\") & != \"2\"", "1", Some("2")),
            ("!(>= \"2\")", "1", Some("2")),
            ("with-test & >= \"2\"", "2", Some("1")),
            ("os = \"linux\" | >= \"2\"", "1", None),
            ("= version", "1", None),
            ("= \"%{version}%\"", "1", None),
            ("os-version >= \"2\"", "1", None),
        ] {
            assert_eq!(allows(condition, allowed), Ok(true), "{condition}");
            if let Some(refused) = refused {
                assert_eq!(allows(condition, refused), Ok(false), "{condition}");
            }
        }
    }

    #[test]
    fn a_merge_conflict_has_its_line() {
        let error = pins("depends: [\n<<<<<<< HEAD\n]\n").expect_err("conflict");
        assert_eq!(error.line(), Some(2));
    }

    #[test]
    fn a_manifest_lists_its_dependencies_with_their_filters() {
        let text = "depends: [\n  \"ocaml\" {>= \"4.08\"}\n  (\"a\" {with-test} | \"b\")\n]\ndepopts: \"c\" {with-doc|with-test}\n";
        let read = |key: &str| -> Vec<_> {
            dependencies(text, key)
                .expect(key)
                .into_iter()
                .map(|item| (item.name, item.filter, item.dev))
                .collect()
        };
        let entry = |name: &str, filter: &str, dev| (name.to_owned(), filter.to_owned(), dev);
        assert_eq!(
            read("depends"),
            [
                entry("ocaml", ">= \"4.08\"", false),
                entry("a", "with-test", true),
                entry("b", "", false)
            ]
        );
        assert_eq!(read("depopts"), [entry("c", "with-doc | with-test", true)]);
        assert_eq!(read("conflicts"), []);
    }

    #[test]
    fn a_source_is_read_or_says_why_not() {
        let source_of = |checksum: Checksum| {
            Ok(Some(Source {
                checksum,
                src: "https://x.test/a.tbz".to_owned(),
            }))
        };
        for (text, expected) in [
            (
                "# \"quotes\"\nurl {\n  src:\n    \"https://x.test/a.tbz\"\n  checksum: [\n    \"sha512=00\"\n    \"sha256=11\"\n  ]\n}\n",
                source_of(Checksum::Sha256("11".to_owned())),
            ),
            (
                "url { src: \"https://x.test/a.tbz\" checksum: \"sha512=00\" }",
                source_of(Checksum::Sha512("00".to_owned())),
            ),
            ("name: \"a\"", Ok(None)),
            (
                "url { src: \"http://x.test/a.tbz\" checksum: \"sha256=11\" }",
                source_of(Checksum::Sha256("11".to_owned())),
            ),
            (
                "url { src: \"https://x.test/a.tbz\" checksum: \"md5=22\" }",
                Err(Error::new(
                    "has no sha256 or sha512 for https://x.test/a.tbz",
                )),
            ),
            ("url { }", Err(Error::new("has a url section without src"))),
            (
                "url { src: \"https://x.test/a.tbz\"",
                Err(Error::at(1, "has an unclosed {")),
            ),
            (
                "url { src: \"git+https://x.test/a.git\" }",
                Err(Error::new(
                    "has the source git+https://x.test/a.git, which is not an https address",
                )),
            ),
        ] {
            assert_eq!(source(text), expected, "{text}");
        }
    }

    #[test]
    fn the_compiler_and_its_virtual_packages_are_the_toolchain() {
        for (name, expected) in [
            ("base-unix", true),
            ("dune", true),
            ("ocaml", true),
            ("ocaml-compiler", true),
            ("ocaml-options-only-flambda", true),
            ("base", false),
            ("dune-configurator", false),
            ("ocaml-version", false),
        ] {
            assert_eq!(is_toolchain(name), expected, "{name}");
        }
    }
}
