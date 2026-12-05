//! Resolves an opam lock into packages with pinned archives.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use std::fs;

use dx_lock::{
    Archive, Download, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};

/// The lock file suffix opam writes.
const LOCKED: &str = ".opam.locked";

const REPOSITORY: &str = concat!(
    "https://raw.githubusercontent.com/ocaml/opam-repository/",
    env!("OPAM_REPOSITORY_COMMIT"),
    "/packages"
);

const SKIPPED_FILTERS: [&str; 4] = ["dev", "with-dev-setup", "with-doc", "with-test"];

const TOOLCHAIN_PACKAGES: [&str; 7] = [
    "dune",
    "ocaml",
    "ocaml-base-compiler",
    "ocaml-config",
    "ocaml-options-vanilla",
    "ocaml-system",
    "ocaml-variants",
];

/// The extra key naming dependencies that are not pinned.
pub const UNPINNED: &str = "opam_unpinned";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Close,
    Open,
    Str,
    Word,
}

/// Resolves opam packages from a repository checkout.
pub struct Opam<'src> {
    download: &'src dyn Download,
    repository: &'src str,
}

impl fmt::Debug for Opam<'_> {
    #[inline]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Opam")
            .field("repository", &self.repository)
            .finish_non_exhaustive()
    }
}

impl<'src> Opam<'src> {
    /// Builds a resolver that downloads opam files under `repository`.
    #[must_use]
    #[inline]
    pub const fn new(repository: &'src str, download: &'src dyn Download) -> Self {
        Self {
            download,
            repository,
        }
    }

    fn opam_file(&self, name: &str, version: &str) -> Result<String, Error> {
        let url = format!("{}/{name}/{name}.{version}/opam", self.repository);
        let bytes = self
            .download
            .bytes(&url)
            .map_err(|error| Error::new(format!("{url}: {error}")))?;
        String::from_utf8(bytes).map_err(|error| Error::new(format!("{url} is not UTF-8: {error}")))
    }

    /// Builds the packages for the pinned versions.
    ///
    /// # Errors
    ///
    /// Fails when an opam file cannot be read or has no usable url section.
    #[inline]
    pub fn packages(&self, pins: &BTreeMap<String, String>) -> Result<Vec<Package>, Error> {
        let mut out = Vec::new();
        for (name, version) in pins {
            if is_toolchain_package(name) {
                continue;
            }
            let text = self.opam_file(name, version)?;
            let source = parse_url(&text)
                .map_err(|error| Error::new(format!("{name} {version} {error}")))?;
            let mut deps = BTreeSet::new();
            let mut unpinned = BTreeSet::new();
            for dep in parse_depend_names(&text)? {
                if is_toolchain_package(&dep) || dep == *name {
                    continue;
                }
                let _inserted = if pins.contains_key(&dep) {
                    deps.insert(dep)
                } else {
                    unpinned.insert(dep)
                };
            }
            let mut extra = BTreeMap::new();
            if !unpinned.is_empty() {
                let _previous = extra.insert(UNPINNED.to_owned(), serde_json::json!(unpinned));
            }
            out.push(Package {
                archives: vec![Archive {
                    sha256: source.sha256,
                    strip_prefix: format!("{name}-{version}"),
                    urls: vec![source.src],
                    ..Archive::default()
                }],
                deps: deps.into_iter().collect(),
                extra,
                name: name.clone(),
                provides: vec![library(name)],
                version: version.clone(),
                ..Package::default()
            });
        }
        Ok(out)
    }

    /// Builds the lock spec for an opam hub.
    #[must_use]
    #[inline]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }
}

impl Resolver for Opam<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, _old: Option<&Lock>) -> Result<Resolution, Error> {
        let mut names: Vec<String> = fs::read_dir(scratch.set())
            .map_err(|error| Error::new(error.to_string()))?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.ends_with(LOCKED))
            .collect();
        names.sort();
        if names.is_empty() {
            return Err(Error::new(format!(
                "the set has no {LOCKED} file; run opam lock"
            )));
        }
        let mut pins = BTreeMap::new();
        for name in &names {
            let text = fs::read_to_string(scratch.set().join(name))
                .map_err(|error| Error::new(format!("{name}: {error}")))?;
            for (package, version) in
                parse_locked(&text).map_err(|error| Error::new(format!("{name} {error}")))?
            {
                if let Some(other) = pins.insert(package.clone(), version.clone())
                    && other != version
                {
                    return Err(Error::new(format!(
                        "{package} is pinned at {other} and {version}"
                    )));
                }
            }
        }
        Ok(Resolution {
            groups: BTreeMap::new(),
            packages: self.packages(&pins)?,
        })
    }

    #[inline]
    fn sources(&self) -> Vec<String> {
        Vec::new()
    }
}

/// The url section of an opam file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Source {
    /// The sha256 checksum, empty when absent.
    pub sha256: String,
    /// The https archive url.
    pub src: String,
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
}

fn is_toolchain_package(name: &str) -> bool {
    TOOLCHAIN_PACKAGES.contains(&name) || name.starts_with("base-")
}

fn library(name: &str) -> String {
    name.replace(['-', '.'], "_")
}

fn tokens(text: &str) -> Result<Vec<Token>, Error> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut idx = 0usize;
    while let Some(&ch) = chars.get(idx) {
        if ch.is_whitespace() {
            idx = idx.saturating_add(1);
        } else if ch == '#' {
            while chars.get(idx).is_some_and(|&next| next != '\n') {
                idx = idx.saturating_add(1);
            }
        } else if ch == '(' && chars.get(idx.saturating_add(1)) == Some(&'*') {
            idx = idx.saturating_add(2);
            while chars
                .get(idx..idx.saturating_add(2))
                .is_some_and(|pair| pair != ['*', ')'])
            {
                idx = idx.saturating_add(1);
            }
            if chars.get(idx..idx.saturating_add(2)).is_none() {
                return Err(Error::new("has an unterminated comment"));
            }
            idx = idx.saturating_add(2);
        } else if ch == '"' {
            let triple = chars.get(idx.saturating_add(1)) == Some(&'"')
                && chars.get(idx.saturating_add(2)) == Some(&'"');
            let mut value = String::new();
            idx = idx.saturating_add(if triple { 3 } else { 1 });
            loop {
                let Some(&next) = chars.get(idx) else {
                    return Err(Error::new("has an unterminated string"));
                };
                if next == '\\' {
                    if let Some(&escaped) = chars.get(idx.saturating_add(1)) {
                        value.push(escaped);
                    }
                    idx = idx.saturating_add(2);
                } else if triple
                    && chars
                        .get(idx..)
                        .is_some_and(|rest| rest.starts_with(&['"', '"', '"']))
                {
                    idx = idx.saturating_add(3);
                    break;
                } else if !triple && next == '"' {
                    idx = idx.saturating_add(1);
                    break;
                } else {
                    value.push(next);
                    idx = idx.saturating_add(1);
                }
            }
            out.push(Token::new(Kind::Str, value));
        } else if matches!(ch, '[' | '{' | '(') {
            out.push(Token::new(Kind::Open, ch.to_string()));
            idx = idx.saturating_add(1);
        } else if matches!(ch, ']' | '}' | ')') {
            out.push(Token::new(Kind::Close, ch.to_string()));
            idx = idx.saturating_add(1);
        } else {
            let start = idx;
            while chars.get(idx).is_some_and(|&next| {
                !next.is_whitespace()
                    && !matches!(next, '"' | '[' | ']' | '{' | '}' | '(' | ')' | '#')
            }) {
                idx = idx.saturating_add(1);
            }
            let word = chars
                .get(start..idx)
                .ok_or_else(|| Error::new("has a word out of range"))?;
            out.push(Token::new(Kind::Word, word.iter().collect()));
        }
    }
    Ok(out)
}

fn field(all: &[Token], key: &str) -> Option<Vec<Token>> {
    let mut depth = 0usize;
    let wanted = format!("{key}:");
    for (idx, token) in all.iter().enumerate() {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Word if depth == 0 && (token.text == wanted || token.text == key) => {
                return all.get(idx.saturating_add(1)..).map(value);
            }
            Kind::Str | Kind::Word => {}
        }
    }
    None
}

fn value(rest: &[Token]) -> Vec<Token> {
    let mut depth = 0usize;
    for (idx, token) in rest.iter().enumerate() {
        match token.kind {
            Kind::Open => depth = depth.saturating_add(1),
            Kind::Close => depth = depth.saturating_sub(1),
            Kind::Str | Kind::Word => {}
        }
        if depth == 0 {
            return rest.iter().take(idx.saturating_add(1)).cloned().collect();
        }
    }
    rest.to_vec()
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

fn inside(group: &[Token]) -> Option<&[Token]> {
    group.get(1..group.len().checked_sub(1)?)
}

fn depends(text: &str) -> Result<Vec<(String, String)>, Error> {
    let all = tokens(text)?;
    let Some(list) = field(&all, "depends") else {
        return Ok(Vec::new());
    };
    let bracketed = list
        .first()
        .is_some_and(|token| token.kind == Kind::Open && token.text == "[");
    let inner = if bracketed {
        inside(&list).ok_or_else(|| Error::new("has an unterminated depends list"))?
    } else {
        list.as_slice()
    };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut idx = 0usize;
    while let Some(token) = inner.get(idx) {
        let rest = inner.get(idx..).unwrap_or_default();
        match token.kind {
            Kind::Str => {
                out.push((token.text.clone(), String::new()));
                idx = idx.saturating_add(1);
            }
            Kind::Open if token.text == "{" => {
                let group = value(rest);
                let filter = inside(&group)
                    .ok_or_else(|| Error::new("has an unterminated dependency filter"))?;
                if let Some(last) = out.last_mut() {
                    last.1 = render(filter);
                }
                idx = idx.saturating_add(group.len());
            }
            Kind::Close | Kind::Open | Kind::Word => idx = idx.saturating_add(1),
        }
    }
    Ok(out)
}

fn skipped(filter: &str) -> bool {
    filter
        .split('&')
        .any(|term| SKIPPED_FILTERS.contains(&term.trim()))
}

/// Reads the pinned versions from a locked opam file.
///
/// # Errors
///
/// Fails when the text is not opam syntax.
#[inline]
pub fn parse_locked(text: &str) -> Result<BTreeMap<String, String>, Error> {
    let mut out = BTreeMap::new();
    for (name, filter) in depends(text)? {
        if skipped(&filter) || filter.contains('|') {
            continue;
        }
        let version = filter.split('&').find_map(|term| {
            let rest = term.trim().strip_prefix('=')?;
            if rest.starts_with('=') {
                return None;
            }
            Some(rest.trim().trim_matches('"').to_owned())
        });
        if let Some(pinned) = version {
            let _previous = out.insert(name, pinned);
        }
    }
    Ok(out)
}

/// Lists the dependency names that are not skipped by a filter.
///
/// # Errors
///
/// Fails when the text is not opam syntax.
#[inline]
pub fn parse_depend_names(text: &str) -> Result<Vec<String>, Error> {
    Ok(depends(text)?
        .into_iter()
        .filter(|pair| !skipped(&pair.1))
        .map(|pair| pair.0)
        .collect())
}

/// Reads the archive source from an opam file.
///
/// # Errors
///
/// Fails when the file has no url section with an https `src`.
#[inline]
pub fn parse_url(text: &str) -> Result<Source, Error> {
    let all = tokens(text)?;
    let start = all
        .iter()
        .position(|token| token.kind == Kind::Word && token.text == "url")
        .ok_or_else(|| Error::new("has no url section"))?;
    let section = all
        .get(start.saturating_add(1)..)
        .map(value)
        .unwrap_or_default();
    let body = section
        .get(1..)
        .ok_or_else(|| Error::new("has an empty url section"))?;
    let src = field(body, "src")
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
    let sha256 = field(body, "checksum")
        .unwrap_or_default()
        .iter()
        .filter(|token| token.kind == Kind::Str)
        .find_map(|token| token.text.strip_prefix("sha256=").map(str::to_owned))
        .unwrap_or_default();
    Ok(Source { sha256, src })
}

/// Runs the lock process for the opam hub.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("opam") else {
        return dx_lock::missing_hub("opam");
    };
    let spec = Opam::spec(hub);
    dx_lock::run_process(&spec, &Opam::new(REPOSITORY, &HttpFetch::new()), args)
}
