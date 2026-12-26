extern crate alloc;

use alloc::collections::BTreeMap;
use dx_families::Hub;
use dx_lock::{Archive, Error, Lock, Package, Resolution, Resolver, Scratch, Spec};
use std::fs;

const HEX_REPO: &str = "https://repo.hex.pm/tarballs/";

const REBAR_LOCK: &str = "rebar.lock";

#[derive(Clone, Debug, Eq, PartialEq)]
enum Term {
    Atom(String),
    List(Vec<Self>),
    Map(Vec<(Self, Self)>),
    Text(String),
    Tuple(Vec<Self>),
}

impl Term {
    fn items(&self) -> Option<&[Self]> {
        match *self {
            Self::Tuple(ref items) | Self::List(ref items) => Some(items),
            Self::Text(_) | Self::Atom(_) | Self::Map(_) => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match *self {
            Self::Text(ref text) | Self::Atom(ref text) => Some(text),
            Self::Tuple(_) | Self::List(_) | Self::Map(_) => None,
        }
    }
}

struct Parser<'src> {
    comment: u8,
    pos: usize,
    text: &'src [u8],
}

impl Parser<'_> {
    const fn advance(&mut self, count: usize) {
        self.pos = self.pos.saturating_add(count);
    }

    fn eat(&mut self, token: &str) -> bool {
        self.skip();
        if self.rest().starts_with(token.as_bytes()) {
            self.advance(token.len());
            true
        } else {
            false
        }
    }

    fn fail<T>(&self, message: &str) -> Result<T, Error> {
        Err(Error::new(format!("{message} at byte {}", self.pos)))
    }

    fn keyword(&mut self) -> Option<String> {
        self.skip();
        let start = self.pos;
        let found = match self.peek() {
            Some(b'"') => self.quoted(b'"').ok(),
            Some(byte) if is_word(byte) => Some(self.word()),
            _ => None,
        };
        if let Some(name) = found
            && self.rest().starts_with(b":")
            && !self.rest().starts_with(b"::")
            && self
                .text
                .get(self.pos.saturating_add(1))
                .is_none_or(u8::is_ascii_whitespace)
        {
            self.advance(1);
            return Some(name);
        }
        self.pos = start;
        None
    }

    fn map(&mut self) -> Result<Vec<(Term, Term)>, Error> {
        let mut entries = Vec::new();
        loop {
            if self.eat("}") {
                return Ok(entries);
            }
            let entry = if let Some(key) = self.keyword() {
                (Term::Atom(key), self.term()?)
            } else {
                let key = self.term()?;
                if !self.eat("=>") {
                    return self.fail("expected =>");
                }
                (key, self.term()?)
            };
            entries.push(entry);
            if !self.eat(",") && !self.rest().starts_with(b"}") {
                self.skip();
                if !self.rest().starts_with(b"}") {
                    return self.fail("expected , or }");
                }
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn quoted(&mut self, quote: u8) -> Result<String, Error> {
        self.advance(1);
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => return self.fail("unterminated string"),
                Some(byte) if byte == quote => {
                    self.advance(1);
                    break;
                }
                Some(b'\\') => {
                    let Some(&next) = self.text.get(self.pos.saturating_add(1)) else {
                        return self.fail("unterminated string");
                    };
                    out.push(next);
                    self.advance(2);
                }
                Some(byte) => {
                    out.push(byte);
                    self.advance(1);
                }
            }
        }
        String::from_utf8(out).map_err(|error| Error::new(error.to_string()))
    }

    fn rest(&self) -> &[u8] {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn sequence(&mut self, close: &str, keywords: bool) -> Result<Vec<Term>, Error> {
        let mut items = Vec::new();
        if self.eat(close) {
            return Ok(items);
        }
        loop {
            let item = match keywords.then(|| self.keyword()).flatten() {
                Some(key) => Term::Tuple(vec![Term::Atom(key), self.term()?]),
                None => self.term()?,
            };
            items.push(item);
            if self.eat(close) {
                return Ok(items);
            }
            if !self.eat(",") {
                return self.fail(&format!("expected , or {close}"));
            }
            if self.eat(close) {
                return Ok(items);
            }
        }
    }

    fn skip(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == self.comment {
                while self.peek().is_some_and(|next| next != b'\n') {
                    self.advance(1);
                }
            } else if byte.is_ascii_whitespace() {
                self.advance(1);
            } else {
                break;
            }
        }
    }

    fn term(&mut self) -> Result<Term, Error> {
        self.skip();
        if self.eat("%{") {
            return Ok(Term::Map(self.map()?));
        }
        if self.eat("<<") {
            self.skip();
            let text = if self.peek() == Some(b'"') {
                self.quoted(b'"')?
            } else {
                String::new()
            };
            if !self.eat(">>") {
                return self.fail("expected >>");
            }
            return Ok(Term::Text(text));
        }
        match self.peek() {
            Some(b'{') => {
                self.advance(1);
                Ok(Term::Tuple(self.sequence("}", false)?))
            }
            Some(b'[') => {
                self.advance(1);
                Ok(Term::List(self.sequence("]", true)?))
            }
            Some(b'"') => Ok(Term::Text(self.quoted(b'"')?)),
            Some(b'\'') => Ok(Term::Atom(self.quoted(b'\'')?)),
            Some(b':') => {
                self.advance(1);
                if self.peek() == Some(b'"') {
                    Ok(Term::Atom(self.quoted(b'"')?))
                } else {
                    Ok(Term::Atom(self.word()))
                }
            }
            Some(byte) if is_word(byte) => Ok(Term::Atom(self.word())),
            Some(_) => self.fail("unexpected character"),
            None => self.fail("unexpected end"),
        }
    }

    fn word(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(is_word) {
            self.advance(1);
        }
        String::from_utf8_lossy(self.text.get(start..self.pos).unwrap_or_default()).into_owned()
    }
}

#[derive(Debug)]
pub struct Hex {
    mix: String,
}

impl Hex {
    #[inline]
    #[must_use]
    pub fn new(spec: &Spec) -> Self {
        Self {
            mix: spec.state.first().cloned().unwrap_or_default(),
        }
    }

    #[inline]
    #[must_use]
    pub fn spec(hub: &Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone(), "rebar.config".to_owned()],
            state: hub
                .state
                .iter()
                .cloned()
                .chain([REBAR_LOCK.to_owned()])
                .collect(),
        }
    }
}

impl Resolver for Hex {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let read = |name: &str| fs::read_to_string(scratch.set().join(name)).ok();
        let mix = &self.mix;
        let packages = if let Some(text) = read(mix) {
            mix_entries(&text)
                .and_then(|entries| mix_packages(&entries))
                .map_err(|error| Error::new(format!("{mix}: {error}")))?
        } else if let Some(text) = read(REBAR_LOCK) {
            rebar_packages(&text).map_err(|error| Error::new(format!("{REBAR_LOCK}: {error}")))?
        } else {
            return Err(Error::new(format!(
                "the set has no {mix} or {REBAR_LOCK}; run mix deps.get or rebar3 lock first"
            )));
        };
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

#[inline]
#[must_use]
pub fn unsupported_mix_entry(mix_lock: &str) -> Option<String> {
    let entries = mix_entries(mix_lock).ok()?;
    mix_packages(&entries).err().map(|error| error.to_string())
}

const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'@' | b'-' | b'+')
}

fn mix_dependency(dep: &Term) -> Option<String> {
    let items = dep.items()?;
    let options = items.get(2).and_then(Term::items).unwrap_or_default();
    if option(options, "optional").and_then(Term::text) == Some("true") {
        return None;
    }
    option(options, "hex")
        .or_else(|| items.first())
        .and_then(Term::text)
        .map(str::to_owned)
}

fn mix_entries(text: &str) -> Result<Vec<(Term, Term)>, Error> {
    match parse_elixir(text)? {
        Term::Map(entries) => Ok(entries),
        Term::Atom(_) | Term::List(_) | Term::Text(_) | Term::Tuple(_) => {
            Err(Error::new("the lock must hold one map"))
        }
    }
}

fn mix_packages(entries: &[(Term, Term)]) -> Result<Vec<Package>, Error> {
    let mut packages = Vec::new();
    for pair in entries {
        let (key, entry) = (&pair.0, &pair.1);
        let name = key.text().unwrap_or_default();
        let items = entry.items().unwrap_or_default();
        let kind = items.first().and_then(Term::text).unwrap_or_default();
        if kind != "hex" {
            return Err(Error::new(format!(
                "entry {name} is a {kind} dependency; only hex entries are supported"
            )));
        }
        let field = |index: usize| items.get(index).and_then(Term::text);
        if items.len() < 8 || field(6) != Some("hexpm") {
            return Err(Error::new(format!(
                "entry {name} is not from the hexpm repository"
            )));
        }
        let deps = items
            .get(5)
            .and_then(|term| term.items())
            .unwrap_or_default()
            .iter()
            .filter_map(mix_dependency)
            .collect();
        packages.push(package(
            field(1).unwrap_or_default(),
            field(2).unwrap_or_default(),
            field(7).unwrap_or_default(),
            deps,
        )?);
    }
    Ok(packages)
}

fn option<'term>(options: &'term [Term], key: &str) -> Option<&'term Term> {
    options.iter().find_map(|option| match option.items() {
        Some([name, value]) if name.text() == Some(key) => Some(value),
        _ => None,
    })
}

fn package(name: &str, version: &str, sha256: &str, deps: Vec<String>) -> Result<Package, Error> {
    let lowered = sha256.to_ascii_lowercase();
    if !dx_digest::is_sha256_hex(&lowered) {
        return Err(Error::new(format!(
            "{name} {version} has no sha256 checksum"
        )));
    }
    Ok(Package {
        name: name.to_owned(),
        version: version.to_owned(),
        archives: vec![Archive {
            urls: vec![format!("{HEX_REPO}{name}-{version}.tar")],
            sha256: lowered,
            strip_prefix: String::new(),
            platform: String::new(),
            kind: String::new(),
        }],
        deps,
        provides: vec![name.to_owned()],
        dev: false,
        extra: BTreeMap::new(),
    })
}

fn parse_elixir(text: &str) -> Result<Term, Error> {
    let mut parser = Parser {
        text: text.as_bytes(),
        pos: 0,
        comment: b'#',
    };
    let term = parser.term()?;
    parser.skip();
    if parser.peek().is_some() {
        return parser.fail("trailing text");
    }
    Ok(term)
}

fn parse_erlang(text: &str) -> Result<Vec<Term>, Error> {
    let mut parser = Parser {
        text: text.as_bytes(),
        pos: 0,
        comment: b'%',
    };
    let mut terms = Vec::new();
    loop {
        parser.skip();
        if parser.peek().is_none() {
            return Ok(terms);
        }
        terms.push(parser.term()?);
        if !parser.eat(".") {
            return parser.fail("expected .");
        }
    }
}

fn rebar_packages(text: &str) -> Result<Vec<Package>, Error> {
    let terms = parse_erlang(text)?;
    let shape = || {
        Error::new(
            "rebar.lock must be lock format 1.2.0: a versioned entry list followed by the hash tables",
        )
    };
    let [head, tables] = terms.as_slice() else {
        return Err(shape());
    };
    let Some([version, entries]) = head.items() else {
        return Err(shape());
    };
    if version.text() != Some("1.2.0") {
        return Err(shape());
    }
    let hashes: BTreeMap<&str, &str> = tables
        .items()
        .unwrap_or_default()
        .iter()
        .find_map(|table| match table.items() {
            Some([name, list]) if name.text() == Some("pkg_hash_ext") => list.items(),
            _ => None,
        })
        .ok_or_else(|| Error::new("rebar.lock has no pkg_hash_ext table"))?
        .iter()
        .filter_map(|pair| match pair.items() {
            Some([name, hash]) => Some((name.text()?, hash.text()?)),
            _ => None,
        })
        .collect();
    let mut packages = Vec::new();
    for entry in entries.items().unwrap_or_default() {
        let items = entry.items().unwrap_or_default();
        let key = items.first().and_then(Term::text).unwrap_or_default();
        let source = items.get(1).and_then(Term::items).unwrap_or_default();
        let kind = source.first().and_then(Term::text).unwrap_or_default();
        if kind != "pkg" {
            return Err(Error::new(format!(
                "rebar.lock entry {key} is a {kind} dependency; only pkg entries are supported"
            )));
        }
        let hash = hashes
            .get(key)
            .ok_or_else(|| Error::new(format!("rebar.lock has no pkg_hash_ext for {key}")))?;
        let field = |index: usize| source.get(index).and_then(Term::text).unwrap_or_default();
        packages.push(package(field(1), field(2), hash, Vec::new())?);
    }
    Ok(packages)
}

#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    dx_lock::run_hub("hex", Hex::spec, args, |_, spec, _| {
        Box::new(Hex::new(spec))
    })
}
