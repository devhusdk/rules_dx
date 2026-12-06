//! The resolve crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::fs;
use std::io::{self, Write as _};

use dx_lock::{
    Archive, Download as _, Error, HttpFetch, Lock, Package, Resolution, Resolver, Scratch, Spec,
};
use dx_semver::Version;

/// The host.
pub const HOST: &str = "registry.terraform.io";

const PLATFORMS: [(&str, &str, &str); 6] = [
    ("linux", "amd64", "linux_x86_64"),
    ("linux", "arm64", "linux_arm64"),
    ("darwin", "amd64", "macos_x86_64"),
    ("darwin", "arm64", "macos_arm64"),
    ("windows", "amd64", "windows_x86_64"),
    ("windows", "arm64", "windows_arm64"),
];

type Candidate = (Version, String, Vec<(String, String)>);

/// The registry.
pub trait Registry {
    /// # Errors
    /// Fails when the download does.
    fn get(&self, url: &str) -> Result<Vec<u8>, Error>;
}

/// The site.
pub struct Site(HttpFetch);

impl Site {
    #[must_use]
    /// Implements new.
    #[inline]
    pub fn new() -> Self {
        Self(HttpFetch::new())
    }
}

impl Default for Site {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Registry for Site {
    #[inline]
    fn get(&self, url: &str) -> Result<Vec<u8>, Error> {
        self.0.bytes(url)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Close,
    Equals,
    Open,
    Text(String),
    Word(String),
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// The requirement.
pub struct Requirement {
    /// The constraint.
    pub constraint: String,
    /// The source.
    pub source: String,
}

/// The terraform.
pub struct Terraform<'a> {
    registry: &'a dyn Registry,
    state: String,
}

impl<'a> Terraform<'a> {
    fn api(source: &str) -> String {
        let path = source.strip_prefix(&format!("{HOST}/")).unwrap_or(source);
        format!("https://{HOST}/v1/providers/{path}")
    }

    #[must_use]
    /// Implements new.
    #[inline]
    pub fn new(registry: &'a dyn Registry, hub: &dx_families::Hub) -> Self {
        Self {
            registry,
            state: hub.state.clone().unwrap_or_default(),
        }
    }

    fn package(&self, source: &str, constraint: &str) -> Result<Package, Error> {
        let (version, platforms) = self
            .version(source, constraint)
            .map_err(|error| Error::new(format!("{source}: {error}")))?;
        let mut archives = Vec::new();
        for (os, arch) in platforms {
            let url = format!("{}/{version}/download/{os}/{arch}", Self::api(source));
            let download = json(&self.registry.get(&url)?, &url)?;
            let link = text(&download, "download_url", &url)?;
            if !link.starts_with("https://") {
                return Err(Error::new(format!(
                    "{url}: download_url {link:?} is not https"
                )));
            }
            let platform = PLATFORMS
                .iter()
                .find_map(|&(candidate_os, item, platform)| {
                    (candidate_os == os && item == arch).then_some(platform)
                })
                .unwrap_or_default();
            archives.push(Archive {
                platform: platform.to_owned(),
                sha256: text(&download, "shasum", &url)?.to_owned(),
                urls: vec![link.to_owned()],
                ..Archive::default()
            });
        }
        archives.sort_by(|item, right| item.platform.cmp(&right.platform));
        Ok(Package {
            archives,
            name: source.to_owned(),
            provides: vec![source.to_owned()],
            version,
            ..Package::default()
        })
    }

    #[must_use]
    /// Implements spec.
    #[inline]
    pub fn spec(hub: &dx_families::Hub) -> Spec {
        Spec {
            ecosystem: hub.ecosystem.clone(),
            manifest: vec![hub.manifest.clone()],
            state: hub.state.iter().cloned().collect(),
        }
    }

    fn version(
        &self,
        source: &str,
        constraint: &str,
    ) -> Result<(String, Vec<(String, String)>), Error> {
        let url = format!("{}/versions", Self::api(source));
        let listing = json(&self.registry.get(&url)?, &url)?;
        let mut best: Option<Candidate> = None;
        for entry in listing
            .get("versions")
            .and_then(serde_json::Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let version = text(entry, "version", &url)?;
            let Ok(parsed) = Version::parse(version) else {
                continue;
            };
            if !satisfies(version, constraint)? {
                continue;
            }
            let platforms: Vec<(String, String)> = entry
                .get("platforms")
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter_map(|platform| {
                    let os = platform.get("os")?.as_str()?;
                    let arch = platform.get("arch")?.as_str()?;
                    PLATFORMS
                        .iter()
                        .any(|&(candidate_os, item, _)| candidate_os == os && item == arch)
                        .then(|| (os.to_owned(), arch.to_owned()))
                })
                .collect();
            if !platforms.is_empty() && best.as_ref().is_none_or(|candidate| parsed > candidate.0) {
                best = Some((parsed, version.to_owned(), platforms));
            }
        }
        best.map(|(_, version, platforms)| (version, platforms))
            .ok_or_else(|| {
                Error::new(format!(
                    "{source}: no release satisfies {constraint:?} for a supported platform"
                ))
            })
    }
}

impl Resolver for Terraform<'_> {
    #[inline]
    fn resolve(&self, scratch: &Scratch, old: Option<&Lock>) -> Result<Resolution, Error> {
        let wanted = read_requirements(scratch)?;
        let state_versions = pinned(scratch, &self.state);
        let mut packages = Vec::new();
        for (source, constraints) in &wanted {
            let constraint = constraints
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let kept = old.and_then(|lock| {
                lock.packages.iter().find(|package| {
                    package.name == *source
                        && satisfies(&package.version, &constraint).unwrap_or(false)
                })
            });
            let pin = state_versions
                .get(source)
                .filter(|version| satisfies(version, &constraint).unwrap_or(false));
            packages.push(match (kept, pin) {
                (Some(package), _) => package.clone(),
                (None, Some(version)) => self.package(source, &format!("={version}"))?,
                (None, None) => self.package(source, &constraint)?,
            });
        }
        fs::write(scratch.set().join(&self.state), state(&packages, &wanted))
            .map_err(|error| Error::new(format!("{}: {error}", self.state)))?;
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

fn uncommented(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '#' => skip_line(&mut chars, &mut out),
            '/' if chars.peek() == Some(&'/') => skip_line(&mut chars, &mut out),
            '/' if chars.peek() == Some(&'*') => {
                let _unused1 = chars.next();
                let mut star = false;
                for next in chars.by_ref() {
                    if star && next == '/' {
                        break;
                    }
                    star = next == '*';
                }
                out.push(' ');
            }
            '"' => {
                out.push(ch);
                while let Some(next) = chars.next() {
                    out.push(next);
                    match next {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

fn skip_line(chars: &mut impl Iterator<Item = char>, out: &mut String) {
    for next in chars.by_ref() {
        if next == '\n' {
            out.push('\n');
            break;
        }
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(token_char) = chars.next() {
        match token_char {
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '=' => out.push(Token::Equals),
            '"' => {
                let mut value = String::new();
                while let Some(next) = chars.next() {
                    match next {
                        '\\' => value.extend(chars.next()),
                        '"' => break,
                        other => value.push(other),
                    }
                }
                out.push(Token::Text(value));
            }
            ch if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' => {
                let mut word = ch.to_string();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphanumeric() || next == '_' || next == '-' {
                        word.push(next);
                        let _unused2 = chars.next();
                    } else {
                        break;
                    }
                }
                out.push(Token::Word(word));
            }
            _ => {}
        }
    }
    out
}

fn source_address(name: &str, source: Option<&str>) -> Result<String, Error> {
    let declared = source.map_or_else(|| format!("hashicorp/{name}"), str::to_owned);
    let parts: Vec<&str> = declared.split('/').collect();
    let full = match parts.as_slice() {
        [namespace, kind] => format!("{HOST}/{namespace}/{kind}"),
        [host, _, _] if *host == HOST => declared.clone(),
        _ => {
            return Err(Error::new(format!(
                "provider {name}: source {declared:?} is not NAMESPACE/TYPE or {HOST}/NAMESPACE/TYPE"
            )));
        }
    };
    let valid = full.split('/').skip(1).all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    });
    if valid {
        Ok(full)
    } else {
        Err(Error::new(format!(
            "provider {name}: source {declared:?} has an invalid segment"
        )))
    }
}

/// # Errors
/// Fails on a provider source that is not on the public registry.
#[inline]
pub fn requirements(text: &str) -> Result<Vec<Requirement>, Error> {
    let tokens = tokens(&uncommented(text));
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(index) = tokens
        .iter()
        .skip(at)
        .position(|token| *token == Token::Word("required_providers".to_owned()))
    {
        let start = at + index + 1;
        at = start;
        if tokens.get(start) != Some(&Token::Open) {
            continue;
        }
        let mut depth = 1i32;
        let mut cursor = start + 1;
        let mut block = Vec::new();
        while let Some(token) = tokens.get(cursor) {
            cursor += 1;
            match *token {
                Token::Open => depth += 1i32,
                Token::Close => depth -= 1i32,
                Token::Word(_) | Token::Text(_) | Token::Equals => {}
            }
            if depth == 0i32 {
                break;
            }
            block.push(token.clone());
        }
        found.extend(entries(&block)?);
        at = cursor;
    }
    Ok(found)
}

fn entries(block: &[Token]) -> Result<Vec<Requirement>, Error> {
    let mut out = Vec::new();
    let mut cursor = 0;
    while let Some(Token::Word(name)) = block.get(cursor) {
        if block.get(cursor + 1) != Some(&Token::Equals) {
            cursor += 1;
            continue;
        }
        match block.get(cursor + 2) {
            Some(Token::Text(constraint)) => {
                out.push(Requirement {
                    constraint: constraint.clone(),
                    source: source_address(name, None)?,
                });
                cursor += 3;
            }
            Some(&Token::Open) => {
                let mut source = None;
                let mut constraint = String::new();
                let mut depth = 1i32;
                cursor += 3;
                while let Some(token) = block.get(cursor) {
                    match *token {
                        Token::Open => depth += 1i32,
                        Token::Close => depth -= 1i32,
                        Token::Word(ref key) if depth == 1i32 => {
                            if let (Some(&Token::Equals), Some(Token::Text(value))) =
                                (block.get(cursor + 1), block.get(cursor + 2))
                            {
                                match key.as_str() {
                                    "source" => source = Some(value.clone()),
                                    "version" => constraint.clone_from(value),
                                    _ => {}
                                }
                            }
                        }
                        Token::Word(_) | Token::Text(_) | Token::Equals => {}
                    }
                    cursor += 1;
                    if depth == 0i32 {
                        break;
                    }
                }
                out.push(Requirement {
                    constraint,
                    source: source_address(name, source.as_deref())?,
                });
            }
            _ => cursor += 1,
        }
    }
    Ok(out)
}

/// # Errors
/// Fails on a clause the resolver does not read.
#[inline]
pub fn satisfies(version: &str, constraint: &str) -> Result<bool, Error> {
    let Ok(have) = Version::parse(version) else {
        return Ok(false);
    };
    if have.is_prerelease() {
        return Ok(false);
    }
    for clause in constraint
        .split(',')
        .map(str::trim)
        .filter(|clause| !clause.is_empty())
    {
        let (operator, number) = ["~>", ">=", "<=", "!=", "=", ">", "<"]
            .iter()
            .find_map(|operator| clause.strip_prefix(operator).map(|rest| (*operator, rest)))
            .unwrap_or(("=", clause));
        let want = Version::parse(number).map_err(|error| {
            Error::new(format!(
                "version constraint {clause:?} is not understood: {error}"
            ))
        })?;
        let holds = match operator {
            "=" => have == want,
            "!=" => have != want,
            ">" => have > want,
            ">=" => have >= want,
            "<" => have < want,
            "<=" => have <= want,
            _ => have >= want && have.same_prefix(&want, want.parts().saturating_sub(1).max(1)),
        };
        if !holds {
            return Ok(false);
        }
    }
    Ok(true)
}

fn json(bytes: &[u8], what: &str) -> Result<serde_json::Value, Error> {
    serde_json::from_slice(bytes).map_err(|error| Error::new(format!("{what}: not JSON: {error}")))
}

fn text<'a>(value: &'a serde_json::Value, key: &str, what: &str) -> Result<&'a str, Error> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| Error::new(format!("{what}: no {key}")))
}

fn read_requirements(scratch: &Scratch) -> Result<BTreeMap<String, BTreeSet<String>>, Error> {
    let entries = fs::read_dir(scratch.set())
        .map_err(|error| Error::new(format!("{}: {error}", scratch.set().display())))?;
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "tf"))
        .collect();
    files.sort();
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in files {
        let shown = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let source =
            fs::read_to_string(&file).map_err(|error| Error::new(format!("{shown}: {error}")))?;
        for requirement in
            requirements(&source).map_err(|error| Error::new(format!("{shown}: {error}")))?
        {
            let constraints = found.entry(requirement.source).or_default();
            if !requirement.constraint.is_empty() {
                let _unused3 = constraints.insert(requirement.constraint);
            }
        }
    }
    Ok(found)
}

#[must_use]
/// Implements state.
#[inline]
pub fn state(packages: &[Package], constraints: &BTreeMap<String, BTreeSet<String>>) -> String {
    let mut out =
        String::from("# This file is maintained automatically by the terraform lock step.\n");
    for package in packages {
        let _provider: fmt::Result = write!(
            out,
            "\nprovider \"{}\" {{\n  version = \"{}\"\n",
            package.name, package.version
        );
        if let Some(set) = constraints.get(&package.name).filter(|set| !set.is_empty()) {
            let joined: Vec<&str> = set.iter().map(String::as_str).collect();
            let _constraints: fmt::Result =
                write!(out, "  constraints = \"{}\"\n", joined.join(", "));
        }
        let hashes: BTreeSet<String> = package
            .archives
            .iter()
            .map(|archive| format!("zh:{}", archive.sha256))
            .collect();
        out.push_str("  hashes = [\n");
        for hash in hashes {
            let _hash: fmt::Result = write!(out, "    \"{hash}\",\n");
        }
        out.push_str("  ]\n}\n");
    }
    out
}

fn pinned(scratch: &Scratch, state: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let Ok(text) = fs::read_to_string(scratch.set().join(state)) else {
        return found;
    };
    let tokens = tokens(&uncommented(&text));
    let mut cursor = 0;
    while let Some(token) = tokens.get(cursor) {
        cursor += 1;
        if *token != Token::Word("provider".to_owned()) {
            continue;
        }
        if let (Some(Token::Text(source)), Some(&Token::Open)) =
            (tokens.get(cursor), tokens.get(cursor + 1))
        {
            let mut probe = cursor + 2;
            while let Some(next) = tokens.get(probe) {
                if *next == Token::Close {
                    break;
                }
                if let (Token::Word(key), Some(&Token::Equals), Some(Token::Text(value))) =
                    (next, tokens.get(probe + 1), tokens.get(probe + 2))
                    && key == "version"
                {
                    let _unused4 = found.insert(source.clone(), value.clone());
                }
                probe += 1;
            }
        }
    }
    found
}

/// Implements run process.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    let Some(hub) = dx_families::hub("terraform") else {
        drop(writeln!(io::stderr(), "terraform has no registry entry"));
        return 2;
    };
    let spec = Terraform::spec(hub);
    dx_lock::run_process(&spec, &Terraform::new(&Site::new(), hub), args)
}
