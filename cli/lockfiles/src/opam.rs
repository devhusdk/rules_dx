use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;

use dx_conflict::is_conflict_marker;

use crate::Error;

const DEV_FLAGS: [&str; 4] = ["dev", "with-dev-setup", "with-doc", "with-test"];

pub const LOCKED_SUFFIX: &str = ".opam.locked";

const TOOLCHAIN_PACKAGES: [&str; 6] = [
    "dune",
    "ocaml",
    "ocaml-base-compiler",
    "ocaml-config",
    "ocaml-system",
    "ocaml-variants",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    pub dev: bool,
    pub filter: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub dev: bool,
    pub version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub sha256: Option<String>,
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
    kind: Kind,
    text: String,
}

impl Token {
    const fn new(kind: Kind, text: String) -> Self {
        Self { kind, text }
    }

    fn is(&self, kind: Kind, text: &str) -> bool {
        self.kind == kind && self.text == text
    }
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
    let list =
        field(&tokens(text)?, "depends")?.ok_or_else(|| Error::new("has no depends field"))?;
    let mut out = BTreeMap::new();
    for (name, filter) in entries(&list)? {
        let version = version(&filter)
            .ok_or_else(|| Error::new(format!("has no = version for {name}")))?
            .to_owned();
        let dev = is_dev(&filter);
        match out.entry(name) {
            Entry::Vacant(slot) => {
                let _pin = slot.insert(Pin { dev, version });
            }
            Entry::Occupied(slot) if slot.get().version != version => {
                return Err(Error::new(format!(
                    "pins {} at both {} and {version}",
                    slot.key(),
                    slot.get().version
                )));
            }
            Entry::Occupied(mut slot) => slot.get_mut().dev &= dev,
        }
    }
    Ok(out)
}

#[inline]
pub fn dependencies(text: &str, key: &str) -> Result<Vec<Dependency>, Error> {
    let Some(list) = field(&tokens(text)?, key)? else {
        return Ok(Vec::new());
    };
    Ok(entries(&list)?
        .into_iter()
        .map(|(name, filter)| Dependency {
            dev: is_dev(&filter),
            filter: render(&filter),
            name,
        })
        .collect())
}

#[inline]
pub fn source(text: &str) -> Result<Source, Error> {
    let section = field(&tokens(text)?, "url")?.ok_or_else(|| Error::new("has no url section"))?;
    let body = inside(&section);
    let src = field(body, "src")?
        .and_then(|found| {
            found
                .first()
                .filter(|token| token.kind == Kind::Str)
                .map(|token| token.text.clone())
        })
        .ok_or_else(|| Error::new("has a url section without src"))?;
    if !src.starts_with("https://") {
        return Err(Error::new(format!(
            "has the source {src}, which is not https"
        )));
    }
    let sha256 = field(body, "checksum")?
        .unwrap_or_default()
        .iter()
        .filter(|token| token.kind == Kind::Str)
        .find_map(|token| token.text.strip_prefix("sha256=").map(str::to_owned));
    Ok(Source { sha256, src })
}

fn tokens(source: &str) -> Result<Vec<Token>, Error> {
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut idx = 0usize;
    while let Some(&ch) = chars.get(idx) {
        let rest = chars.get(idx..).unwrap_or_default();
        if ch.is_whitespace() {
            idx = idx.saturating_add(1);
        } else if ch == '#' {
            idx = idx.saturating_add(run(rest, |next| next != '\n'));
        } else if rest.starts_with(&['(', '*']) {
            let end = rest
                .windows(2)
                .skip(2)
                .position(|pair| pair == ['*', ')'])
                .ok_or_else(|| Error::new("has an unterminated comment"))?;
            idx = idx.saturating_add(end).saturating_add(4);
        } else if ch == '"' {
            let (value, length) = string(rest)?;
            out.push(Token::new(Kind::Str, value));
            idx = idx.saturating_add(length);
        } else if matches!(ch, '[' | '{' | '(') {
            out.push(Token::new(Kind::Open, ch.to_string()));
            idx = idx.saturating_add(1);
        } else if matches!(ch, ']' | '}' | ')') {
            out.push(Token::new(Kind::Close, ch.to_string()));
            idx = idx.saturating_add(1);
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
                let line = chars
                    .iter()
                    .take(idx)
                    .filter(|before| **before == '\n')
                    .count()
                    .saturating_add(1);
                return Err(Error {
                    line: Some(line),
                    message: format!(
                        "has a merge conflict marker on line {line}; resolve the conflict first"
                    ),
                });
            }
            out.push(Token::new(Kind::Word, word));
            idx = idx.saturating_add(length);
        }
    }
    Ok(out)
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

fn string(chars: &[char]) -> Result<(String, usize), Error> {
    let quote: &[char] = if chars.starts_with(&['"', '"', '"']) {
        &['"', '"', '"']
    } else {
        &['"']
    };
    let mut value = String::new();
    let mut idx = quote.len();
    while let Some(rest) = chars.get(idx..).filter(|rest| !rest.is_empty()) {
        if rest.starts_with(quote) {
            return Ok((value, idx.saturating_add(quote.len())));
        }
        let escaped = rest.starts_with(&['\\']);
        value.extend(rest.get(usize::from(escaped)));
        idx = idx.saturating_add(if escaped { 2 } else { 1 });
    }
    Err(Error::new("has an unterminated string"))
}

fn field(all: &[Token], key: &str) -> Result<Option<Vec<Token>>, Error> {
    let mut depth = 0usize;
    let wanted = format!("{key}:");
    for (idx, token) in all.iter().enumerate() {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Word if depth == 0 && (token.text == wanted || token.text == key) => {
                let rest = all.get(idx.saturating_add(1)..).unwrap_or_default();
                let start = usize::from(rest.first().is_some_and(|next| next.is(Kind::Word, ":")));
                return value(rest.get(start..).unwrap_or_default())
                    .map(|found| Some(found.to_vec()))
                    .ok_or_else(|| Error::new(format!("has an unterminated {key} field")));
            }
            Kind::Str | Kind::Word => {}
        }
    }
    Ok(None)
}

fn value(rest: &[Token]) -> Option<&[Token]> {
    let mut depth = 0usize;
    for (idx, token) in rest.iter().enumerate() {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Str | Kind::Word => {}
        }
        let end = idx.saturating_add(1);
        let filtered =
            token.kind == Kind::Str && rest.get(end).is_some_and(|next| next.is(Kind::Open, "{"));
        if depth == 0 && !filtered {
            return rest.get(..end);
        }
    }
    None
}

fn inside(group: &[Token]) -> &[Token] {
    group
        .split_first()
        .and_then(|(_, rest)| rest.split_last())
        .map_or(&[], |(_, inner)| inner)
}

fn entries(list: &[Token]) -> Result<Vec<(String, Vec<Token>)>, Error> {
    let bracketed = list.first().is_some_and(|token| token.is(Kind::Open, "["));
    let mut rest = if bracketed { inside(list) } else { list };
    let mut out: Vec<(String, Vec<Token>)> = Vec::new();
    while let Some(token) = rest.first() {
        let mut length = 1usize;
        if token.kind == Kind::Str {
            out.push((token.text.clone(), Vec::new()));
        } else if token.is(Kind::Open, "{") {
            let group =
                value(rest).ok_or_else(|| Error::new("has an unterminated dependency filter"))?;
            if let Some(last) = out.last_mut() {
                last.1 = inside(group).to_vec();
            }
            length = group.len();
        }
        rest = rest.get(length..).unwrap_or_default();
    }
    Ok(out)
}

fn render(tokens: &[Token]) -> String {
    tokens
        .iter()
        .map(|token| match token.kind {
            Kind::Str => format!("\"{}\"", token.text),
            Kind::Close | Kind::Open | Kind::Word => token.text.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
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
        && value(filter).is_some_and(|group| group.len() == filter.len())
}

fn is_dev(filter: &[Token]) -> bool {
    if is_group(filter) {
        return is_dev(inside(filter));
    }
    let choices = split(filter, "|");
    if choices.len() > 1 {
        return choices.into_iter().all(is_dev);
    }
    let terms = split(filter, "&");
    if terms.len() > 1 {
        return terms.into_iter().any(is_dev);
    }
    matches!(filter, [flag] if flag.kind == Kind::Word && DEV_FLAGS.contains(&flag.text.as_str()))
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
        [ref sign, ref found] if sign.is(Kind::Word, "=") && found.kind == Kind::Str => {
            Some(&found.text)
        }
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
            Ok(&[("a", "1", true), ("b", "2", true), ("c", "3", false)]),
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
            "depends :\"fmt\"{with-test&=\"0.9.0\"}\n",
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
            Err("pins fmt at both 1 and 2"),
        ),
        (
            "no filter",
            "depends: [\"fmt\"]\n",
            Err("has no = version for fmt"),
        ),
        (
            "a range",
            "depends: [\"fmt\" {>= \"1\"}]\n",
            Err("has no = version for fmt"),
        ),
        (
            "a choice of versions",
            "depends: [\"fmt\" {= \"1\" | = \"2\"}]\n",
            Err("has no = version for fmt"),
        ),
        (
            "two versions at once",
            "depends: [\"fmt\" {= \"1\" & = \"2\"}]\n",
            Err("has no = version for fmt"),
        ),
        (
            "no list",
            "opam-version: \"2.0\"\n",
            Err("has no depends field"),
        ),
        (
            "a list cut short",
            "depends: [\"fmt\" {= \"1\"}\n",
            Err("has an unterminated depends field"),
        ),
        (
            "a string cut short",
            "depends: [\"fmt\" {= \"1\"}]\nsynopsis: \"a\n",
            Err("has an unterminated string"),
        ),
        (
            "a comment cut short",
            "depends: [\"fmt\" {= \"1\"}]\n(* a\n",
            Err("has an unterminated comment"),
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
                            .map(|(name, pin)| (name.as_str(), pin.version.as_str(), pin.dev))
                            .collect()
                    })
                    .map_err(String::as_str);
                assert_eq!(found, expected.map(<[_]>::to_vec), "{case}");
            }
        }
    }

    #[test]
    fn a_locked_file_in_the_repository_is_read() {
        let path = env::var("OPAM_LOCKED").expect("OPAM_LOCKED");
        let found = pins(&fs::read_to_string(path).expect("lock")).expect("pins");
        let read: Vec<_> = found
            .iter()
            .map(|(name, pin)| (name.as_str(), pin.version.as_str(), pin.dev))
            .collect();
        assert_eq!(
            read,
            [
                ("astring", "0.8.5", false),
                ("either", "1.0.0", false),
                ("ocaml", "5.5.2", false)
            ]
        );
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
        let source_of = |sha256: Option<&str>| {
            Ok(Source {
                sha256: sha256.map(str::to_owned),
                src: "https://x.test/a.tbz".to_owned(),
            })
        };
        for (text, expected) in [
            (
                "# \"quotes\"\nurl {\n  src:\n    \"https://x.test/a.tbz\"\n  checksum: [\n    \"sha512=00\"\n    \"sha256=11\"\n  ]\n}\n",
                source_of(Some("11")),
            ),
            (
                "url { src: \"https://x.test/a.tbz\" checksum: \"sha512=00\" }",
                source_of(None),
            ),
            ("name: \"a\"", Err(Error::new("has no url section"))),
            ("url { }", Err(Error::new("has a url section without src"))),
            (
                "url { src: \"https://x.test/a.tbz\"",
                Err(Error::new("has an unterminated url field")),
            ),
            (
                "url { src: \"http://x.test/a.tbz\" }",
                Err(Error::new(
                    "has the source http://x.test/a.tbz, which is not https",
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
            ("ocaml-options-only-flambda", true),
            ("base", false),
            ("dune-configurator", false),
            ("ocaml-version", false),
        ] {
            assert_eq!(is_toolchain(name), expected, "{name}");
        }
    }
}
